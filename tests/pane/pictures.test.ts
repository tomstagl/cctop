import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { CommandRunResult, ProcessRunResult, RenderElement, RenderNode } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type FakeEngine, type ProcessScript } from './harness';
import { chartsRenderer, register } from '../../plugin/hooks/pane';
import { fixture } from './fixture';
import { maxTurnsFor, overviewOf, pictureJobs, type Overview } from '../../plugin/hooks/views/overview-charts';

// What the overview's pictures cost on the way out (#74): the pixels they are
// drawn at, how often each leaves the pane for one change, and a resize.

const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const HELP = `Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const OVERVIEW_ARGV = (columns: number) => `cctop query overview --session ${SESSION} --surface pane --max-turns ${maxTurnsFor(columns)}`;
const B = (): Overview => overviewOf(fixture('overview-b'))!;

type RawOverview = { charts: { id: string; spec: { x: { from: number; to: number }; series: { points: { y: number }[] }[] } }[] };
const raw = (): RawOverview => JSON.parse(JSON.stringify(fixture('overview-b'))) as RawOverview;

type Node = { type: string; props?: Record<string, unknown>; children?: RenderNode[] };
function all(tree: RenderElement | undefined, type: string): Node[] {
  const out: Node[] = [];
  const walk = (node: RenderNode | undefined): void => {
    if (node === undefined || typeof node === 'string' || node.type === 'engine') return;
    const n = node as Node;
    if (n.type === type) out.push(n);
    for (const c of n.children ?? []) walk(c);
  };
  walk(tree);
  return out;
}

/** The pixel size an `Image` source's PNG says in its IHDR. */
function ihdr(png: string): [number, number] {
  const b = Buffer.from(png, 'base64');
  const v = new DataView(b.buffer, b.byteOffset);
  return [v.getUint32(16), v.getUint32(20)];
}

type Boot = { env?: Record<string, string>; columns?: number; overview?: unknown; before?: ($: FakeEngine) => void };

async function bootPane(opts: Boot = {}) {
  const columns = opts.columns ?? 122;
  const overview = opts.overview ?? fixture('overview-b');
  const script: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query config': ok(JSON.stringify({ schema: 1, pane: { charts: 'auto' } })),
    'cctop query --help': ok(HELP),
    [OVERVIEW_ARGV(columns)]: ok(JSON.stringify(overview)),
    [`cctop query overview --session ${SESSION} --surface pane`]: ok(JSON.stringify(overview)),
  };
  for (const verb of VERBS) {
    if (verb === 'overview') continue;
    const name = verb === 'dashboard' ? 'dashboard-b' : verb;
    script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(name)));
  }
  const $ = fakeEngine({ env: { HOME: '/home/user', TERM_PROGRAM: 'ghostty', ...opts.env }, process: script });
  opts.before?.($);
  const surface = { columns: 200, bodyColumns: columns };
  const { on, dispatch } = fakeOn($, { surface });
  register(on, {});
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  for (let i = 0; i < 4; i++) await settle();
  await dispatch<CommandRunResult>('command.run', { command: 'cctop-pane', args: 'overview', origin: { kind: 'composer' } });
  for (let i = 0; i < 4; i++) await settle();
  const advance = async (ms: number) => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await settle();
  };
  const render = async () => dispatch<RenderElement>('ui.render', paneRender('cctop', surface.columns, { bodyColumns: surface.bodyColumns }));
  // The first pictures: the overview read, drawn, then mounted by a render.
  await advance(1);
  await advance(1);
  return { $, surface, advance, render };
}

/** A new overview answer: the next idle poll reads it, the refresh after it draws. */
async function answer($: FakeEngine, advance: (ms: number) => Promise<void>, o: unknown, columns = 122) {
  $.process.script[OVERVIEW_ARGV(columns)] = ok(JSON.stringify(o));
  await advance(10_000);
  await advance(1);
}

/** Fixture B with the last point of `ids` scaled: values move, no box does. */
function nudged(i: number, ids = ['cost_per_turn', 'spend']): RawOverview {
  const o = raw();
  for (const id of ids) o.charts.find((c) => c.id === id)!.spec.series[0]!.points.at(-1)!.y *= 1 - i / 20;
  return o;
}

// -- the cell's pixels --------------------------------------------------------

test('cellPixels 8×17: every Image is drawn 15×32 px a cell', async () => {
  const { $, render } = await bootPane({ before: ($) => $.state.values.set('engine/cellPixels', { width: 8, height: 17 }) });
  const images = all(await render(), 'Image');
  assert.equal(images.length, pictureJobs(B(), 122).length);
  for (const n of images) {
    assert.deepEqual(ihdr((n.props?.source as { png: string }).png), [(n.props?.columns as number) * 15, (n.props?.rows as number) * 32], String(n.props?.key));
  }
  assert.ok($.state.gets.includes('engine/cellPixels'));
});

test('no cellPixels: 16×32 px a cell, as before', async () => {
  const { render } = await bootPane();
  const images = all(await render(), 'Image');
  assert.ok(images.length > 0);
  for (const n of images) {
    assert.deepEqual(ihdr((n.props?.source as { png: string }).png), [(n.props?.columns as number) * 16, (n.props?.rows as number) * 32], String(n.props?.key));
  }
});

test('a state.get that fails is no cellPixels, logged once per session', async () => {
  const { $, advance, render } = await bootPane({ before: ($) => (($.state.fail = true), undefined) });
  for (let i = 1; i <= 3; i++) await answer($, advance, nudged(i));
  for (const n of all(await render(), 'Image')) {
    assert.deepEqual(ihdr((n.props?.source as { png: string }).png), [(n.props?.columns as number) * 16, (n.props?.rows as number) * 32]);
  }
  assert.ok($.state.gets.length >= 3, String($.state.gets.length));
  assert.equal($.ui.logs.filter((l) => l.includes('cellPixels')).length, 1, JSON.stringify($.ui.logs));
});

test('a new cell size redraws every picture once', async () => {
  const { $, advance, render } = await bootPane();
  await render();
  const wasm = chartsRenderer()!;
  const before = wasm.renders;
  $.state.values.set('engine/cellPixels', { width: 8, height: 17 });
  await answer($, advance, nudged(1));
  const jobs = pictureJobs(B(), 122);
  assert.equal(wasm.renders, before + jobs.length, 'each picture drawn once');
  const tree = await render();
  for (const n of all(tree, 'Image')) {
    assert.equal(ihdr((n.props?.source as { png: string }).png)[0], (n.props?.columns as number) * 15, String(n.props?.key));
  }
  await answer($, advance, nudged(1));
  assert.equal(wasm.renders, before + jobs.length, 'the same cell and answer: nothing drawn again');
});
