import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { CommandRunResult, ProcessRunResult, RenderElement, RenderNode } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, imageBytes, paneRender, textOf, type FakeEngine, type ProcessScript } from './harness';
import { RESIZE_SETTLE_MS, chartsRenderer, register } from '../../plugin/hooks/pane';
import { initialModel, reduce } from '../../plugin/hooks/model';
import { renderToText } from './render';
import { whole } from './slices';
import { fixture, older } from './fixture';
import { pageJobs, pageOf } from '../../plugin/hooks/views/overview-page';
import { IMAGE_MAX_CELLS, PROBE_KEY, PROBE_PNG, clipCells, drawPicture, fromBase64, imagePlan, toBase64, instantiateCharts, type ChartRenderer, type ChartsMode, type Picture } from '../../plugin/hooks/charts';
import {
  PAIRS,
  SPARKLINE,
  TOTALS,
  axisLabel,
  barKey,
  chartKey,
  dims,
  layout,
  maxTurnsFor,
  overviewOf,
  pictureJobs,
  renderOverviewCharts,
  tokens,
  sectionWidth,
  turnAreas,
  turnNumbers,
  PALETTES,
  turnScope,
  turnsIn,
  type ChartElements,
  type Overview,
  type Pictures,
} from '../../plugin/hooks/views/overview-charts';
import { formatTokensTui, formatUsd } from '../../plugin/hooks/views/format';

// The overview in the pane (mod-pane US-007) from `cctop query overview` on
// fixture B (tests/pane/fixtures/overview-b.json) and on a synthetic 300-turn
// session at the turns that fit 105 columns (overview-long.json), the
// pictures drawn by the shipped charts.wasm the way pane.tsx draws them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses) as unknown as ChartElements;

