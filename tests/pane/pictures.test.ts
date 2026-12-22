import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { CommandRunResult, ProcessRunResult, RenderElement, RenderNode } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type FakeEngine, type ProcessScript } from './harness';
import { RESIZE_SETTLE_MS, chartsRenderer, register } from '../../plugin/hooks/pane';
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
  return { $, surface, advance, render, dispatch };
}

/** A new overview answer: the next idle poll reads it, the refresh after it draws. */
async function answer($: FakeEngine, advance: (ms: number) => Promise<void>, o: unknown, columns = 122) {
  $.process.script[OVERVIEW_ARGV(columns)] = ok(JSON.stringify(o));
  await advance(10_000);
  await advance(1);
}

/** Fixture B with the last point of `ids` scaled, ×3 for odd `i` and ×0.3 for even: values move visibly, no box does. */
function nudged(i: number, ids = ['cost_per_turn', 'spend']): RawOverview {
  const o = raw();
  for (const id of ids) o.charts.find((c) => c.id === id)!.spec.series[0]!.points.at(-1)!.y *= i % 2 === 1 ? 3 : 0.3;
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

// -- one send per picture per change -------------------------------------------

/** A body where fixture B with as many turns as it keeps has more charts than the budget holds: some pictures, some cells. */
const CROWDED = 204;
const crowded = (i = 0): RawOverview => {
  const o = nudged(i);
  for (const c of o.charts) if (['cost_per_turn', 'cache', 'tool_calls'].includes(c.id)) c.spec.x.to = c.spec.x.from + maxTurnsFor(CROWDED) - 1;
  return o;
};

/**
 * What leaves the pane, per key: each blit, and each Image or Raster of a
 * rendered tree whose source differs from what its key last carried (by a
 * blit or by a tree). `step()` takes the blits since the last step, then
 * renders once.
 */
function sends($: FakeEngine, render: () => Promise<RenderElement | undefined>) {
  const carried = new Map<string, string>();
  let seen = $.ui.blits.length;
  const sourceOf = (n: Node): string => (n.type === 'Image' ? (n.props?.source as { png: string }).png : String(n.props?.cells));
  return async (): Promise<{ counts: Map<string, number>; tree: RenderElement | undefined }> => {
    const counts = new Map<string, number>();
    const add = (key: string, source: string) => {
      counts.set(key, (counts.get(key) ?? 0) + 1);
      carried.set(key, source);
    };
    for (const b of $.ui.blits.slice(seen) as { key: string; source?: { png: string }; cells?: string }[]) add(b.key, b.source?.png ?? String(b.cells));
    seen = $.ui.blits.length;
    const tree = await render();
    for (const n of [...all(tree, 'Image'), ...all(tree, 'Raster')]) {
      const source = sourceOf(n);
      if (carried.get(String(n.props?.key)) !== source) add(String(n.props?.key), source);
    }
    return { counts, tree };
  };
}

test('one data change: every changed picture leaves the pane once, by blit or by tree, never both', async () => {
  const { $, advance, render } = await bootPane({ columns: CROWDED, overview: crowded() });
  const step = sends($, render);
  const { tree } = await step();
  assert.ok(all(tree, 'Image').length > 0 && all(tree, 'Raster').length > 0, 'some of each');
  for (let i = 1; i <= 5; i++) {
    await answer($, advance, crowded(i), CROWDED);
    await advance(300);
    const { counts } = await step();
    for (const [key, n] of counts) assert.ok(n <= 1, `update ${i}: ${key} sent ${n} times`);
    for (const id of ['cost_per_turn', 'spend']) assert.equal(counts.get(`chart-${id}`), 1, `update ${i}: ${id} sent once`);
  }
});

test('a change that resizes one chart and moves another: one render carries both, no blit', async () => {
  const { $, advance, render } = await bootPane();
  const step = sends($, render);
  await step();
  const o = nudged(3, ['cost_per_turn']);
  const heat = o.charts.find((c) => c.id === 'tool_calls')!;
  heat.spec.series = [...heat.spec.series, ...heat.spec.series];
  const blits = $.ui.blits.length;
  await answer($, advance, o);
  const asked = $.ui.invalidates['ui.render'] ?? 0;
  await advance(300);
  assert.equal($.ui.blits.length, blits, 'nothing blitted');
  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'the pictures ask for one render');
  const { counts } = await step();
  assert.equal(counts.get('chart-cost_per_turn'), 1);
  assert.equal(counts.get('chart-tool_calls'), 1);
  for (const [key, n] of counts) assert.equal(n, 1, key);
});

