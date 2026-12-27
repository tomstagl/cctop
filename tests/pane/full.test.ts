import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { CommandRunResult, ProcessRunResult, RenderElement, RenderSurface } from 'claude-code';
import { initialModel, reduce } from '../../plugin/hooks/model';
import { register } from '../../plugin/hooks/pane';
import { width } from '../../plugin/hooks/cells';
import { renderWidget } from '../../plugin/hooks/views/widget';
import { fakeElements, fakeEngine, fakeOn, paneRender } from './harness';
import { renderToText } from './render';
import { fixture } from './fixture';

// The larger and the smaller seat (#83): the whole window by command and by
// key, laid out for its width, and the widget of a minimised pane.

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events', 'files-page', 'tools-page', 'agents-page', 'events-page', 'advisor-page'];
const NAMES: Record<string, string> = { overview: 'overview-b', coach: 'coach-b', dashboard: 'dashboard-b' };
type Seat = 'dock' | 'inline' | 'widget' | 'full';

async function boot() {
  const $ = fakeEngine({ env: { HOME: '/home/user' } });
  $.process.run = (async (argv: string[]) => {
    if (argv[1] === '--version') return ok('cctop 0.12.0\n');
    if (argv[2] === '--help') return ok(`Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n      --columns <COLUMNS>  w\n      --body <BODY>  b\n      --palette <PALETTE>  p\n`);
    const verb = argv[2] ?? '';
    if (!VERBS.includes(verb)) throw new Error(`no ${verb}`);
    return ok(JSON.stringify(fixture(NAMES[verb] ?? verb)));
  }) as unknown as typeof $.process.run;
  const { on, dispatch } = fakeOn($, {});
  register(on, {});
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await settle();
  };
  await step(0);
  const draw = (columns: number, placement: Seat, rows = 50, surface: RenderSurface = 'terminal', screenRows?: number) => dispatch<RenderElement>('ui.render', paneRender('cctop', columns, { placement, rows, surface, ...(screenRows === undefined ? {} : { screenRows }) }));
  const run = async (args: string, columns: number, seat: Seat, rows = 50): Promise<string> => {
    const said = dispatch<CommandRunResult>('command.run', { command: 'cctop-pane', args, origin: 'person' });
    await step(0);
    await draw(columns, seat, rows);
    await step(1);
    await step(600);
    await draw(columns, seat, rows);
    return ((await said) as { text?: string }).text ?? '';
  };
  return { $, draw, run, step };
}

test('/cctop-pane full opens the whole window, a view after it that view', async () => {
  const p = await boot();
  assert.match(await p.run('full', 190, 'full'), /fills the window \(190 columns\): Esc puts it back/);
  assert.deepEqual(p.$.ui.opens.at(-1), { id: 'cctop', title: 'cctop', backgroundColor: 'transparent', placement: 'full' });
  await p.run('full files', 190, 'full');
  assert.match(renderToText(await p.draw(190, 'full'), 190).join('\n'), /Esc: back/);
  // Asked for by its name alone, the pane is a pane again; a word it does not know says how.
  assert.doesNotMatch(await p.run('files', 72, 'dock'), /fills the window/);
  assert.equal('placement' in (p.$.ui.opens.at(-1) ?? {}), false);
  assert.match(await p.run('full nope', 72, 'dock'), /^usage: .*\|full\|close/);
});

test('a Claude Code that refuses the seat opens the pane as ever', async () => {
  const p = await boot();
  const open = p.$.ui.open;
  p.$.ui.open = (async (args: { placement?: string }) => {
    if (args.placement !== undefined) throw new Error('unknown key placement');
    return open(args as Parameters<typeof open>[0]);
  }) as typeof open;
  assert.match(await p.run('full', 105, 'dock'), /docked beside the transcript/);
});