let rendererP: Promise<ChartRenderer> | null = null;
function renderer(): Promise<ChartRenderer> {
  rendererP ??= (async () => {
    const bytes = readFileSync(join(repo, 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return rendererP;
}

/** The pictures pane.tsx would hand the view at `columns` in `mode`. */
async function picturesAt(o: Overview, columns: number, mode: ChartsMode): Promise<Map<string, Picture>> {
  const wasm = await renderer();
  const out = new Map<string, Picture>();
  const jobs = pictureJobs(o, columns);
  const plan = imagePlan(jobs, mode);
  for (const job of jobs) {
    const p = drawPicture(wasm, job, plan.has(job.key) ? 'image' : 'cells');
    if (p !== null) out.set(job.key, p);
  }
  return out;
}

const asPictures = (m: Map<string, Picture>): Pictures => ({ get: (k) => m.get(k) });

type Opts = { mode?: ChartsMode; readouts?: Record<string, number>; picked?: [string, number][] };

async function draw(o: Overview, columns: number, opts: Opts = {}): Promise<{ tree: RenderElement; lines: string[] }> {
  const pics = await picturesAt(o, columns, opts.mode ?? 'cells');
  const picked = opts.picked ?? [];
  const tree = renderOverviewCharts(o, columns, {
    el,
    pictures: asPictures(pics),
    readouts: opts.readouts ?? {},
    actions: { readout: (chart, turn) => picked.push([chart, turn]) },
  });
  return { tree, lines: renderToText(tree, columns) };
}

const B = (): Overview => overviewOf(older('overview-b'))!;
const LONG = (): Overview => overviewOf(older('overview-long'))!;

type Node = { type: string; props?: Record<string, unknown>; children?: RenderNode[] };

function walk(node: RenderNode | undefined, visit: (n: Node) => void): void {
  if (node === undefined || typeof node === 'string' || node.type === 'engine') return;
  const n = node as Node;
  visit(n);
  for (const c of n.children ?? []) walk(c, visit);
}

function all(tree: RenderElement, type: string): Node[] {
  const out: Node[] = [];
  walk(tree, (n) => {
    if (n.type === type) out.push(n);
  });
  return out;
}

const pictureOf = (tree: RenderElement, key: string): Node | undefined =>
  [...all(whole(tree), 'Raster'), ...all(tree, 'Image')].find((n) => n.props?.key === key);

function fits(lines: string[], columns: number): void {
  for (const row of lines) assert.ok([...row].length <= columns, `row wider than ${columns}: ${JSON.stringify(row)}`);
}

/** Is `want` a subsequence of `have`? Returns the first line of `want` not found in order. */
function missing(want: string[], have: string[]): string | null {
  let i = 0;
  for (const w of want) {
    while (i < have.length && have[i] !== w) i++;
    if (i >= have.length) return w;
    i++;
  }
  return null;
}

/** Lines split into what spans the width and the two columns of a pair (`│` after `left` cells). */
function streams(lines: string[], columns: number): { full: string[]; left: string[]; right: string[] } {
  const l = layout(columns);
  const at = 1 + l.left;
  const out = { full: [] as string[], left: [] as string[], right: [] as string[] };
  for (const line of lines) {
    if (l.two && line.slice(at, at + 1) === '│') {
      out.left.push(line.slice(0, at).replace(/\s+$/, ''));
      out.right.push(line.slice(at + 1).replace(/\s+$/, ''));
    } else out.full.push(line.replace(/\s+$/, ''));
  }
  return out;
}

// Row identity with the TUI (src/ui/overview_view.rs, snapshots overview_b_*):
// at the same width the pane draws every row the TUI draws — the charts cell
// for cell, at the same sizes, the labels, verdicts, legends and axes — in
// the same order; the pane only adds the readout rows its hover reveals into.
test('fixture B: the pane draws the TUI\'s rows at 80, 105, 122 and 190 columns', async () => {
  for (const columns of [80, 105, 122, 190]) {
    const snap = readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__overview_view__tests__overview_b_${columns}.snap`), 'utf8');
    const tui = snap.split('\n---\n')[1].split('\n').map((l) => l.replace(/\s+$/, ''));
    while (tui.length > 0 && tui[tui.length - 1] === '') tui.pop();
    const { lines } = await draw(B(), columns);
    fits(lines, columns);
    const want = streams(tui, columns);
    const have = streams(lines, columns);
    for (const part of ['full', 'left', 'right'] as const) {
      const gone = missing(want[part], have[part]);
      assert.equal(gone, null, `${columns} columns, ${part}: the TUI row ${JSON.stringify(gone)} is not drawn\n${JSON.stringify(have[part], null, 1)}`);
    }
    assert.ok(want.left.length > 10 === layout(columns).two, `${columns}: pairs side by side from ${PAIRS}`);
  }
});

test('the turns that fit are the TUI\'s: two cells a turn beside the heat map\'s names', () => {
  // overview_t_122 (fixture T, 56 turns) reads "last 20 turns" at 122 columns.
  assert.equal(maxTurnsFor(122), 20);
  assert.equal(maxTurnsFor(105), 16);
  assert.equal(maxTurnsFor(99), 39);
  assert.equal(maxTurnsFor(59), 19);
  for (const columns of [59, 80, 99, 105, 122, 190]) {
    const l = layout(columns);
    const narrowest = l.two ? l.right : l.inner;
    assert.ok(maxTurnsFor(columns) * 2 + 13 + TOTALS <= narrowest, `${columns}`);
  }
});

test('width forms: two columns at 105, stacked at 99, one row of cells at 59; nothing overflows', async () => {
  const o = B();
  const at105 = await draw(o, 105);
  const at99 = await draw(o, 99);
  const at59 = await draw(o, 59);
  for (const [columns, d] of [[105, at105], [99, at99], [59, at59]] as const) fits(d.lines, columns);
  assert.ok(at105.lines.some((l) => l.includes(' │ ')), 'a pair at 105');
  assert.ok(!at99.lines.some((l) => l.includes(' │ ')), 'stacked at 99');
  assert.ok(!at59.lines.some((l) => l.includes(' │ ')), 'stacked at 59');
  // At 105 and 99 the charts are drawn at the TUI's sizes for their section.
  for (const [columns, d] of [[105, at105], [99, at99]] as const) {
    const l = layout(columns);
    for (const c of o.charts) {
      const want = dims(c, sectionWidth(l, c.id));
      const p = pictureOf(d.tree, chartKey(c.id));
      assert.ok(p !== undefined, `${columns} ${c.id}`);
      assert.deepEqual([p.props?.columns, p.props?.rows], [want.cols, want.rows], `${columns} ${c.id}`);
    }
    assert.equal(pictureOf(d.tree, chartKey('spend'))?.props?.rows, 8);
  }
  // Below 60: every chart one row of cells (a sparkline), even where pictures could be drawn.
  const imaged = await draw(o, 59, { mode: 'image' });
  for (const d of [at59, imaged]) {
    assert.equal(all(d.tree, 'Image').length, 0, 'cells below 60');
    const rasters = all(whole(d.tree), 'Raster');
    assert.ok(rasters.length >= 5);
    for (const r of rasters) assert.equal(r.props?.rows, 1, String(r.props?.key));
  }
  assert.ok(SPARKLINE === 60 && PAIRS === 100);
});

test('pictures where the terminal draws them: one keyed Image per chart, at its cells, with an alt; no text inside', async () => {
  const { tree, lines } = await draw(B(), 122, { mode: 'image' });
  const images = all(tree, 'Image');
  assert.deepEqual(
    images.map((i) => i.props?.key).sort(),
    [barKey('cache'), barKey('context'), ...['context', 'spend', 'cost_per_turn', 'cache', 'tool_calls'].map(chartKey)].sort(),
  );
  for (const i of images) {
    const source = i.props?.source as { png?: string };
    assert.deepEqual([...Buffer.from(source.png ?? '', 'base64').slice(0, 4)], [0x89, 0x50, 0x4e, 0x47], String(i.props?.key));
    assert.ok(typeof i.props?.alt === 'string' && (i.props.alt as string).length > 0, String(i.props?.key));
  }
  assert.equal(all(whole(tree), 'Raster').length, 0);
  // The labels stay text beside the picture: the axis and the title are drawn as rows.
  assert.ok(lines.some((l) => l.startsWith(' Context window  142k of 1M')));
  assert.ok(lines.some((l) => /^ 1M\s+▒+$/.test(l)), JSON.stringify(lines.slice(0, 14)));
});

test('the query\'s cells when the wasm is not there, drawn at their own size', async () => {
  const o = B();
  const pics = new Map<string, Picture>();
  for (const job of pictureJobs(o, 122)) {
    const p = drawPicture(null, job, 'image');
    if (p !== null) pics.set(job.key, p);
  }
  const tree = renderOverviewCharts(o, 122, { el, pictures: asPictures(pics) });
  const ctx = pictureOf(tree, chartKey('context'))!;
  assert.equal(ctx.type, 'Raster');
  const fallback = o.charts.find((c) => c.id === 'context')!.fallback!;
  assert.deepEqual([ctx.props?.columns, ctx.props?.rows, ctx.props?.cells], [fallback.cols, fallback.rows, fallback.cells]);
});

test('a box wider than an Image may be is drawn as cells; the query\'s cells never make the sparkline taller', async () => {
  const wasm = await renderer();
  const o = B();
  const job = pictureJobs(o, 122).find((j) => j.key === chartKey('context'))!;
  const wide = { ...job, cols: IMAGE_MAX_CELLS + 1 };
  const p = drawPicture(wasm, wide, 'image')!;
  assert.equal(p.kind, 'raster');
  assert.equal(p.cols, IMAGE_MAX_CELLS + 1);
  assert.equal(drawPicture(wasm, { ...job, cols: IMAGE_MAX_CELLS }, 'image')?.kind, 'image');
  // No wasm: the query's cells (8 rows for the context chart) fit a full chart, not a one-row sparkline.
  assert.equal(job.fallback!.rows > 1, true);
  assert.equal(drawPicture(null, { ...job, rows: 1, cells: true }, 'cells'), null);
  assert.equal(drawPicture(null, job, 'cells')?.rows, job.fallback!.rows);
});

test('no wasm: the query\'s cells are cut to a narrower box, row by row, never drawn past it', () => {
  const o = B();
  const job = pictureJobs(o, 122).find((j) => j.key === chartKey('context'))!;
  const fb = job.fallback!;
  const narrow = drawPicture(null, { ...job, cols: fb.cols - 5 }, 'cells')!;
  assert.equal(narrow.kind, 'raster');
  assert.deepEqual([narrow.cols, narrow.rows], [fb.cols - 5, fb.rows]);
  const all = fromBase64(fb.cells)!;
  const cut = fromBase64((narrow as { cells: string }).cells)!;
  assert.equal(cut.length, (fb.cols - 5) * fb.rows * 12);
  // Row 2 starts with row 2 of the query's cells.
  const row = (fb.cols - 5) * 12;
  assert.deepEqual([...cut.subarray(2 * row, 2 * row + 12)], [...all.subarray(2 * fb.cols * 12, 2 * fb.cols * 12 + 12)]);
  // A box as wide or wider keeps the cells as they are; cells that don't decode draw nothing.
  assert.equal((drawPicture(null, { ...job, cols: fb.cols + 3 }, 'cells') as { cells: string }).cells, fb.cells);
  assert.equal(clipCells({ cols: 4, rows: 1, cells: 'AAAA' }, 2), null);
  assert.equal(toBase64(fromBase64(fb.cells)!), fb.cells);
});

test('before the pictures are drawn: blank boxes of their size, the labels already there', () => {
  const o = B();
  const tree = renderOverviewCharts(o, 122, { el });
  assert.equal(all(whole(tree), 'Raster').length + all(tree, 'Image').length, 0);
  const lines = renderToText(tree, 122);
  assert.ok(lines.some((l) => l.startsWith(' 1M')));
  assert.ok(lines.some((l) => /^ Spend +\$18\.75 · /.test(l)), JSON.stringify(lines));
});

// Hover (spec §3): no code runs on hover, so every per-turn readout is drawn
// beforehand, hidden, and revealed through its turn's scope. The targets are
// in the flow (an absolute Box passes the pointer to its parent, per the
// d.ts): the turn-numbers row is one keyed Box per turn column.
test('hover: each turn column has an in-flow keyed Box that reveals its readout; its Button pins it', async () => {
  const o = B();
  const picked: [string, number][] = [];
  const { tree, lines } = await draw(o, 105, { picked });
  for (const id of ['cost_per_turn', 'cache', 'tool_calls']) {
    const c = o.charts.find((x) => x.id === id)!;
    const n = turnsIn(c.spec);
    const pic = pictureOf(tree, chartKey(id))!;
    const cols = pic.props?.columns as number;
    const areas = all(tree, 'Box').filter((b) => String(b.props?.key).startsWith(`hover-${id}-`));
    assert.equal(areas.length, n, `${id}: one area per turn`);
    let x = 0;
    let numbers = '';
    for (const [i, a] of areas.entries()) {
      const turn = c.spec.x.from + i;
      assert.notEqual(a.props?.position, 'absolute', `${id} turn ${turn}: in the flow`);
      assert.ok((a.props?.width as number) >= 2, `${id}: two cells a turn at least`);
      assert.deepEqual(a.props?.hover, { scope: turnScope(id, turn), backgroundColor: PALETTES.dark.track });
      const button = (a.children ?? []).find((ch) => typeof ch === 'object' && ch.type === 'Button') as Node | undefined;
      assert.equal(button?.props?.key, `turn-${id}-${turn}`, `${id} turn ${turn}: a Button inside`);
      assert.equal((button?.props?.label as string).length, a.props?.width);
      numbers += button?.props?.label as string;
      x += a.props?.width as number;
    }
    assert.equal(x, cols, `${id}: the areas cover the chart's width`);
    // The row reads as the TUI's turn numbers.
    const want = turnNumbers(c.spec, cols).reduce((t, p) => t + ' '.repeat(p.at - t.length) + p.label, '');
    assert.equal(numbers.trimEnd(), want, id);
    // The readouts: hidden, revealed in the turn's scope, the readout's own text.
    const reveals = all(tree, 'Box').filter((b) => b.props?.display === 'none' && String((b.props?.hover as { scope?: string })?.scope).startsWith(`cctop-${id}-turn-`));
    assert.equal(reveals.length, c.readouts.length, id);
    for (const r of c.readouts) {
      const box = reveals.find((b) => (b.props?.hover as { scope: string }).scope === turnScope(id, r.x));
      assert.ok(box !== undefined, `${id} turn ${r.x}`);
      assert.deepEqual(box.props?.hover, { scope: turnScope(id, r.x), display: 'flex' });
      assert.equal(box.props?.key, `readout-${id}-${r.x}`);
      assert.ok(textOf(box.children).includes(r.text.slice(0, 20)), `${id} turn ${r.x}: ${textOf(box.children)}`);
    }
    presses.get(`turn-${id}-3`)?.();
  }
  assert.deepEqual(picked, [['cost_per_turn', 3], ['cache', 3], ['tool_calls', 3]]);
  // By default the latest turn's readout shows; a picked turn's replaces it.
  const cost = o.charts.find((c) => c.id === 'cost_per_turn')!;
  assert.ok(lines.some((l) => l.includes(cost.readouts.at(-1)!.text.slice(0, 30))));
  const pickedLines = (await draw(o, 105, { readouts: { cost_per_turn: 2 } })).lines;
  assert.ok(pickedLines.some((l) => l.includes('Turn 2 · $5.95. A costly turn')), JSON.stringify(pickedLines));
  assert.ok(!pickedLines.some((l) => l.includes(cost.readouts.at(-1)!.text.slice(0, 30))));
});

test('narrow columns: a turn without a whole cell shares an area with the next (spec §8)', () => {
  const spec = { ...B().charts.find((c) => c.id === 'cost_per_turn')!.spec };
  assert.equal(turnsIn(spec), 6);
  const two = turnAreas(spec, 4);
  assert.deepEqual(two.map((a) => a.turns), [[1, 2], [3, 4], [5, 6]]);
  assert.deepEqual(two.map((a) => [a.x0, a.x1]), [[0, 1], [1, 2], [2, 4]]);
  const one = turnAreas(spec, 12);
  assert.equal(one.length, 6);
  assert.deepEqual([one[0]!.x0, one.at(-1)!.x1], [0, 12]);
});

test('a 300-turn session: the per-turn charts show the last turns that fit at two cells each, labelled; context spans the whole', async () => {
  const o = LONG();
  const { tree, lines } = await draw(o, 105);
  fits(lines, 105);
  const n = maxTurnsFor(105);
  for (const id of ['cost_per_turn', 'cache', 'tool_calls']) {
    const c = o.charts.find((x) => x.id === id)!;
    assert.equal(c.label, `last ${n} turns`);
    assert.equal(turnsIn(c.spec), n);
    assert.equal(c.spec.x.from, 300 - n + 1);
    const pic = pictureOf(tree, chartKey(id))!;
    assert.ok((pic.props?.columns as number) >= 2 * n, `${id}: ${String(pic.props?.columns)} cells for ${n} turns`);
    assert.equal(all(tree, 'Box').filter((b) => String(b.props?.key).startsWith(`hover-${id}-`)).length, n);
    assert.ok(all(tree, 'Button').some((b) => b.props?.key === `turn-${id}-${300 - n + 1}`), `${id}: the first turn shown is numbered`);
  }
  assert.ok(lines.some((l) => new RegExp(`Cost per turn .* · last ${n} turns$`).test(l)), JSON.stringify(lines));
  assert.ok(lines.some((l) => new RegExp(`Prompt cache .* · last ${n} turns│Tool calls per turn .* · last ${n} turns$`).test(l)), JSON.stringify(lines));
  // Context covers turn 1 to 300, now at its end.
  assert.ok(lines.some((l) => /^ {6}turn 1 +300 · now · \S+$/.test(l)), JSON.stringify(lines));
});

test('the footer says what the dollars are, wrapped rather than cut in a narrow pane', async () => {
  const { lines } = await draw(B(), 105);
  assert.equal(lines.at(-1), ' spent so far $18.75 at API prices');
  const narrow = (await draw(B(), 34)).lines;
  assert.deepEqual(narrow.slice(-2), [' spent so far $18.75 at API', ' prices']);
});

test('the whole Console with the overview stays under the engine\'s 2000 nodes at 190 columns', async () => {
  for (const o of [B(), LONG()]) {
    const { tree } = await draw(o, 190);
    let nodes = 0;
    walk(tree, () => {
      nodes += 1;
    });
    assert.ok(nodes < 1500, `${nodes} nodes`);
  }
});

// PRD 1–7 contributions the overview carries (US-011): each is drawn when the
// object has it and gone when it does not.
function edit(id: string, f: (c: Record<string, unknown>) => void): Overview {
  const raw = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: Record<string, unknown>[] };
  f(raw.charts.find((c) => c.id === id)!);
  return overviewOf(raw)!;
}

test('PRD 1: located rebuilds come with the habit that avoids each, and the section is gone without them', async () => {
  const none = await draw(B(), 105);
  assert.ok(!none.lines.some((l) => l.includes('How to avoid each rebuild')));
  const o = edit('cache', (c) => {
    c.prevent = [{ turn: 4, kind: 'tools_changed', cause: 'a new MCP tool loaded', tokens: 112_000, habit: 'Connect the MCP servers you need before your first prompt.' }];
    (c.readouts as { x: number; text: string }[])[3] = { x: 4, text: 'Turn 4: rebuilt because a new MCP tool loaded (after settings change).' };
  });
  const { tree, lines } = await draw(o, 105);
  assert.ok(lines.some((l) => l.includes('How to avoid each rebuild')), JSON.stringify(lines));
  assert.ok(lines.some((l) => /^ turn 4 {2}a new MCP tool loaded · 112k/.test(l)), JSON.stringify(lines));
  assert.ok(lines.some((l) => l.startsWith(' ' + ' '.repeat(8) + 'Connect the MCP servers')), JSON.stringify(lines));
  const reveal = all(tree, 'Box').find((b) => (b.props?.hover as { scope?: string })?.scope === turnScope('cache', 4) && b.props?.display === 'none');
  assert.ok(textOf(reveal?.children).includes('after settings change'));
});

test('PRD 3: the composition bar with its age is drawn while a capture exists, and gone without one', async () => {
  const withBar = await draw(B(), 105);
  assert.ok(pictureOf(withBar.tree, barKey('context')) !== undefined);
  assert.ok(withBar.lines.some((l) => l.includes('per /context, 2m ago')));
  assert.ok(withBar.lines.some((l) => l.includes('■ system + tools 41k')));
  const o = edit('context', (c) => {
    delete c.bar;
    delete c.bar_legend;
    delete c.bar_fallback_cells;
    delete c.note;
  });
  const { tree, lines } = await draw(o, 105);
  assert.equal(pictureOf(tree, barKey('context')), undefined);
  assert.ok(!lines.some((l) => l.includes('per /context') || l.includes('system + tools 41k')));
  assert.ok(!pictureJobs(o, 105).some((j) => j.key === barKey('context')));
});

test('PRD 2, 4, 7: the spend limit, the budget and the hook overhead reach the screen as the object words them', async () => {
  const o = edit('spend', (c) => {
    (c.legend as unknown[]).push({ role: 'crit', text: 'spend limit $50.00' }, { role: 'warn', text: 'budget $25.00 · halts in ~40 min' });
    (c.readouts as unknown[]).push({ x: 600, text: 'chain total $31.20' });
  });
  const tools = (o.charts.find((c) => c.id === 'tool_calls')!.verdict = { level: 'watch', text: 'Hooks add 820 ms a turn.', todo: 'Do: check the slow hook.', metricId: 'verdict_tool_calls' });
  const { lines } = await draw(o, 105);
  assert.ok(lines.some((l) => l.includes('■ spend limit $50.00')), JSON.stringify(lines));
  assert.ok(lines.some((l) => l.includes('budget $25.00 · halts in ~40 min')), JSON.stringify(lines));
  assert.ok(lines.some((l) => l.includes(`Watch  ${tools.text}`)), JSON.stringify(lines));
  const plain = await draw(B(), 105);
  assert.ok(!plain.lines.some((l) => l.includes('spend limit') || l.includes('budget') || l.includes('Hooks add')));
});

test('the key\'s glyphs come from the query: the shape of the mark, `■` without one', async () => {
  const o = overviewOf(
    ((raw: { charts: { id: string; legend: unknown[] }[] }) => {
      raw.charts.find((c) => c.id === 'cache')!.legend = [
        { role: 'crit', text: 'rebuilt', glyph: '▚' },
        { role: 'warn', text: 'an older binary' },
      ];
      return raw;
    })(JSON.parse(JSON.stringify(older('overview-b')))),
  )!;
  const { lines } = await draw(o, 105);
  assert.ok(lines.some((l) => l.includes('▚ rebuilt  ■ an older binary')), JSON.stringify(lines));
});

test('a marker\'s key names the shape on screen: cells draw a line or a dash, a picture a dot', async () => {
  const raw = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: { id: string; legend: unknown[] }[] };
  const legend = (id: string) => raw.charts.find((c) => c.id === id)!.legend;
  legend('spend').push({ role: 'warn', text: 'budget $25.00', glyph: '━' });
  legend('cost_per_turn').push({ role: 'warn', text: 'past 200k', glyph: '━' });
  legend('cache').push({ role: 'warn', text: 'thinking dropped', glyph: '━' });
  const o = overviewOf(raw)!;
  const has = (ls: string[], t: string) => assert.ok(ls.some((l) => l.includes(t)), `${t}\n${JSON.stringify(ls)}`);
  const cells = (await draw(o, 105)).lines;
  for (const t of ['┃ turn 2 ·', '━ budget', '━ past 200k', '━ thinking dropped']) has(cells, t);
  const drawn = (await draw(o, 105, { mode: 'image' })).lines;
  // A threshold is a dashed line in a picture too.
  for (const t of ['● turn 2 ·', '━ budget', '● past 200k', '● thinking dropped']) has(drawn, t);
});

test('PRD 2, 4, 5, 7: the markers\' legend rows and readout sentences are drawn when the object has them, and gone when it does not', async () => {
  const raw = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: { id: string; legend: unknown[]; readouts: { x: number; text: string }[] }[] };
  const chart = (id: string) => raw.charts.find((c) => c.id === id)!;
  const readout = (id: string, x: number, text: string) => (chart(id).readouts.find((r) => r.x === x)!.text = text);
  chart('cache').legend.push({ role: 'warn', text: 'thinking dropped' });
  readout('cache', 4, 'Turn 4: the cache was reused. Thinking dropped: 3 blocks.');
  chart('cost_per_turn').legend.push({ role: 'warn', text: 'past 200k' });
  readout('cost_per_turn', 4, 'Turn 4 · $1.20. 2 retries, +3.0 s. 220k of context, past 200k.');
  chart('tool_calls').legend.push({ role: 's1', text: 'skill shell commands' });
  readout('tool_calls', 4, 'Turn 4: 3 calls, 2 skill shell.');
  const o = overviewOf(raw)!;
  const { tree, lines } = await draw(o, 105);
  const reveal = (id: string): string => textOf(all(tree, 'Box').find((b) => (b.props?.hover as { scope?: string })?.scope === turnScope(id, 4) && b.props?.display === 'none')?.children).replace(/\s+/g, ' ');
  for (const l of ['■ thinking dropped', '■ past 200k', '■ skill shell commands']) assert.ok(lines.some((x) => x.includes(l)), `${l}\n${JSON.stringify(lines)}`);
  assert.ok(reveal('cache').includes('Thinking dropped: 3 blocks.'), reveal('cache'));
  assert.ok(reveal('cost_per_turn').includes('2 retries, +3.0 s.') && reveal('cost_per_turn').includes('past 200k'));
  assert.ok(reveal('tool_calls').includes('2 skill shell'));
  const plain = await draw(B(), 105);
  for (const l of ['thinking dropped', 'past 200k', 'skill shell']) assert.ok(!plain.lines.some((x) => x.includes(l)), l);
  const ptree = plain.tree;
  const preveal = all(ptree, 'Box').filter((b) => b.props?.display === 'none').map((b) => textOf(b.children)).join('\n');
  for (const t of ['Thinking dropped', 'retries', 'past 200k', 'skill shell']) assert.ok(!preveal.includes(t), t);
});

test('every keyed text row of the overview is a metric id from docs/metrics.md', async () => {
  const doc = readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8');
  const ids = new Set([...doc.matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const { tree } = await draw(B(), 122);
  const rows = all(tree, 'Box').filter((b) => typeof b.props?.key === 'string' && (b.children ?? []).some((c) => typeof c === 'object' && c.type === 'Text'));
  const keys = rows.map((b) => String(b.props?.key)).filter((k) => !/^(hover|readout|plot|axis|after)-/.test(k));
  assert.deepEqual(keys.sort(), ['verdict_cache', 'verdict_context', 'verdict_cost_per_turn', 'verdict_spend', 'verdict_tool_calls']);
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane end to end: pictures rendered off the render hook ----------

const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const HELP = `Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const OVERVIEW_ARGV = (columns: number) => `cctop query overview --session ${SESSION} --surface pane --max-turns ${maxTurnsFor(columns)}`;

type RawOverview = { charts: { id: string; spec: { x: { from: number; to: number }; series: { points: { y: number }[] }[] } }[] };
/** A body where fixture B with as many turns as it keeps has more charts than the budget holds: cost per turn is cells. */
const CROWDED = 204;
const crowded = (): RawOverview => {
  const raw = JSON.parse(JSON.stringify(older('overview-b'))) as RawOverview;
  for (const c of raw.charts) if (['cost_per_turn', 'cache', 'tool_calls'].includes(c.id)) c.spec.x.to = c.spec.x.from + maxTurnsFor(CROWDED) - 1;
  return raw;
};

async function bootPane(env: Record<string, string>, columns = 122, view = 'overview', overview: unknown = older('overview-b'), help = HELP) {
  const script: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query config': ok(JSON.stringify({ schema: 1, pane: { charts: 'auto' } })),
    'cctop query --help': ok(help),
    [OVERVIEW_ARGV(columns)]: ok(JSON.stringify(overview)),
    // Before the first render the pane does not know its width, so it asks for every turn.
    [`cctop query overview --session ${SESSION} --surface pane`]: ok(JSON.stringify(overview)),
  };
  for (const verb of VERBS) {
    if (verb === 'overview') continue;
    const name = verb === 'dashboard' ? 'dashboard-b' : verb;
    script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(name)));
  }
  const $ = fakeEngine({ env: { HOME: '/home/user', ...env }, process: script });
  const surface = { columns: 200, bodyColumns: columns };
  const { on, dispatch } = fakeOn($, { surface });
  register(on, {});
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  for (let i = 0; i < 4; i++) await settle();
  await dispatch<CommandRunResult>('command.run', { command: 'cctop-pane', args: view, origin: { kind: 'composer' } });
  for (let i = 0; i < 4; i++) await settle();
  // Runs the timers due in `ms` and lets what they start settle.
  const advance = async (ms: number) => {
    $.clock.tick(ms);
    for (let i = 0; i < 6; i++) await settle();
  };
  const render = async () => dispatch<RenderElement>('ui.render', paneRender('cctop', surface.columns, { bodyColumns: surface.bodyColumns }));
  return { $, surface, dispatch, advance, render };
}

const overviewQueries = ($: FakeEngine) => $.process.calls.filter((argv) => argv[2] === 'overview');

test('the pane draws only the charts whose spec changed, off the render hook, in one render of words and charts', async () => {
  const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' }, 122, 'tools');
  await advance(1);
  assert.equal(overviewQueries($).length, 0, 'the overview is not read while its charts are not shown');
  const wasm = chartsRenderer();
  assert.ok(wasm !== null);
  assert.equal(wasm.renders, 0);
  // The Overview opens on its charts: the verb is read at once, at the turns that fit 122 columns.
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), OVERVIEW_ARGV(122).split(' '));
  const jobs = pictureJobs(B(), 122);
  assert.equal(wasm.renders, jobs.length, 'one wasm call per picture');
  assert.equal($.ui.blits.length, 0, 'a redraw, not a blit');
  const tree = await render();
  for (const j of jobs) assert.equal(pictureOf(tree, j.key)?.type, 'Raster', j.key);
  await render();
  assert.equal(wasm.renders, jobs.length, 'a render draws what was rendered; it calls no wasm');
  // The next tick answers the same object: nothing is drawn again.
  const queried = overviewQueries($).length;
  await advance(10_000);
  await advance(1);
  assert.ok(overviewQueries($).length > queried, 'the idle tick read the overview again');
  assert.equal(wasm.renders, jobs.length);
  assert.equal($.ui.blits.length, 0);
  // One spec moves: one wasm call, and one render that carries that Raster anew.
  const moved = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: { id: string; spec: { series: { points: { y: number }[] }[] } }[] };
  moved.charts.find((c) => c.id === 'cost_per_turn')!.spec.series[0]!.points[5]!.y = 3.5;
  $.process.script[OVERVIEW_ARGV(122)] = ok(JSON.stringify(moved));
  const asked = $.ui.invalidates['ui.render'] ?? 0;
  await advance(10_000);
  await advance(1);
  assert.equal(wasm.renders, jobs.length + 1);
  assert.equal(($.ui.invalidates['ui.render'] ?? 0) - asked, 1);
  assert.equal($.ui.blits.length, 0);
  const after = await render();
  for (const j of jobs) {
    const [was, now] = [pictureOf(tree, j.key)?.props?.cells, pictureOf(after, j.key)?.props?.cells];
    assert.equal(now !== was, j.key === chartKey('cost_per_turn'), j.key);
  }
  assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
});

test('Ghostty: every chart mounted as an Image once, and no probe blit', async () => {
  const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' });
  await advance(1);
  await advance(1);
  const tree = await render();
  assert.equal(all(tree, 'Image').length, pictureJobs(B(), 122).length);
  assert.ok(!all(tree, 'Image').some((n) => n.props?.key === PROBE_KEY), 'no probe picture');
  await advance(1000);
  await render();
  await advance(1000);
  assert.equal($.ui.blits.length, 0, 'a known terminal is not asked: nothing is sent twice');
});

const KITTY_TMUX = { KITTY_WINDOW_ID: '1', TERM_PROGRAM: 'tmux', TMUX: '/tmp/tmux-1/default,1,0' };

test('kitty in tmux: the probe is a 1-cell picture, never a chart', async () => {
  const { $, advance, render } = await bootPane(KITTY_TMUX);
  await advance(1);
  await advance(1);
  const tree = await render();
  const probe = all(tree, 'Image').filter((n) => n.props?.key === PROBE_KEY);
  assert.equal(probe.length, 1, 'one probe picture');
  assert.deepEqual([probe[0]!.props?.columns, probe[0]!.props?.rows], [1, 1]);
  assert.equal((probe[0]!.props?.source as { png: string }).png, PROBE_PNG);
  assert.ok(PROBE_PNG.length < 120, String(PROBE_PNG.length));
  assert.equal(all(tree, 'Image').length, pictureJobs(B(), 122).length + 1, 'the charts are pictures too');
  assert.equal($.ui.blits.length, 0, 'the probe waits for its Image to mount');
  await advance(200);
  assert.deepEqual($.ui.blits, [{ requestId: 'cctop', key: PROBE_KEY, source: { png: PROBE_PNG } }]);
  const after = await render();
  assert.ok(!all(after, 'Image').some((n) => n.props?.key === PROBE_KEY), 'answered: the probe row is gone');
  await advance(2000);
  await render();
  await advance(2000);
  assert.equal($.ui.blits.length, 1, 'probed once');
});

test('PROBE_PNG is a valid 1×1 PNG', () => {
  const bytes = fromBase64(PROBE_PNG);
  assert.ok(bytes !== null);
  assert.deepEqual([...bytes.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const view = new DataView(bytes.buffer, bytes.byteOffset);
  assert.equal(String.fromCharCode(...bytes.subarray(12, 16)), 'IHDR');
  assert.deepEqual([view.getUint32(16), view.getUint32(20)], [1, 1]);
});

test('a denied probe turns the session to cells: every picture drawn again as a Raster', async () => {
  const { $, advance, render } = await bootPane(KITTY_TMUX);
  await advance(1);
  await advance(1);
  await render();
  Object.assign($.ui.blitAnswer, { deny: 'the Image draws its alt', fix: 'tmux-passthrough' });
  await advance(200);
  await advance(1);
  const tree = await render();
  assert.equal(all(tree, 'Image').length, 0);
  assert.equal(all(whole(tree), 'Raster').length, pictureJobs(B(), 122).length);
});

test('a large session in a wide picture terminal: the pane is drawn, under the limit, and nothing is logged', async () => {
  for (const columns of [62, 80, 107, 152, CROWDED, 256, 300]) {
    const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' }, columns, 'overview', columns === CROWDED ? crowded() : undefined);
    await advance(1);
    await advance(1);
    const before = $.ui.logs.length; // the load line
    const tree = await render();
    assert.ok(tree !== undefined, `${columns}: refused, ${JSON.stringify($.ui.logs)}`);
    assert.ok(renderToText(tree, columns).some((l) => l.includes('142k of 1M')), `${columns}: blank`);
    assert.ok(imageBytes(tree) > 0 && imageBytes(tree) <= 2097152, `${columns}: ${imageBytes(tree)}`);
    assert.equal(all(tree, 'Image').length + all(whole(tree), 'Raster').length, pictureJobs(B(), columns).length, `${columns}: every chart is drawn`);
    assert.equal($.ui.logs.length, before, JSON.stringify($.ui.logs));
    assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
  }
});

test('a session that grows while the pane is open keeps updating, under the limit', async () => {
  const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' }, 80, 'overview', fixture('overview'));
  await advance(1);
  await advance(1);
  const small = await render();
  assert.ok(!renderToText(small, 80).some((l) => l.includes('142k of 1M')));
  $.process.script[OVERVIEW_ARGV(80)] = ok(JSON.stringify(older('overview-b')));
  await advance(10_000);
  await advance(1);
  const tree = await render();
  assert.ok(tree !== undefined, `refused, ${JSON.stringify($.ui.logs)}`);
  assert.ok(renderToText(tree, 80).some((l) => l.includes('142k of 1M')), 'the new numbers are drawn');
  assert.ok(imageBytes(tree) <= 2097152, String(imageBytes(tree)));
  assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
});

test('an update with the same boxes keeps every chart what it was, and draws the changed ones anew', async () => {
  const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'ghostty' }, CROWDED, 'overview', crowded());
  await advance(1);
  await advance(1);
  const kinds = (tree: RenderElement): [string, string][] =>
    [...all(tree, 'Image'), ...all(whole(tree), 'Raster')].map((n): [string, string] => [String(n.props?.key), n.type]).sort();
  const sources = (tree: RenderElement): Map<string, string> =>
    new Map([...all(tree, 'Image'), ...all(whole(tree), 'Raster')].map((n) => [String(n.props?.key), JSON.stringify(n.props?.source ?? n.props?.cells)]));
  let shown = await render();
  const first = kinds(shown);
  assert.deepEqual(new Set(first.map(([, kind]) => kind)), new Set(['Image', 'Raster']), 'some of each');
  await advance(200); // the probe
  for (let i = 1; i <= 5; i++) {
    const moved = crowded();
    // A move the charts show: a picture drawn the same as the shown one is not sent (#74).
    for (const id of ['cost_per_turn', 'spend']) moved.charts.find((c) => c.id === id)!.spec.series[0]!.points.at(-1)!.y *= i % 2 === 1 ? 3 : 0.3;
    $.process.script[OVERVIEW_ARGV(CROWDED)] = ok(JSON.stringify(moved));
    await advance(10_000);
    await advance(1);
    const next = await render();
    const [was, now] = [sources(shown), sources(next)];
    assert.deepEqual([...now.keys()].filter((k) => now.get(k) !== was.get(k)).sort(), [chartKey('cost_per_turn'), chartKey('spend')], `update ${i}: both charts anew, no other`);
    assert.deepEqual(kinds(next), first, `update ${i}`);
    shown = next;
  }
});

test('a denied probe at a wide pane: all cells, and the charts that were cells are not drawn again', async () => {
  const { $, advance, render } = await bootPane(KITTY_TMUX, CROWDED, 'overview', crowded());
  await advance(1);
  await advance(1);
  const images = all(await render(), 'Image').filter((n) => n.props?.key !== PROBE_KEY).length;
  const renders = chartsRenderer()!.renders;
  assert.ok(images > 0 && images < pictureJobs(overviewOf(crowded())!, CROWDED).length, String(images));
  Object.assign($.ui.blitAnswer, { deny: 'the Image draws its alt', fix: 'tmux-passthrough' });
  await advance(200);
  await advance(1);
  assert.equal(all(await render(), 'Image').length, 0);
  assert.equal(chartsRenderer()!.renders, renders + images, 'only what was a picture is drawn again');
});

test('a new width redraws the overview at the TUI\'s sizes for it and reads the turns that fit', async () => {
  const { $, surface, advance, render } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' });
  await advance(1);
  await advance(1);
  await render();
  $.process.script[OVERVIEW_ARGV(99)] = ok(JSON.stringify(older('overview-b')));
  surface.bodyColumns = 99;
  await render();
  await advance(RESIZE_SETTLE_MS);
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), OVERVIEW_ARGV(99).split(' '));
  const tree = await render();
  const l = layout(99);
  for (const c of B().charts) {
    const want = dims(c, sectionWidth(l, c.id));
    assert.deepEqual([pictureOf(tree, chartKey(c.id))?.props?.columns, pictureOf(tree, chartKey(c.id))?.props?.rows], [want.cols, want.rows], c.id);
  }
});

test('a turn number pressed in the pane shows that turn\'s readout', async () => {
  const { $, advance, render } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' });
  await advance(1);
  await advance(1);
  await render();
  $.ui.press('turn-cost_per_turn-2');
  const lines = renderToText(await render(), 122);
  assert.ok(lines.some((l) => l.includes('Turn 2 · $5.95. A costly turn')), JSON.stringify(lines));
});

test('a probe denied for a reason that is not the alt keeps pictures and tries again on a later render', async () => {
  const { $, advance, render } = await bootPane(KITTY_TMUX);
  await advance(1);
  await advance(1);
  await render();
  Object.assign($.ui.blitAnswer, { deny: 'nothing of this plugin is mounted there' });
  await advance(200);
  assert.equal($.ui.blits.length, 1);
  assert.equal(($.ui.blits[0] as { key: string }).key, PROBE_KEY);
  let tree = await render();
  assert.ok(all(tree, 'Image').length > 0, 'still pictures');
  assert.ok(all(tree, 'Image').some((n) => n.props?.key === PROBE_KEY), 'still asking');
  delete ($.ui.blitAnswer as { deny?: string }).deny;
  await advance(200);
  assert.equal($.ui.blits.length, 2, 'probed again after the next render');
  assert.equal(($.ui.blits[1] as { key: string }).key, PROBE_KEY);
  tree = await render();
  await advance(400);
  assert.equal($.ui.blits.length, 2, 'the answer is in: no more probes');
  assert.ok(all(tree, 'Image').length > 0);
});

test('a picked readout: a second press on its turn, or a new turn, brings the latest back', () => {
  let m = initialModel();
  m = reduce(m, { type: 'overview.readout', chart: 'cost_per_turn', turn: 2 });
  m = reduce(m, { type: 'overview.readout', chart: 'cache', turn: 4 });
  assert.deepEqual(m.readouts, { cost_per_turn: 2, cache: 4 });
  m = reduce(m, { type: 'overview.readout', chart: 'cost_per_turn', turn: 2 });
  assert.deepEqual(m.readouts, { cache: 4 }, 'the same turn again clears it');
  m = reduce(m, { type: 'overview.readout', chart: 'cache', turn: 5 });
  assert.deepEqual(m.readouts, { cache: 5 });
  m = reduce(m, { type: 'turn.start', at: 1 });
  assert.deepEqual(m.readouts, {}, 'a new turn is the latest again');
});

test('numbers print as Rust prints them: exact ties to even, near-ties by their exact value', () => {
  // Checked against src/ui/fmt.rs with rustc.
  const cases: [number, string][] = [[1050, '1.1k'], [1150, '1.1k'], [1250, '1.2k'], [3250, '3.2k'], [9950, '9.9k'], [1_005_000, '1.00M'], [1_015_000, '1.01M'], [2_125_000, '2.12M']];
  for (const [n, want] of cases) {
    assert.equal(tokens(n), want, `tokens(${n})`);
    assert.equal(formatTokensTui(n), want, `formatTokensTui(${n})`);
  }
  assert.equal(formatUsd(0.125), '$0.12');
  assert.equal(formatUsd(10.25), '$10.2');
  assert.equal(formatUsd(102.5), '$102');
  assert.equal(formatUsd(103.5), '$104');
  assert.equal(axisLabel('USD', 2.125), '$2.12');
});

test('a default threshold is drawn as the estimate cctop query marks it (#95)', async () => {
  // Fixture R at 2.1.353 (scripts/pane-fixtures.sh … r353 2.1.353): a current
  // 1M model on a Claude Code whose default auto-compact window is 400K, so
  // the threshold is ≈367k, not the 967k of the model's window. The same text
  // as the TUI (src/query.rs the_surfaces_show_one_threshold_marked_as_an_estimate).
  const raw = fixture<{ charts: { id: string; spec: { thresholds: { name: string; y: number }[] } }[] }>('overview-r353');
  const t = raw.charts.find((c) => c.id === 'context')!.spec.thresholds[0]!;
  assert.deepEqual([t.name, t.y], ['auto-compact ≈', 367000]);
  const o = overviewOf(raw)!;
  for (const columns of [80, 140]) {
    const { lines } = await draw(o, columns);
    assert.ok(lines.some((l) => l.includes('auto-compact ≈ 367k')), `${columns} columns:\n${lines.join('\n')}`);
    assert.ok(!lines.some((l) => l.includes('967k')), `${columns} columns: no 1M threshold`);
  }
});

// -- #77: the charts drawn by `cctop` at the pane's width ------------------

const HELP_ONLY_COLUMNS = `${HELP}      --columns <COLUMNS>  The asker's width\n`;
const HELP_COLUMNS = `${HELP_ONLY_COLUMNS}      --palette <PALETTE>  The background\n`;
const COLUMNS_ARGV = (columns: number) => `${OVERVIEW_ARGV(columns)} --columns ${columns} --palette dark`;
const COLS105 = () => fixture<{ page: { charts: { id: string; drawn?: { key: string; cells: string } }[] } }>('overview-cols105-b');

async function bootColumns(env: Record<string, string>, columns: number) {
  const boot = await bootPane(env, columns, 'tools', older('overview-b'), HELP_COLUMNS);
  boot.$.process.script[COLUMNS_ARGV(columns)] = ok(JSON.stringify(COLS105()));
  return boot;
}

test('a binary that lists --columns: the overview is asked at the pane width and no chart calls the wasm in cell mode', async () => {
  assert.equal(maxTurnsFor(105), 16, 'the fixture was asked with --max-turns 16');
  const { $, advance, render } = await bootColumns({ TERM_PROGRAM: 'Apple_Terminal' }, 105);
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), COLUMNS_ARGV(105).split(' '));
  const wasm = chartsRenderer();
  assert.ok(wasm !== null);
  assert.equal(wasm.renders, 0, 'no wasm call');
  const tree = await render();
  const drawn = new Map<string, string>();
  for (const c of COLS105().page.charts) if (c.drawn) drawn.set(c.drawn.key, c.drawn.cells);
  const jobs = pageJobs(pageOf(COLS105())!, 105);
  assert.equal(jobs.length, 4);
  for (const j of jobs) {
    const node = pictureOf(tree, j.key);
    assert.equal(node?.type, 'Raster', j.key);
    assert.equal(node?.props?.cells, drawn.get(j.key), `${j.key}: the answer's cells`);
  }
  assert.equal(wasm.renders, 0);
});

test('an older binary: no --columns, and the wasm draws as before', async () => {
  const { $, advance } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' }, 105, 'tools');
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), OVERVIEW_ARGV(105).split(' '));
  assert.equal(chartsRenderer()!.renders, pictureJobs(B(), 105).length);
});

test('a binary with --columns but no --palette is asked for neither, and the wasm draws', async () => {
  const { $, advance } = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' }, 105, 'tools', older('overview-b'), HELP_ONLY_COLUMNS);
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), OVERVIEW_ARGV(105).split(' '));
  assert.equal(chartsRenderer()!.renders, pictureJobs(B(), 105).length);
});

