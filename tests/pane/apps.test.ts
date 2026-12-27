import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement, RenderNode, RenderSurface } from 'claude-code';
import { register } from '../../plugin/hooks/pane';
import { fakeEngine, fakeOn, paneRender } from './harness';
import { renderToText } from './render';
import { fixture } from './fixture';

// The pane on Claude Desktop and in VS Code (#82): charts are SVGs, no box is
// blank, and an app and a terminal that show one session at two widths leave
// each other alone.

const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const APPS: RenderSurface[] = ['desktop', 'vscode', 'mobile'];
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const ANSWERS: Record<string, string> = { overview: 'overview-b', coach: 'coach-b', dashboard: 'dashboard-b' };

type Node = { type: string; props: Record<string, unknown>; children?: RenderNode[] };
function all(tree: RenderElement, type: string): Node[] {
  const out: Node[] = [];
  const walk = (node: RenderNode | undefined): void => {
    if (node === undefined || node === null || typeof node === 'string' || node.type === 'engine') return;
    const n = node as Node;
    if (n.type === type) out.push(n);
    for (const c of n.children ?? []) walk(c);
  };
  walk(tree);
  return out;
}

/** A pane opened where `at` draws first. */
async function open(at: { surface: RenderSurface; columns: number }, opts: { wasm?: 'real' | 'fail'; version?: () => Promise<ProcessRunResult>; view?: string } = {}) {
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, wasm: opts.wasm });
  const calls: string[][] = [];
  $.process.run = (async (argv: string[]) => {
    calls.push([...argv]);
    if (argv[1] === '--version') return (opts.version ?? (async () => ok('cctop 0.12.0\n')))();
    if (argv[2] === '--help') return ok(`Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n      --columns <COLUMNS>  w\n      --body <BODY>  b\n      --palette <PALETTE>  p\n`);
    const verb = argv[2] ?? '';
    if (!VERBS.includes(verb)) throw new Error(`no ${verb}`);
    return ok(JSON.stringify(fixture(ANSWERS[verb] ?? verb)));
  }) as unknown as typeof $.process.run;
  const { on, dispatch } = fakeOn($, {});
  register(on, {});
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await settle();
  };
  await step(0);
  const draw = (surface: RenderSurface, columns: number) => dispatch<RenderElement>('ui.render', paneRender('cctop', columns, { surface }));
  const opened = dispatch('command.run', { command: 'cctop-pane', args: opts.view ?? 'overview', origin: 'person' });
  await step(0);
  await draw(at.surface, at.columns);
  await step(1);
  await step(1);
  await opened;
  await step(500);
  return { draw, dispatch, calls, step, invalidates: () => $.ui.invalidates['ui.render'] ?? 0 };
}

/** The boxes that stand for a chart, each with what is in it. */
const svgs = (tree: RenderElement): string[] => all(tree, 'Svg').map((n) => String(n.props.source));

for (const surface of APPS) {
  for (const view of ['overview', 'coach']) {
    test(`${surface}: the ${view}'s charts are SVGs, none is blank`, async () => {
      const p = await open({ surface: surface, columns: 105 }, { view });
      const tree = await p.draw(surface, 105);
      const drawn = svgs(tree);
      assert.ok(drawn.length >= (view === 'overview' ? 4 : 1), `${drawn.length} charts`);
      for (const s of drawn) {
        assert.ok(s.startsWith('<svg ') && s.includes('<path') && s.length <= 131_072);
      }
      for (const n of all(tree, 'Svg')) assert.ok(String(n.props.alt).trim() !== '');
      assert.deepEqual([...all(tree, 'Raster'), ...all(tree, 'Image')], []);
      // VS Code frames every Button, so a turn's number in one leaves its column.
      assert.deepEqual(all(tree, 'Button').filter((b) => /turn-/.test(String(b.props.key))), []);
      assert.equal((tree as unknown as Node).props.mono, true, 'on the cells of the app');
    });
  }

  test(`${surface}: without the wasm the words of each chart stand in its box`, async () => {
    const p = await open({ surface: surface, columns: 105 }, { wasm: 'fail' });
    const tree = await p.draw(surface, 105);
    assert.deepEqual(svgs(tree), []);
    const boxes = all(tree, 'Box').filter((b) => /^chart-|^page-|:/.test(String(b.props.key ?? '')) && typeof b.props.width === 'number' && typeof b.props.height === 'number');
    assert.ok(boxes.length > 0, 'the boxes of the charts');
    for (const b of boxes) assert.ok(all(b as unknown as RenderElement, 'Text').some((t) => renderToText(t as unknown as RenderElement, 100).join('').trim() !== ''), `${String(b.props.key)} is blank`);
  });
}

