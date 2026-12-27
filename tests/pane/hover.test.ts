import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements, textOf } from './harness';
import { drawPicture, imagePlan, instantiateCharts, type ChartRenderer, type ChartsMode, type Picture, type PictureJob } from '../../plugin/hooks/charts';
import { DETAILS } from '../../plugin/hooks/model';
import { LIT, PALETTES, overviewOf, pictureJobs, renderOverviewCharts, turnScope, type ChartElements, type Pictures } from '../../plugin/hooks/views/overview-charts';
import { pageJobs, pageLayout, pageOf, renderPage, slotScope, type Page, type PageActions } from '../../plugin/hooks/views/overview-page';
import { renderAgentsPage, agentsPageOf } from '../../plugin/hooks/views/agents-page';
import { renderEventsPage, eventsPageOf } from '../../plugin/hooks/views/events-page';
import { textRow, type Line } from '../../plugin/hooks/views/frame';
import { barMarks, barRows, litRow, noteLines, noteRows, scale, shared, type Mark, type Note, type Part } from '../../plugin/hooks/views/timeline';
import { renderToolsPage, toolsPageOf } from '../../plugin/hooks/views/tools-page';
import { renderToText } from './render';
import { fixture } from './fixture';
import { joined, whole, type Node } from './slices';

// What the pointer lights (#80). Claude Code does it from the props, no code
// of the plugin runs: every element of a turn shares the turn's scope. Before
// the pointer moves, a page is what it was without any of it.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses) as unknown as ChartElements;
const WIDTHS = [50, 62, 80, 105, 122, 190];
const BODIES = ['cost', 'cache', 'tools'] as const;
const TRACK = LIT.dark;