test('with --columns a settled new width asks the overview again at that width', async () => {
  assert.equal(maxTurnsFor(122), maxTurnsFor(123), 'the same turns: only --columns moves');
  const { $, surface, advance, render } = await bootColumns({ TERM_PROGRAM: 'Apple_Terminal' }, 122);
  $.process.script[COLUMNS_ARGV(123)] = ok(JSON.stringify(COLS105()));
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  await render();
  const before = overviewQueries($).length;
  surface.bodyColumns = 123;
  await render();
  await advance(RESIZE_SETTLE_MS);
  await advance(1);
  const after = overviewQueries($).slice(before);
  assert.deepEqual(after.map((a) => a.join(' ')), [COLUMNS_ARGV(123)]);
});

test('a pane that opens on the Overview with a binary that lists --columns: no wasm call, from the first frame', async () => {
  // The harness's case: the first answer comes before the width is known, without drawings.
  const boot = await bootPane({ TERM_PROGRAM: 'Apple_Terminal' }, 105, 'overview', older('overview-b'), HELP_COLUMNS);
  const { $, advance, render } = boot;
  $.process.script[COLUMNS_ARGV(105)] = ok(JSON.stringify(COLS105()));
  for (let i = 0; i < 3; i++) {
    await render();
    await advance(1);
    await advance(400);
  }
  assert.deepEqual(overviewQueries($).at(-1), COLUMNS_ARGV(105).split(' '));
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
  assert.equal(all(whole(await render()), 'Raster').length, 4);
});