test('a blit-only change: the next tree carries exactly what was blitted', async () => {
  const { $, advance, render } = await bootPane();
  await render();
  const blits = $.ui.blits.length;
  await answer($, advance, nudged(2));
  const sent = $.ui.blits.slice(blits) as { key: string; source?: { png: string } }[];
  assert.ok(sent.length > 0, 'the moved charts were blitted');
  const tree = await render();
  for (const b of sent) {
    const n = all(tree, 'Image').find((x) => x.props?.key === b.key);
    assert.equal((n?.props?.source as { png: string } | undefined)?.png, b.source?.png, b.key);
  }
});

test('a spec that moves but draws the same picture sends nothing', async () => {
  const { $, advance, render } = await bootPane();
  await render();
  await advance(400);
  const wasm = chartsRenderer()!;
  const renders = wasm.renders;
  const blits = $.ui.blits.length;
  const asked = $.ui.invalidates['ui.render'] ?? 0;
  // A field the chart does not draw: a new key, the same PNG (as a value that moves below a pixel).
  const o = raw();
  (o.charts.find((c) => c.id === 'spend')!.spec as unknown as Record<string, unknown>).note = 'not drawn';
  await answer($, advance, o);
  await advance(300);
  assert.equal(wasm.renders, renders + 1, 'drawn once, to find it is the same');
  assert.equal($.ui.blits.length, blits, 'not blitted');
  assert.ok(($.ui.invalidates['ui.render'] ?? 0) - asked <= 1, 'no render asked for by the pictures');
  await answer($, advance, raw());
  assert.equal(wasm.renders, renders + 2, 'and its key follows the spec');
  assert.equal($.ui.blits.length, blits);
});

// -- a resize ------------------------------------------------------------------

/** The jobs at `to` columns that differ from every job at `from`: what a resize draws again. */
const moved = (o: Overview, from: number, to: number) => {
  const was = new Set(pictureJobs(o, from).map((j) => `${j.key}|${j.cols}x${j.rows}|${j.cells}|${JSON.stringify(j.spec)}`));
  return pictureJobs(o, to).filter((j) => !was.has(`${j.key}|${j.cols}x${j.rows}|${j.cells}|${JSON.stringify(j.spec)}`));
};

const overviewQueries = ($: FakeEngine): string[] => $.process.calls.filter((argv) => argv[2] === 'overview').map((argv) => argv.join(' '));

test('a resize in steps draws the charts once, after the last step settles', async () => {
  const { $, surface, advance, render } = await bootPane({ env: { CCTOP_PANE_CHARTS: 'cells' } });
  await render();
  await advance(400); // the first pictures' trailing render
  const wasm = chartsRenderer()!;
  const widths = [115, 108, 101, 99];
  for (const w of widths) $.process.script[OVERVIEW_ARGV(w)] = ok(JSON.stringify(fixture('overview-b')));
  const renders = wasm.renders;
  const queries = overviewQueries($).length;
  const asked = $.ui.invalidates['ui.render'] ?? 0;
  for (const w of widths) {
    surface.bodyColumns = w;
    await render();
    await advance(100);
  }
  await advance(RESIZE_SETTLE_MS - 110);
  assert.equal(wasm.renders, renders, 'nothing drawn while the size moves');
  assert.equal(overviewQueries($).length, queries, 'nothing read while the size moves');
  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 0, 'no render asked for');
  await advance(20);
  const redrawn = moved(B(), 122, 99).length;
  assert.ok(redrawn > 0);
  assert.equal(wasm.renders, renders + redrawn, 'one pass, at the last width');
  assert.deepEqual(overviewQueries($).slice(queries), [OVERVIEW_ARGV(99)], 'one read, at the last width');
  await advance(300);
  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render asked for by the pictures');
  assert.equal(wasm.renders, renders + redrawn, 'and nothing after it');
});