test('a terminal and an app at two widths do not redraw each other', async () => {
  const p = await open({ surface: 'terminal', columns: 105 });
  await p.draw('terminal', 105);
  await p.draw('desktop', 62);
  await p.step(500);
  const [before, asked] = [p.invalidates(), p.calls.length];
  for (let i = 0; i < 6; i++) {
    await p.draw('desktop', 62);
    await p.draw('terminal', 105);
  }
  await p.step(500);
  assert.equal(p.invalidates(), before, 'no redraw asked for');
  assert.equal(p.calls.length, asked, 'no query');
  // Each is drawn at its own width.
  const wide = await p.draw('terminal', 105);
  const narrow = await p.draw('desktop', 62);
  assert.ok(Math.max(...renderToText(wide, 200).map((l) => l.length)) > 62);
  assert.ok(Math.max(...renderToText(narrow, 200).map((l) => l.length)) <= 62);
  assert.ok(all(wide, 'Raster').length > 0 && svgs(narrow).length > 0);
});

const asks = (p: { calls: string[][] }): string[] => p.calls.filter((c) => c[2] === 'overview').map((c) => String(c[c.indexOf('--columns') + 1]));

test('an app leads once the terminal has stopped drawing, not when it draws often', async () => {
  const p = await open({ surface: 'terminal', columns: 105 });
  for (let i = 0; i < 8; i++) await p.draw('desktop', 62);
  await p.step(400);
  assert.ok(!asks(p).includes('62'), 'a resized app beside a terminal');
  await p.step(3000);
  await p.draw('desktop', 62);
  await p.step(400);
  assert.equal(asks(p).at(-1), '62', 'asked for at its width');
  await p.draw('terminal', 105);
  await p.step(400);
  assert.equal(asks(p).at(-1), '105', 'a terminal takes it back at once');
});

test('beside a terminal with the short form an app has its charts', async () => {
  const p = await open({ surface: 'terminal', columns: 80 });
  const inline = () => p.dispatch<RenderElement>('ui.render', paneRender('cctop', 80, { placement: 'inline' }));
  await inline();
  await p.draw('desktop', 62);
  await inline();
  await p.step(3000);
  await p.draw('desktop', 62);
  await p.step(400);
  assert.equal(asks(p).at(-1), '62');
  assert.ok(svgs(await p.draw('desktop', 62)).length > 0);
  assert.equal(all(await inline(), 'Raster').length, 0);
});

test('two phones of two widths come to rest', async () => {
  const p = await open({ surface: 'mobile', columns: 60 });
  const both = async () => {
    await p.draw('mobile', 60);
    await p.draw('mobile', 90);
    await p.step(400);
  };
  for (let i = 0; i < 3; i++) await both();
  const [before, asked] = [p.invalidates(), p.calls.length];
  for (let i = 0; i < 4; i++) await both();
  assert.equal(p.invalidates(), before, 'no redraw asked for');
  assert.equal(p.calls.length, asked, 'no query');
});

test('an unchanged chart keeps its SVG, a changed width gets a new one', async () => {
  const p = await open({ surface: 'desktop', columns: 105 });
  const [a, b, c] = [svgs(await p.draw('desktop', 105)), svgs(await p.draw('desktop', 105)), svgs(await p.draw('desktop', 80))];
  assert.deepEqual(a, b);
  assert.notEqual(a.join('\n'), c.join('\n'));
});

test('an app that starts no programs says so in its own words', async () => {
  const refused = async (): Promise<ProcessRunResult> => {
    throw new Error('process.run is not available on this host\nat x');
  };
  const p = await open({ surface: 'desktop', columns: 80 }, { version: refused });
  const said = renderToText(await p.draw('desktop', 80), 80).join('\n');
  assert.match(said, /cctop did not start here: process\.run is not available on this host\n/);
  assert.match(said, /needs the cctop binary/);
  assert.doesNotMatch(renderToText(await p.draw('terminal', 80), 80).join('\n'), /did not start here/);
});