test('polling, a light theme reads the overview again in its palette and draws it with no wasm call', async () => {
  const { $, advance, render, dispatch } = await bootColumns({ TERM_PROGRAM: 'Apple_Terminal' }, 105);
  const light = JSON.parse(JSON.stringify(COLS105()).replaceAll('"palette":"dark"', '"palette":"light"'));
  const argv = COLUMNS_ARGV(105).replace('dark', 'light');
  $.process.script[argv] = ok(JSON.stringify(light));
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  await render();
  const before = overviewQueries($).length;
  await dispatch('config.set', { key: 'theme', value: 'light', previous: 'dark' }, () => ({ value: 'light' }));
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).slice(before).map((a) => a.join(' ')), [argv]);
  assert.equal(chartsRenderer()!.renders, 0, 'no wasm call');
  assert.equal(all(whole(await render()), 'Raster').length, 4);
  // The key's swatches and the limit's label follow.
  const colours = new Set(all(await render(), 'Text').map((t) => t.props?.color));
  assert.ok(colours.has('#774400') && !colours.has('#DDAA44'), [...colours].join(' '));
});

test('image mode in poll mode: pictures still come from the wasm, the cells-only boxes from the answer', async () => {
  // 340 columns: the context chart and its bar are wider than an Image takes, so they are cells.
  const columns = 340;
  const raw = JSON.parse(JSON.stringify(older('overview-b'))) as { charts: { id: string; spec: { kind: string }; bar?: { kind: string }; drawn?: unknown; bar_drawn?: unknown }[] };
  const local = await renderer();
  for (const job of pictureJobs(overviewOf(raw)!, columns)) {
    const bar = job.key.endsWith('-bar');
    const c = raw.charts.find((x) => job.key === (bar ? barKey(x.id) : chartKey(x.id)))!;
    const drawn = { key: job.key, cols: job.cols, rows: job.rows, cells: local.cells(job.spec, job.cols, job.rows) };
    if (bar) c.bar_drawn = drawn;
    else c.drawn = drawn;
  }
  const { $, advance } = await bootPane({ TERM_PROGRAM: 'ghostty' }, columns, 'tools', older('overview-b'), HELP_COLUMNS);
  $.process.script[COLUMNS_ARGV(columns)] = ok(JSON.stringify(raw));
  await advance(1);
  $.ui.press('overview');
  await advance(1);
  await advance(1);
  assert.deepEqual(overviewQueries($).at(-1), COLUMNS_ARGV(columns).split(' '));
  const jobs = pictureJobs(overviewOf(raw)!, columns);
  const planned = imagePlan(jobs, 'image');
  assert.ok(planned.size > 0 && planned.size < jobs.length, `${planned.size} of ${jobs.length} planned`);
  assert.equal(chartsRenderer()!.renders, planned.size, 'one wasm call per picture, none for cells');
});