let rendererP: Promise<ChartRenderer> | null = null;
function renderer(): Promise<ChartRenderer> {
  rendererP ??= (async () => {
    const bytes = readFileSync(join(repo, 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return rendererP;
}

type Drawing = { tree: RenderElement; lines: string[]; pictures: Map<string, Picture>; jobs: PictureJob[] };
async function drawing(jobs: PictureJob[], columns: number, mode: ChartsMode, render: (p: Pictures) => RenderElement): Promise<Drawing> {
  const wasm = await renderer();
  const plan = imagePlan(jobs, mode);
  const pictures = new Map<string, Picture>();
  for (const job of jobs) {
    const p = drawPicture(wasm, job, plan.has(job.key) ? 'image' : 'cells');
    if (p !== null) pictures.set(job.key, p);
  }
  presses.clear();
  const tree = render(pictures);
  return { tree, lines: renderToText(tree, columns), pictures, jobs };
}

type Opts = { picked?: number; mode?: ChartsMode; did?: string[] };
function page(p: Page, columns: number, opts: Opts = {}): Promise<Drawing> {
  const none = () => undefined;
  const actions: PageActions = { open: none, readout: (t) => opts.did?.push(`page ${t}`), press: none, snooze: none, why: none };
  return drawing(pageJobs(p, columns), columns, opts.mode ?? 'cells', (pictures) =>
    renderPage(p, columns, { el, pictures, band: null, strip: null, actions, ...(opts.picked === undefined ? {} : { picked: opts.picked }) }),
  );
}
function body(query: unknown, id: (typeof BODIES)[number], columns: number, opts: Opts = {}): Promise<Drawing> {
  const o = overviewOf(query)!;
  const only = DETAILS[id];
  const readouts = opts.picked === undefined ? {} : Object.fromEntries(only.map((c) => [c, opts.picked!]));
  return drawing(pictureJobs(o, columns, undefined, only), columns, opts.mode ?? 'cells', (pictures) =>
    renderOverviewCharts(o, columns, { el, pictures, readouts, only, actions: { readout: (c, t) => opts.did?.push(`${c} ${t}`) } }),
  );
}

function all(tree: RenderElement, type?: string): Node[] {
  const out: Node[] = [];
  const walk = (n: RenderNode | undefined): void => {
    if (n === undefined || n === null || typeof n === 'string' || n.type === 'engine') return;
    const node = n as Node;
    if (type === undefined || node.type === type) out.push(node);
    for (const c of node.children ?? []) walk(c);
  };
  walk(tree);
  return out;
}
type Hover = { scope?: string; backgroundColor?: string; display?: string };
const hoverOf = (n: Node): Hover | undefined => n.props?.hover as Hover | undefined;
const members = (tree: RenderElement, scope: string): Node[] => all(tree).filter((n) => hoverOf(n)?.scope === scope);
const isSlice = (n: Node): boolean => /:\d+$/.test(String(n.props?.key));

const overviews = (): string[] => readdirSync(join(repo, 'tests', 'pane', 'fixtures')).filter((f) => /^overview.*\.json$/.test(f) && !f.includes('cells')).map((f) => f.replace('.json', ''));
/** Every page and every body of turns of the fixtures, at every width. */
async function each(f: (d: Drawing, name: string, columns: number) => void): Promise<void> {
  for (const name of overviews()) {
    const query = fixture(name);
    const p = pageOf(query);
    for (const columns of WIDTHS) {
      if (p !== null) f(await page(p, columns), `${name} at ${columns}`, columns);
      for (const id of BODIES) f(await body(query, id, columns), `${name} ${id} at ${columns}`, columns);
    }
  }
}
/** 300 turns, as the page of this width asks for them. */
function long(columns: number): Page {
  const boxes = fixture<{ entries: { fixture: string; columns: number; body: string | null; overview: number }[]; overviews: unknown[] }>('pane-boxes');
  const e = boxes.entries.find((x) => x.fixture === 'long' && x.columns === columns && x.body === null)!;
  return pageOf(boxes.overviews[e.overview])!;
}

test('the slices of a chart are its cells', async () => {
  let cut = 0;
  await each(({ tree, pictures, jobs }, name) => {
    const charts = joined(tree);
    assert.deepEqual([...charts.keys()].sort(), jobs.map((j) => j.key).filter((k) => pictures.has(k)).sort(), name);
    for (const [key, { cells, columns, rows }] of charts) {
      const p = pictures.get(key)!;
      assert.deepEqual([columns, rows], [p.cols, p.rows], `${name} ${key}`);
      assert.ok(p.kind === 'raster' && p.cells === cells, `${name} ${key}: other cells`);
    }
    // Every chart over turns is cut at its turns, and no other.
    for (const j of jobs) {
      const n = all(tree, 'Raster').filter((r) => String(r.props?.key).startsWith(`${j.key}:`)).length;
      assert.equal(n, j.spans?.length ?? 0, `${name} ${j.key}`);
      cut += n;
    }
  });
  assert.ok(cut > 1000, `${cut} slices`);
});

test('a page with hover is today\'s page, row for row', async () => {
  await each(({ tree, lines }, name, columns) => assert.deepEqual(lines, renderToText(whole(tree), columns), name));
});

test('the pointer over a turn lights its column, its number and its readout', async () => {
  for (const name of overviews()) {
    const p = pageOf(fixture(name));
    if (p === null) continue;
    for (const columns of WIDTHS) {
      const { tree } = await page(p, columns);
      const slots = p.slots.slice(-pageLayout(columns).slots);
      assert.equal(new Set(slots.map((s) => slotScope(s.x))).size, slots.length, 'one scope a turn');
      for (const s of slots) {
        const lit = members(tree, slotScope(s.x));
        const slices = lit.filter(isSlice);
        const rest = lit.filter((n) => !isSlice(n));
        const at = `${name} turn ${s.label} at ${columns}`;
        assert.deepEqual(slices.map((n) => n.props?.key).sort(), ['cache', 'context', 'cost', 'tools'].map((c) => `page-${c}:${s.x}`), at);
        assert.deepEqual(rest.map((n) => n.props?.key), [`page-hover-${s.x}`, `page-readout-${s.x}`], at);
        for (const n of [...slices, rest[0]!]) assert.equal(hoverOf(n)?.backgroundColor, TRACK, at);
        assert.deepEqual([rest[1]?.props?.display, hoverOf(rest[1]!)?.display], ['none', 'flex'], at);
      }
    }
  }
  // Behind the page: the turn's column and its number under each chart.
  for (const id of BODIES) {
    const { tree, jobs } = await body(fixture('overview-b'), id, 105);
    for (const j of jobs) {
      for (const s of j.spans ?? []) {
        const chart = j.key.replace('chart-', '');
        const lit = members(tree, turnScope(chart, s.x)).filter((n) => hoverOf(n)?.backgroundColor === TRACK);
        assert.deepEqual(lit.map((n) => n.props?.key), [`${j.key}:${s.x}`, `hover-${chart}-${s.x}`], `${id} ${j.key} ${s.x}`);
      }
    }
  }
});

test('hover shows nothing a press does not', async () => {
  const words = (s: string): string => s.replace(/\s+/g, ' ').trim();
  const query = fixture('overview-b');
  const p = pageOf(query)!;
  const views: [string, (o: Opts) => Promise<Drawing>][] = [['page', (o) => page(p, 105, o)], ...BODIES.map((id): [string, (o: Opts) => Promise<Drawing>] => [id, (o) => body(query, id, 105, o)])];
  for (const [name, view] of views) {
    const { tree } = await view({});
    const hidden = all(tree, 'Box').filter((b) => b.props?.display === 'none');
    assert.ok(hidden.length > 0, name);
    for (const b of hidden) {
      // The Button that stands in the same scope pins it.
      const number = members(tree, hoverOf(b)!.scope!).find((n) => (n.children ?? []).some((c) => typeof c === 'object' && c.type === 'Button'));
      const button = (number?.children ?? []).find((c) => typeof c === 'object' && c.type === 'Button') as Node | undefined;
      const did: string[] = [];
      await view({ did });
      presses.get(String(button?.props?.key))!();
      const pressed = await view({ picked: Number(did[0]!.split(' ')[1]) });
      const shown = words(pressed.lines.join(' '));
      assert.ok(shown.includes(words(textOf(b.children))), `${name} ${String(b.props?.key)}: ${words(textOf(b.children))}`);
    }
  }
});

test('a pressed turn stays lit, and only that one', async () => {
  const still = (tree: RenderElement): unknown[] => all(tree, 'Box').filter((b) => b.props?.backgroundColor === TRACK).map((b) => b.props?.key);
  const p = pageOf(fixture('overview-b'))!;
  for (const columns of WIDTHS) {
    assert.deepEqual(still((await page(p, columns)).tree), []);
    assert.deepEqual(still((await page(p, columns, { picked: 3 })).tree).sort(), ['page-cache:3', 'page-context:3', 'page-cost:3', 'page-hover-3', 'page-tools:3'], `at ${columns}`);
  }
  for (const id of BODIES) {
    assert.deepEqual(still((await body(fixture('overview-b'), id, 105)).tree), []);
    const { tree, jobs } = await body(fixture('overview-b'), id, 105, { picked: 3 });
    const want = jobs.filter((j) => j.spans !== undefined).flatMap((j) => [`${j.key}:3`, `hover-${j.key.replace('chart-', '')}-3`]);
    assert.deepEqual(still(tree).sort(), want.sort(), id);
  }
});

test('pictures are not cut', async () => {
  const p = pageOf(fixture('overview-b'))!;
  const { tree } = await page(p, 105, { mode: 'image', picked: 3 });
  assert.equal(all(tree, 'Image').length, 4);
  assert.equal(all(tree).filter(isSlice).length, 0);
  for (const s of p.slots) assert.deepEqual(members(tree, slotScope(s.x)).map((n) => n.props?.key), [`page-hover-${s.x}`, `page-readout-${s.x}`]);
});

test('keys are unique and the tree is small', async () => {
  const check = (tree: RenderElement, name: string): void => {
    for (const n of all(tree)) {
      const keys = (n.children ?? []).flatMap((c) => (typeof c === 'object' && typeof (c as Node).props?.key === 'string' ? [(c as Node).props!.key] : []));
      assert.equal(new Set(keys).size, keys.length, `${name}: ${keys.join(' ')}`);
    }
    const rasters = all(tree, 'Raster').map((r) => r.props?.key);
    assert.equal(new Set(rasters).size, rasters.length, name);
    const deep = (n: RenderNode): number => (typeof n === 'string' ? 1 : 1 + Math.max(0, ...((n as Node).children ?? []).map(deep)));
    assert.ok(deep(tree) <= 32, `${name}: ${deep(tree)} deep`);
    assert.ok(all(tree).length < 2000, `${name}: ${all(tree).length} nodes`);
  };
  await each(({ tree }, name) => check(tree, name));
  for (const columns of [105, 190]) check((await page(long(columns), columns)).tree, `long at ${columns}`);
});

test('a lit bar can still be read', () => {
  const light = (hex: string): number => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  for (const [name, palette] of Object.entries(PALETTES)) {
    for (const [role, colour] of Object.entries(palette)) {
      if (role === 'track') continue;
      const [a, b] = [light(colour), light(LIT[name as keyof typeof LIT])].sort((x, y) => y - x);
      const contrast = (a! + 0.05) / (b! + 0.05);
      // The sand of the bars is what most of them are made of.
      assert.ok(contrast >= (role === 'sand' ? 2.9 : 2.2), `${name} ${role}: ${contrast.toFixed(2)}`);
    }
  }
});

// -- the pages with bars over turns and lines down to what happened in them ---

/** Every cell a tree of Texts draws, with its style. */
function painted(tree: RenderElement): string[] {
  const out: string[] = [];
  const walk = (n: RenderNode, style: Record<string, unknown>): void => {
    if (typeof n === 'string') out.push(...[...n].map((ch) => JSON.stringify([ch, style.color ?? null, style.dimColor ?? null, style.bold ?? null, style.backgroundColor ?? null])));
    else if (n.type !== 'engine') for (const c of (n as Node).children ?? []) walk(c, (n as Node).type === 'Text' ? { ...style, ...(n as Node).props } : {});
  };
  walk(tree, {});
  const blank = JSON.stringify([' ', null, null, null, null]);
  while (out.at(-1) === blank) out.pop();
  return out;
}

type Paged = { name: string; scope: string; answers: Record<string, unknown>; render: (query: unknown, columns: number, isMono: boolean) => RenderElement };
const input = (isMono: boolean) => ({ el, palette: 'dark' as const, isMono });
const PAGED: Paged[] = [
  { name: 'tools', scope: 'tools', answers: fixture('tools-rows'), render: (q, c, m) => renderToolsPage(toolsPageOf(q)!, c, input(m)) },
  { name: 'agents', scope: 'agents', answers: fixture('agents-rows'), render: (q, c, m) => renderAgentsPage(agentsPageOf(q)!, c, input(m)) },
  { name: 'events', scope: 'events', answers: fixture('events-rows'), render: (q, c, m) => renderEventsPage(eventsPageOf(q)!, c, input(m)) },
];

test('a lit row has the same characters', () => {
  const look = { palette: 'dark' as const, isMono: false };
  const note = (turn: number, name: string, said: string): Note => ({ turn, names: [name], said: [said], mark: { glyph: '✗', style: { color: '#EE4444', bold: true } }, ...(turn % 2 === 0 ? { line: '#EE4444' } : {}) });
  const turns = (n: number): Part[][] => Array.from({ length: n }, (_, i): Part[] => [{ value: 1 + ((i * 7) % 11), paint: 'rest' }, { value: i % 3, paint: 'strong' }]);
  const same = (line: Line, marks: readonly Mark[], w: number, what: string): void => {
    const lit = litRow(line, marks, 'tools', 'dark', el);
    assert.deepEqual(painted(lit), painted(textRow(line, el)), what);
    assert.deepEqual(renderToText(lit, w), renderToText(textRow(line, el), w), what);
  };
  for (const w of [30, 48, 60, 130]) {
    for (const n of [1, 5, 14, 120]) {
      for (const s of [scale(n, w), shared(n, w)]) {
        const marks = barMarks(s, w);
        assert.equal(marks.length, s.slots);
        for (const line of barRows(turns(n), [n], w, 6, look, s)) same(line, marks, w, `bars, ${n} in ${w}`);
        const notes = [note(1, 'one.rs', '≈22k in one read'), note(Math.ceil(n / 2), 'src/two.rs', 'said'), note(n, 'three.rs', 'said')];
        const lines = noteLines(notes, s, w);
        assert.deepEqual(lines.map((x) => x.line), noteRows(notes, s, w));
        for (const x of lines) same(x.line, x.marks, w, `notes, ${n} in ${w}`);
      }
    }
  }
});

test('a turn\'s bar, its number and its note light together', () => {
  const drawn = PAGED[0]!.render(PAGED[0]!.answers.drawing, 105, false);
  const large = toolsPageOf(PAGED[0]!.answers.drawing)!.large;
  assert.ok(large.length > 0);
  const noted = new Set(large.map((x) => x.turn - 1));
  const turns = toolsPageOf(PAGED[0]!.answers.drawing)!.turns.length;
  for (let slot = 0; slot < turns; slot++) {
    const lit = members(drawn, turnScope('tools', slot));
    const mine = large.filter((x) => x.turn - 1 === slot);
    // Six rows of the bar, its number, and two rows for each note of the turn.
    assert.equal(lit.length, 7 + 2 * mine.length, `turn ${slot + 1}`);
    for (const n of lit) assert.equal(hoverOf(n)?.backgroundColor, TRACK);
    const words = lit.map((n) => textOf(n.children)).join('|');
    for (const x of mine) assert.ok(x.names.some((name) => words.includes(name.split('/').at(-1)!)), `${words}: ${x.names[0]}`);
  }
  assert.ok(noted.size > 0 && noted.size < turns);
  for (const { name, scope, answers, render } of PAGED.slice(1)) {
    const tree = render(answers.drawing, 105, false);
    const lit = members(tree, turnScope(scope, 0));
    assert.ok(lit.length >= 7, `${name}: ${lit.length}`);
    assert.ok(all(tree, 'Box').every((b) => b.props?.display !== 'none'), `${name}: a hover here reveals nothing`);
  }
});

test('without colours nothing lights', () => {
  for (const { name, answers, render } of PAGED) {
    for (const [key, query] of Object.entries(answers)) {
      for (const columns of WIDTHS) assert.ok(all(render(query, columns, true)).every((n) => n.props?.hover === undefined), `${name} ${key} at ${columns}`);
    }
  }
});

test('the pages with bars stay small', () => {
  for (const { name, answers, render } of PAGED) {
    for (const [key, query] of Object.entries(answers)) {
      for (const columns of WIDTHS) {
        const n = all(render(query, columns, false)).length;
        assert.ok(n < 2000, `${name} ${key} at ${columns}: ${n} nodes`);
      }
    }
  }
});