test('a data change during a resize waits for the settle and is drawn with it', async () => {
  const { $, surface, advance, render } = await bootPane();
  await render();
  const wasm = chartsRenderer()!;
  const changed = nudged(4);
  $.process.script[OVERVIEW_ARGV(99)] = ok(JSON.stringify(changed));
  // The idle poll's phase, to the 100 ms; the resize then starts 100 to
  // 200 ms before the next one, so it lands inside the settle.
  await advance(400);
  let at = overviewQueries($).length;
  for (let waited = 0; overviewQueries($).length === at && waited < 11_000; waited += 100) await advance(100);
  assert.ok(overviewQueries($).length > at, 'an idle poll');
  await advance(10_000 - 200);
  const queries = overviewQueries($).length;
  assert.equal(queries, at + 1, 'no poll yet');
  const renders = wasm.renders;
  const blits = $.ui.blits.length;
  surface.bodyColumns = 99;
  await render();
  await advance(150);
  await advance(RESIZE_SETTLE_MS - 160);
  assert.ok(overviewQueries($).length > queries, 'the poll answered inside the settle');
  assert.equal(wasm.renders, renders, 'no wasm call before the settle');
  assert.equal($.ui.blits.length, blits, 'no blit before the settle');
  await advance(20);
  await advance(300);
  // Every box that moved, and the changed spend chart whatever its box did: once each.
  const want = new Set([...moved(B(), 122, 99).map((j) => j.key), 'chart-spend', 'chart-cost_per_turn']);
  assert.equal(wasm.renders, renders + want.size, 'one pass after it, the change in it');
  const tree = await render();
  const spend = all(tree, 'Image').find((n) => n.props?.key === 'chart-spend');
  assert.ok(spend !== undefined);
  const job = pictureJobs(overviewOf(changed)!, 99).find((j) => j.key === 'chart-spend')!;
  assert.deepEqual([spend.props?.columns, spend.props?.rows], [job.cols, job.rows]);
});

test('a refresh already past its first step when a resize starts draws nothing: the settle draws once', async () => {
  const { $, surface, advance, render } = await bootPane();
  await render();
  await advance(400);
  const wasm = chartsRenderer()!;
  $.process.script[OVERVIEW_ARGV(99)] = ok(JSON.stringify(nudged(5)));
  // A data change starts a refresh, held where it reads the cell's pixels.
  let release!: () => void;
  $.state.hold = new Promise<void>((resolve) => (release = resolve));
  const gets = $.state.gets.length;
  await answer($, advance, nudged(5));
  assert.ok($.state.gets.length > gets, 'the refresh is in flight');
  const renders = wasm.renders;
  // The drag starts, then the held read answers.
  surface.bodyColumns = 99;
  await render();
  $.state.hold = null;
  release();
  await advance(RESIZE_SETTLE_MS - 10);
  assert.equal(wasm.renders, renders, 'the refresh in flight draws nothing while the size moves');
  await advance(20);
  await advance(300);
  const want = new Set([...moved(B(), 122, 99).map((j) => j.key), 'chart-spend', 'chart-cost_per_turn']);
  assert.equal(wasm.renders, renders + want.size, 'one pass, after the settle, the change in it');
});

test('a resize that changes the turns that fit draws once, with the new answer', async () => {
  const { $, surface, advance, render } = await bootPane();
  await render();
  await advance(400);
  const wasm = chartsRenderer()!;
  assert.notEqual(maxTurnsFor(99), maxTurnsFor(122));
  // The read at the new width is slow: it answers only when released.
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  $.process.script[OVERVIEW_ARGV(99)] = async () => {
    await held;
    return ok(JSON.stringify(nudged(7)));
  };
  const renders = wasm.renders;
  const asked = $.ui.invalidates['ui.render'] ?? 0;
  surface.bodyColumns = 99;
  await render();
  await advance(RESIZE_SETTLE_MS + 10);
  await advance(300);
  assert.deepEqual(overviewQueries($).slice(-1), [OVERVIEW_ARGV(99)], 'the read at the new width');
  assert.equal(wasm.renders, renders, 'nothing drawn before its answer');
  release();
  await advance(1);
  await advance(300);
  const want = new Set([...moved(B(), 122, 99).map((j) => j.key), 'chart-spend', 'chart-cost_per_turn']);
  assert.equal(wasm.renders, renders + want.size, 'one pass, with the answer');
  // The answer's text asks for one render as any data change does; the pictures for one more.
  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 2, 'the answer and one picture pass');
});

test('a render at the same width starts no settle', async () => {
  const { $, advance, render } = await bootPane();
  await render();
  await advance(400);
  const pending = $.clock.pending();
  const renders = chartsRenderer()!.renders;
  await render();
  assert.equal($.clock.pending(), pending);
  await advance(400);
  assert.equal(chartsRenderer()!.renders, renders);
});