test('the bar has a key for it, and Esc brings the dock and its key back', async () => {
  const p = await boot();
  await p.run('overview', 105, 'dock');
  assert.match(renderToText(await p.draw(105, 'dock'), 105)[0] ?? '', /f: Full/);
  p.$.ui.press('full');
  await p.step(0);
  assert.equal((p.$.ui.opens.at(-1) as { placement?: string }).placement, 'full');
  const full = renderToText(await p.draw(190, 'full'), 190);
  assert.match(full[0] ?? '', /Esc: back/);
  await p.step(600);
  // Claude Code gives the seat back by itself: the next render says `dock`.
  assert.match(renderToText(await p.draw(105, 'dock'), 105)[0] ?? '', /f: Full/);
});

for (const view of ['overview', 'coach', 'tools', 'files', 'agents', 'events', 'advisor']) {
  test(`the whole window at 100, 150 and 190 columns: ${view}`, async () => {
    for (const columns of [100, 150, 190]) {
      const p = await boot();
      await p.run(`full ${view}`, columns, 'full');
      const rows = renderToText(await p.draw(columns, 'full'), columns);
      const widest = Math.max(...rows.map((r) => width(r.trimEnd())));
      assert.ok(widest <= columns, `${columns}: ${widest}`);
      assert.ok(widest > columns * 0.7, `${view} uses ${widest} of ${columns} columns`);
      assert.ok(rows.length <= 60 && !rows.some((r) => /render error/.test(r)));
    }
  });
}

test('off the fullscreen layout the tall seat above the prompt has the docked layout, an ordinary one the short form', async () => {
  const p = await boot();
  assert.match(await p.run('full', 120, 'inline', 40), /as tall as it goes: Esc makes it small again/);
  assert.match(renderToText(await p.draw(120, 'inline', 40), 120)[0] ?? '', /Esc: back/);
  assert.match(renderToText(await p.draw(120, 'inline', 40), 120)[0] ?? '', /^cctop  Coach/);
  assert.doesNotMatch(renderToText(await p.draw(120, 'inline', 12), 120)[0] ?? '', /^cctop  Coach/, 'too few rows');
  assert.doesNotMatch(renderToText(await p.draw(120, 'inline', 24, 'terminal', 70), 120)[0] ?? '', /^cctop  Coach/, 'a third of a tall terminal, after Esc');
  await p.run('overview', 120, 'inline', 40);
  assert.doesNotMatch(renderToText(await p.draw(120, 'inline', 40), 120)[0] ?? '', /^cctop  Coach/, 'not asked for');
});

test('the widget is one gauge and one number, without anything to press', () => {
  const el = fakeElements(new Map(), 'desktop');
  const usage = { startedAt: 0, context: { window: 200_000, tokens: 86_000, percent: 43 }, rateLimits: [] };
  const model = reduce(initialModel(), { type: 'usage', usage, at: 0 });
  const all: { type: string; props: Record<string, unknown> }[] = [];
  const walk = (n: unknown): void => {
    if (n === null || typeof n !== 'object') return;
    const node = n as { type: string; props: Record<string, unknown>; children?: unknown[] };
    all.push(node);
    node.children?.forEach(walk);
  };
  const tree = renderWidget(model, el);
  walk(tree);
  assert.deepEqual(all.map((n) => n.type), ['Box', 'Text', 'Progress']);
  assert.deepEqual(renderToText(all[1] as unknown as RenderElement, 20), ['43 %']);
  assert.deepEqual(all[2]?.props, { label: 'Context', value: 0.43, valueText: '43 %' });
  assert.deepEqual(renderToText(renderWidget(initialModel(), el), 40), ['Context: no answer yet']);
});

test('a minimised pane is drawn as the widget', async () => {
  const p = await boot();
  await p.run('overview', 105, 'dock');
  const rows = renderToText(await p.draw(30, 'widget', 8, 'desktop'), 30);
  assert.ok(rows.length <= 2, JSON.stringify(rows));
});