test('a reload or a close during the settle cancels it', async () => {
  const one = await bootPane();
  await one.render();
  one.surface.bodyColumns = 99;
  await one.render();
  assert.ok(one.$.clock.pending() > 0);
  register(fakeOn(one.$, { surface: one.surface }).on, {});
  assert.equal(one.$.clock.pending(), 0, 'register again: no timer left');
  const two = await bootPane();
  await two.render();
  two.surface.bodyColumns = 99;
  await two.render();
  await two.dispatch<CommandRunResult>('command.run', { command: 'cctop-pane', args: 'close', origin: { kind: 'composer' } });
  await two.advance(0);
  assert.equal(two.$.clock.pending(), 0, 'closed: no timer left');
});


// -- the send trace --------------------------------------------------------------

const TRACE = /^cctop: send (blit|tree) (\S+) (\d+)B ([0-9a-f]{8}) (\d{13})$/;

async function sha8(text: string): Promise<string> {
  const subtle = (globalThis as unknown as { crypto: { subtle: { digest(a: string, d: Uint8Array): Promise<ArrayBuffer> } } }).crypto.subtle;
  const d = new Uint8Array(await subtle.digest('SHA-256', new TextEncoder().encode(text)));
  return [...d.subarray(0, 4)].map((b) => b.toString(16).padStart(2, '0')).join('');
}

test('CCTOP_PANE_TRACE=1 logs every send once, with its size and hash', async () => {
  const { $, advance, render } = await bootPane({ env: { CCTOP_PANE_TRACE: '1' } });
  // What each key carried, by blit or by tree; the sends this test expects.
  const carried = new Map<string, string>();
  const want: { how: string; key: string; data: string }[] = [];
  const takeTree = (tree: RenderElement | undefined) => {
    for (const n of all(tree, 'Image')) {
      const key = String(n.props?.key);
      const png = (n.props?.source as { png: string }).png;
      if (carried.get(key) !== png) want.push({ how: 'tree', key, data: png });
      carried.set(key, png);
    }
  };
  takeTree(await render());
  await advance(400);
  const blits = $.ui.blits.length;
  await answer($, advance, nudged(2));
  for (const b of $.ui.blits.slice(blits) as { key: string; source?: { png: string }; cells?: string }[]) {
    const data = b.source?.png ?? String(b.cells);
    want.push({ how: 'blit', key: b.key, data });
    carried.set(b.key, data);
  }
  assert.ok($.ui.blits.length > blits, 'the change was blitted');
  takeTree(await render());
  await advance(1);
  const lines = $.ui.logs.filter((l) => l.startsWith('cctop: send'));
  for (const l of lines) assert.match(l, TRACE);
  const got = lines.map((l) => {
    const m = TRACE.exec(l)!;
    return { how: m[1]!, key: m[2]!, bytes: Number(m[3]), hash: m[4]! };
  });
  // The hashes finish in any order; each line carries the time of its send.
  const line = (how: string, key: string, bytes: number, hash: string) => `${how} ${key} ${bytes}B ${hash}`;
  const expected = await Promise.all(want.map(async (w) => line(w.how, w.key, w.data.length, await sha8(w.data))));
  assert.deepEqual(
    got.map((g) => line(g.how, g.key, g.bytes, g.hash)).sort(),
    expected.sort(),
    'one line per send, with its size and hash: the tree once, then each blit; the tree after the blits carries nothing new',
  );
});

test('CCTOP_PANE_TRACE=1 with cells: a cell blit is no picture, nothing is traced', async () => {
  const { $, advance, render } = await bootPane({ env: { CCTOP_PANE_CHARTS: 'cells', CCTOP_PANE_TRACE: '1' } });
  await render();
  const blits = $.ui.blits.length;
  await answer($, advance, nudged(2));
  await render();
  await advance(1);
  assert.ok($.ui.blits.length > blits, 'the change went out as cell blits');
  assert.deepEqual($.ui.logs.filter((l) => l.startsWith('cctop: send')), []);
});

test('without CCTOP_PANE_TRACE nothing is traced', async () => {
  const { $, advance, render } = await bootPane();
  await render();
  await answer($, advance, nudged(2));
  await render();
  await advance(1);
  assert.deepEqual($.ui.logs.filter((l) => l.startsWith('cctop: send')), []);
});
