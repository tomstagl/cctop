// The overview in the pane (mod-pane US-007): the Overview view drawn from
// `cctop query overview` row for row as the approved Ghostty board lays it
// out (POC 7) and as the TUI draws it (src/ui/overview_view.rs): context
// across the width, then spend beside cost per turn, then the cache beside
// the tool calls — one `│` between, the heads of a pair padded so both
// charts start on one row — stacked below PAIRS columns, the footer last.
// The sizes are the TUI's for the same width — `layout`, `dims`,
// `chartSize` and `maxTurnsFor` mirror its functions — so a chart the person
// sees in the pane is the chart the TUI draws, cell for cell (row identity).
//
// Every chart is a picture placed on whole cells: an `Image` (a PNG from
// charts.wasm) or a `Raster` (cells), as the session's picture-or-cells
// decision says; on a picture terminal a chart that does not fit Claude
// Code's budget for pictures (`imagePlan`) is cells too. The view draws no
// picture itself: pane.tsx renders them off the render hook, keyed as
// `pictureJobs` names them, and hands them in (`Pictures`); one not drawn yet
// is a blank box of its size. Labels, axis values and verdicts are text beside
// the pictures, never inside them.
//
// Below SPARKLINE columns every chart is a Raster one row high. Under each
// per-turn chart the turn-numbers row is one keyed Box per turn column, in
// the flow: the pointer over it reveals that turn's readout (no code runs on
// hover), and the Button inside pins it for a terminal that reports no
// pointer.
import { padCells, splitCells } from '../cells';
import type { ElementTable, RenderElement } from 'claude-code';
import { canSlice, sliceCells, sliceKey, type CellPx, type Drawn, type Palette, type Picture, type PictureJob, type RasterCells, type Span, type SvgPicture } from '../charts';
import { at, formatTokensTui, rustFixed, stringAt } from './format';
import { ACCENT, THEME, dim, seg, textRow, width, type Line, type Seg } from './frame';

/** Two columns from this many body columns; the pairs stack below (the TUI's `PAIRS`). */
export const PAIRS = 100;
/** Below this many body columns every chart is one row of cells (spec §5.2). */
export const SPARKLINE = 60;
/** The y-axis labels' least column beside a chart. */
const GUTTER = 5;
/** The heat map's per-tool totals beside it: two cells of gap, four digits (the TUI's `TOTALS`). */
export const TOTALS = 6;
/** Where a rebuild's cause and habit start, after `turn 11 ` (the TUI's `PREVENT_INDENT`). */
const PREVENT_INDENT = 8;
/** Cells a turn takes in a per-turn chart when the turns are few: two for the mark, one of gap. */
const TURN_CELLS = 3;
/** The cache countdown bar's widest. */
const COUNTDOWN = 30;
/** The widest tool name the heat map's labels keep. */
const NAME_MAX = 12;
/** The widest a Raster may be. */
const MAX_COLS = 512;

// ------------------------------------------------------------------ the object

export type Axis = { from: number; to: number; unit: string };
export type ChartSpec = { kind: string; x: Axis; y: Axis; series: { name: string }[] };
export type Readout = { x: number; text: string };
/** `glyph` is the shape its mark has in the chart, `■` from a binary that names none. */
export type Legend = { role: string; text: string; glyph: string };
export type AxisMark = { x: number; text: string; role: string };
export type Marker = { kind: string; x: number; role: string };
export type Threshold = { name: string; y: number };
export type Prevent = { turn: number; cause: string; tokens: number; habit: string };
export type Level = 'good' | 'watch' | 'act';
export type Chart = {
  id: string;
  title: string;
  figure: string;
  /** `metric_id` names the verdict in docs/metrics.md (`verdict_context`): the title row's key. */
  verdict: { level: Level; text: string; todo: string | null; metricId: string | null };
  note: string | null;
  label: string | null;
  spec: ChartSpec;
  bar: ChartSpec | null;
  readouts: Readout[];
  legend: Legend[];
  barLegend: Legend[];
  /** The x axis' labels after its first value (`6 · now · 142k`), each at its `x`. */
  axis: AxisMark[];
  /** The spec's markers and thresholds as the view reads them (the jumps' key, the threshold's name). */
  markers: Marker[];
  thresholds: Threshold[];
  prevent: Prevent[];
  fallback: RasterCells | undefined;
  barFallback: RasterCells | undefined;
  /** The chart drawn by `cctop` at the pane's box (`query --columns`, #77). */
  drawn: Drawn | undefined;
  barDrawn: Drawn | undefined;
};
export type Overview = { charts: Chart[]; footer: string };

const num = (v: unknown, fallback = 0): number => (typeof v === 'number' && Number.isFinite(v) ? v : fallback);

function axisOf(v: unknown): Axis {
  return { from: num(at(v, 'from')), to: num(at(v, 'to')), unit: stringAt(v, 'unit') ?? '' };
}

export function specOf(v: unknown): ChartSpec | null {
  if (v === null || typeof v !== 'object') return null;
  const kind = stringAt(v, 'kind');
  if (kind === null) return null;
  const series = at(v, 'series');
  // The spec goes to the wasm as it came: only what the view reads is checked.
  const spec = v as ChartSpec;
  return { ...spec, kind, x: axisOf(at(v, 'x')), y: axisOf(at(v, 'y')), series: Array.isArray(series) ? (series as { name: string }[]) : [] };
}

function legendOf(v: unknown): Legend[] {
  return Array.isArray(v) ? v.map((l) => ({ role: stringAt(l, 'role') ?? 'fg', text: stringAt(l, 'text') ?? '', glyph: stringAt(l, 'glyph') ?? '■' })) : [];
}

function cellsOf(v: unknown): RasterCells | undefined {
  const cells = stringAt(v, 'cells');
  if (cells === null) return undefined;
  return { cols: num(at(v, 'cols'), 1), rows: num(at(v, 'rows'), 1), cells };
}

/** A drawing of `cctop`'s (`drawn`, `bar_drawn`, the engine's pictures), or undefined when it is none: a key, a box, and cells or a PNG. */
export function drawnOf(v: unknown): Drawn | undefined {
  const key = stringAt(v, 'key');
  const cols = at(v, 'cols');
  const rows = at(v, 'rows');
  if (key === null || typeof cols !== 'number' || typeof rows !== 'number') return undefined;
  const cells = stringAt(v, 'cells');
  const png = stringAt(v, 'png');
  const w = at(v, 'cell', 'w');
  const h = at(v, 'cell', 'h');
  const cell: CellPx | undefined = typeof w === 'number' && typeof h === 'number' ? { w, h } : undefined;
  if (cells === null && (png === null || cell === undefined)) return undefined;
  const frames = at(v, 'frames');
  return {
    key,
    cols,
    rows,
    palette: at(v, 'palette') === 'light' ? 'light' : 'dark',
    ...(cells !== null ? { cells } : {}),
    ...(png !== null && cell !== undefined ? { png, cell } : {}),
    ...(Array.isArray(frames) ? { frames: frames.filter((f): f is string => typeof f === 'string') } : {}),
  };
}

/** The overview object as the pane reads it, or null before the binary answered. */
export function overviewOf(query: unknown): Overview | null {
  const charts = at(query, 'charts');
  if (!Array.isArray(charts)) return null;
  const out: Chart[] = [];
  for (const c of charts) {
    const spec = specOf(at(c, 'spec'));
    const id = stringAt(c, 'id');
    if (spec === null || id === null) continue;
    const level = stringAt(c, 'verdict', 'level');
    out.push({
      id,
      title: stringAt(c, 'title') ?? id,
      figure: stringAt(c, 'figure') ?? '',
      verdict: {
        level: level === 'watch' || level === 'act' ? level : 'good',
        text: stringAt(c, 'verdict', 'text') ?? '',
        todo: stringAt(c, 'verdict', 'todo'),
        metricId: stringAt(c, 'verdict', 'metric_id'),
      },
      note: stringAt(c, 'note'),
      label: stringAt(c, 'label'),
      spec,
      bar: specOf(at(c, 'bar')),
      readouts: Array.isArray(at(c, 'readouts'))
        ? (at(c, 'readouts') as unknown[]).map((r) => ({ x: num(at(r, 'x')), text: stringAt(r, 'text') ?? '' }))
        : [],
      legend: legendOf(at(c, 'legend')),
      barLegend: legendOf(at(c, 'bar_legend')),
      axis: Array.isArray(at(c, 'axis'))
        ? (at(c, 'axis') as unknown[]).map((m) => ({ x: num(at(m, 'x')), text: stringAt(m, 'text') ?? '', role: stringAt(m, 'role') ?? 'dim' }))
        : [],
      markers: Array.isArray(at(c, 'spec', 'markers'))
        ? (at(c, 'spec', 'markers') as unknown[]).map((m) => ({ kind: stringAt(m, 'kind') ?? '', x: num(at(m, 'x')), role: stringAt(m, 'role') ?? 'fg' }))
        : [],
      thresholds: Array.isArray(at(c, 'spec', 'thresholds'))
        ? (at(c, 'spec', 'thresholds') as unknown[]).map((t) => ({ name: stringAt(t, 'name') ?? '', y: num(at(t, 'y')) }))
        : [],
      prevent: Array.isArray(at(c, 'prevent'))
        ? (at(c, 'prevent') as unknown[]).map((p) => ({
            turn: num(at(p, 'turn')),
            cause: stringAt(p, 'cause') ?? '',
            tokens: num(at(p, 'tokens')),
            habit: stringAt(p, 'habit') ?? '',
          }))
        : [],
      fallback: cellsOf(at(c, 'fallback_cells')),
      barFallback: cellsOf(at(c, 'bar_fallback_cells')),
      drawn: drawnOf(at(c, 'drawn')),
      barDrawn: drawnOf(at(c, 'bar_drawn')),
    });
  }
  return { charts: out, footer: stringAt(query, 'footer') ?? '' };
}

// --------------------------------------------------------------------- sizes

/** The screen split: context across `inner` cells, the pairs in `left` and `right` with a one-cell rule between from PAIRS columns, else stacked. The TUI's `layout`. */
export type Layout = { inner: number; two: boolean; left: number; right: number; sparkline: boolean };

export function layout(columns: number): Layout {
  const inner = Math.max(1, columns - 2);
  const left = Math.floor(Math.max(0, inner - 1) / 2);
  return { inner, two: columns >= PAIRS, left, right: Math.max(0, inner - 1) - left, sparkline: columns < SPARKLINE };
}

/** A detail (#79) has the width to itself: one column whatever the width. */
const oneColumn = (l: Layout, only: readonly string[] | undefined): Layout => (only === undefined ? l : { ...l, two: false });

/** The cells a chart's section is drawn in (the TUI's `Layout::section_width`). */
export function sectionWidth(l: Layout, id: string): number {
  if (!l.two) return l.inner;
  if (id === 'spend' || id === 'cache') return l.left;
  if (id === 'cost_per_turn' || id === 'tool_calls') return l.right;
  return l.inner;
}

/** The turns a per-turn chart keeps at this width: two cells a turn beside the heat map's names and totals (the TUI's `max_turns`). */
export function maxTurnsFor(columns: number): number {
  const l = layout(columns);
  const narrowest = l.two ? l.right : l.inner;
  return Math.max(1, Math.floor(Math.max(0, narrowest - (NAME_MAX + 1 + TOTALS)) / 2));
}

/** The turns a per-turn chart's x axis spans. */
export function turnsIn(spec: ChartSpec): number {
  return Math.max(1, Math.floor(Math.max(0, spec.x.to - spec.x.from)) + 1);
}

/** The size a spec is drawn at when nothing says otherwise (src/overview.rs `default_size`). */
export function defaultSize(spec: ChartSpec): [number, number] {
  switch (spec.kind) {
    case 'area_forecast':
      return [98, 8];
    case 'cumulative_forecast':
    case 'bars':
      return [46, 8];
    case 'pills':
      return [46, 2];
    case 'heat':
      return [46, Math.min(8, Math.max(1, spec.series.length))];
    case 'hill':
      return [46, 9];
    case 'turn_area':
      return [46, 5];
    case 'stacked_bar':
      return [98, 1];
    default:
      return [30, 1];
  }
}

/** The cells a chart takes beside its axis labels: the whole width, except a per-turn chart, three cells a turn when the turns are few, and the heat map, two a turn beside its totals. */
export function chartSize(spec: ChartSpec, avail: number): [number, number] {
  const a = Math.min(MAX_COLS, Math.max(1, avail));
  const [, rows] = defaultSize(spec);
  const n = turnsIn(spec);
  if (spec.kind === 'bars' || spec.kind === 'pills') return [Math.max(1, Math.min(a, n * TURN_CELLS)), rows];
  if (spec.kind === 'heat') return [Math.max(1, Math.min(Math.max(0, a - TOTALS), n * 2)), rows];
  return [a, rows];
}

const fixed = rustFixed;

/** Tokens as the TUI prints them (src/ui/fmt.rs `tokens`): the pane's one formatter. */
export const tokens = formatTokensTui;

/** An axis label: tokens as `412k` or `1M`, dollars without cents when whole, compact past $100 (the TUI's `axis_label`). */
export function axisLabel(unit: string, v: number): string {
  if (unit === 'tokens') {
    const s = tokens(v);
    return s.endsWith('M') && s.includes('.') ? `${s.slice(0, -1).replace(/0+$/, '').replace(/\.$/, '')}M` : s;
  }
  if (unit === 'USD') {
    if (v === 0) return '$0';
    if (v >= 1000) return `$${fixed(v / 1000, 1)}k`;
    if (v >= 100 || Number.isInteger(v)) return `$${fixed(v, 0)}`;
    return `$${fixed(v, 2)}`;
  }
  return fixed(v, 0);
}

/** The top, middle and bottom labels of a chart's y axis: the middle one on a tall chart, never on the bars. */
function yLabels(spec: ChartSpec, rows: number): [string, string, string] {
  const y = spec.y;
  return [axisLabel(y.unit, y.to), rows >= 6 && spec.kind !== 'bars' ? axisLabel(y.unit, (y.from + y.to) / 2) : '', axisLabel(y.unit, y.from)];
}

/** `s` cut to `max` cells with `…`, as the TUI's `fmt::clip` (zero keeps the ellipsis). */
export function clipChars(s: string, max: number): string {
  return width(s) <= max ? s : `${splitCells(s, Math.max(0, max - 1))[0]}…`;
}

function namesGutter(spec: ChartSpec): number {
  return Math.max(0, ...spec.series.map((s) => width(clipChars(s.name, NAME_MAX)))) + 1;
}

/** Where a chart sits in its section: the label column to its left and the cells it is drawn at. */
export type Dims = { gutter: number; cols: number; rows: number };

/** `c`'s Dims in a section `w` cells wide (the TUI's `dims`); one row and no labels in the sparkline form. */
export function dims(c: Chart, w: number, sparkline = false): Dims {
  let gutter: number;
  if (sparkline || c.id === 'cache') gutter = 0;
  else if (c.id === 'tool_calls') gutter = namesGutter(c.spec);
  else gutter = Math.max(GUTTER, ...yLabels(c.spec, defaultSize(c.spec)[1]).map((l) => width(l) + 1));
  const [cols, rows] = chartSize(c.spec, Math.max(0, w - gutter));
  return { gutter, cols, rows: sparkline ? 1 : rows };
}

/**
 * The most cells `c` gets in a section `w` wide, whatever its y axis says:
 * a wider label (`$2.50` after `$3`) takes a cell from the chart, and the
 * axis moves with the values and the clock. The cache has no label column,
 * and the heat map's names change only with its tools.
 */
function widestCols(c: Chart, w: number, d: Dims): number {
  if (c.id === 'cache' || c.id === 'tool_calls') return d.cols;
  return chartSize(c.spec, Math.max(0, w - GUTTER))[0];
}

/** The picture keys of a chart and of its bar. */
export const chartKey = (id: string): string => `chart-${id}`;
export const barKey = (id: string): string => `chart-${id}-bar`;

/**
 * Which charts are pictures first when not all fit (`imagePlan`): the area
 * charts, whose size does not grow with the turns, then the per-turn ones;
 * the countdown comes and goes, so it is last.
 */
const PICTURE_ORDER = [chartKey('context'), chartKey('spend'), barKey('context'), chartKey('cache'), chartKey('tool_calls'), chartKey('cost_per_turn'), barKey('cache')];

/** A key's place in PICTURE_ORDER, an unknown one after all of them. */
function pictureRank(key: string): number {
  const i = PICTURE_ORDER.indexOf(key);
  return i < 0 ? PICTURE_ORDER.length : i;
}

/** The charts with turn numbers under them: the pointer over a turn lights its column. */
const TURN_CHARTS = ['cost_per_turn', 'cache', 'tool_calls'];

/** `stays warm` and how long, apart: the countdown row's two styles. */
function countdownParts(note: string): [string, string] {
  return note.startsWith('stays warm ') ? ['stays warm ', note.slice('stays warm '.length)] : ['', note];
}

/** The cache countdown's width: what is left beside its label and two cells, at most COUNTDOWN. */
function countdownWidth(note: string, w: number): number {
  const [lead, rest] = countdownParts(note);
  return Math.min(COUNTDOWN, Math.max(1, w - width(`${lead}${rest}  `)));
}

/**
 * Every picture the overview draws at `columns`, at the size it is drawn and
 * in the order pictures are given out (PICTURE_ORDER): what pane.tsx renders
 * off the render hook. Each carries `cctop`'s own drawing of it when there is
 * one: the engine's (`engine`, by key) before the answer's `drawn`. With
 * `only`, the charts behind one of the page's (#79), in one column.
 */
export function pictureJobs(o: Overview, columns: number, engine?: ReadonlyMap<string, Drawn>, only?: readonly string[]): PictureJob[] {
  const l = oneColumn(layout(columns), only);
  const jobs: PictureJob[] = [];
  const nativeOf = (key: string, drawn: Drawn | undefined) => {
    const n = engine?.get(key) ?? drawn;
    return n === undefined ? {} : { native: n };
  };
  for (const c of o.charts) {
    if (only !== undefined && !only.includes(c.id)) continue;
    const w = sectionWidth(l, c.id);
    const d = dims(c, w, l.sparkline);
    const key = chartKey(c.id);
    jobs.push({ key, spec: c.spec, cols: d.cols, widest: widestCols(c, w, d), rows: d.rows, cells: l.sparkline, ...(TURN_CHARTS.includes(c.id) ? { spans: turnSpans(c.spec, d.cols) } : {}), ...(c.fallback ? { fallback: c.fallback } : {}), ...nativeOf(key, c.drawn) });
    if (c.bar === null) continue;
    const bar = barKey(c.id);
    const extra = { ...(c.barFallback ? { fallback: c.barFallback } : {}), ...nativeOf(bar, c.barDrawn) };
    if (c.id === 'context') {
      jobs.push({ key: bar, spec: c.bar, cols: Math.min(MAX_COLS, Math.max(1, w)), rows: 1, cells: l.sparkline, ...extra });
    } else if (c.id === 'cache' && c.note !== null) {
      jobs.push({ key: bar, spec: c.bar, cols: countdownWidth(c.note, w), widest: COUNTDOWN, rows: 1, cells: l.sparkline, ...extra });
    }
  }
  return jobs.sort((a, b) => pictureRank(a.key) - pictureRank(b.key));
}

// --------------------------------------------------------------------- draw

/** The rendered pictures, by key; undefined for one not drawn yet. */
export type Pictures = { get(key: string): Picture | SvgPicture | undefined };

/** What charts are drawn with: a terminal has `Raster` and `Image`, an app `Svg` alone (its `Image` is not used). */
export type ChartElements = Pick<ElementTable<'terminal'>, 'Box' | 'Text' | 'Button'> & Partial<Pick<ElementTable<'terminal'>, 'Raster' | 'Image'>> & Partial<Pick<ElementTable<'desktop'>, 'Svg'>>;

export type ChartsActions = {
  /** A turn number pressed under a per-turn chart: show that turn's readout. */
  readout(chart: string, turn: number): void;
};

/**
 * A role's colour in a palette: the charts' own (crates/cctop-charts
 * Theme::DARK and Theme::LIGHT), so a swatch is the colour of what it names.
 */
export const PALETTES: Record<Palette, Record<'fg' | 'track' | 'plain' | 'dim' | 'accent' | 'ok' | 'warn' | 'crit' | 's0' | 's1' | 's2' | 'sand' | 'strong', string>> = {
  dark: { fg: '#EEEEEE', track: '#333333', plain: '#666666', dim: '#888899', accent: '#44CCCC', ok: '#77CC77', warn: '#DDAA44', crit: '#EE4444', s0: '#77AACC', s1: '#AA77EE', s2: '#44CCCC', sand: '#EECC99', strong: '#DD9933' },
  light: { fg: '#222222', track: '#CCCCDD', plain: '#888888', dim: '#555555', accent: '#004477', ok: '#007700', warn: '#774400', crit: '#CC1111', s0: '#4477AA', s1: '#7744AA', s2: '#004477', sand: '#AA7722', strong: '#774400' },
};

/** The background of a turn under the pointer. On a light one `track` is too dark behind the sand of the bars. */
export const LIT: Record<Palette, string> = { dark: PALETTES.dark.track, light: '#DDDDEE' };

export const roleStyle = (role: string, palette: Palette): Omit<Seg, 'text'> => {
  if (role === 'dim') return { dim: true };
  if (role === 'fg') return {};
  const color = (PALETTES[palette] as Record<string, string>)[role];
  return color === undefined ? {} : { color };
};

export const LEVEL: Record<Level, { label: string; color: string }> = {
  good: { label: 'Good', color: THEME.green },
  watch: { label: 'Watch', color: THEME.yellow },
  act: { label: 'Act', color: THEME.red },
};

/** Word-wrap segments into rows of at most `columns` cells at spaces (the TUI's `wrap`, FR-7). */
function wrap(segs: Seg[], columns: number, indent: number): Line[] {
  const rows: Line[] = [[]];
  let used = 0;
  for (const s of segs) {
    let pending = '';
    const flush = (): void => {
      if (pending !== '') rows.at(-1)?.push({ ...s, text: pending });
      pending = '';
    };
    for (const word of s.text.split(/(?<= )/)) {
      const w = width(word);
      if (used + w > columns && used > indent) {
        flush();
        rows.push([seg(' '.repeat(indent))]);
        used = indent;
        const trimmed = word.replace(/^\s+/, '');
        pending += trimmed;
        used += width(trimmed);
      } else {
        pending += word;
        used += w;
      }
    }
    flush();
  }
  return rows;
}

/** A block of rows: its element and how many rows it takes (a pair's rule needs the taller). */
type Block = { el: RenderElement; rows: number };

type Ctx = {
  el: ChartElements;
  pictures: Pictures | undefined;
  readouts: Record<string, number>;
  actions: ChartsActions | undefined;
  sparkline: boolean;
  palette: Palette;
};

const textBlock = (line: Line, ctx: Ctx, key?: string): Block => ({ el: textRow(line.length === 0 ? [seg('')] : line, ctx.el, key), rows: 1 });
const blankBlock = (ctx: Ctx): Block => textBlock([], ctx);

/**
 * The title row. Context: `Title  figure` with the note right-aligned. The
 * others: `Title` with the figure (and a "last N turns" label) right-aligned,
 * the cache's figure in its verdict's colour (the TUI's `title_line`).
 */
function titleLine(c: Chart, w: number, palette: Palette): Line {
  const title = width(c.title);
  if (c.id === 'context') {
    const right = c.note ?? '';
    const figure = clipChars(c.figure, Math.max(0, w - (title + 2)));
    const used = title + 2 + width(figure);
    const shown = width(right) + 2 + used <= w ? right : '';
    const gap = Math.max(0, w - (used + width(shown)));
    return [seg(c.title, { bold: true }), seg('  '), seg(figure, { color: PALETTES[palette].accent }), seg(' '.repeat(gap)), dim(shown)];
  }
  const right = clipChars(c.label === null ? c.figure : `${c.figure} · ${c.label}`, Math.max(0, w - (title + 2)));
  const gap = Math.max(0, w - (title + width(right)));
  const style: Omit<Seg, 'text'> = c.id === 'cache' ? { color: LEVEL[c.verdict.level].color } : { dim: true };
  return [seg(c.title, { bold: true }), seg(' '.repeat(gap)), seg(right, style)];
}

/** `Good` / `Watch` / `Act` bold in its colour, two cells, the sentence, the `Do:` bold, wrapped under the sentence. */
function verdictLines(c: Chart, w: number): Line[] {
  const level = LEVEL[c.verdict.level];
  const segs: Seg[] = [seg(level.label, { color: level.color, bold: true }), seg('  '), seg(c.verdict.text)];
  if (c.verdict.todo !== null) segs.push(seg(' '), seg(c.verdict.todo, { bold: true }));
  return wrap(segs, w, width(level.label) + 2);
}

/** The entries of a key wrapped at `w`, `sep` cells apart: the glyph in its colour, a dim entry as its text alone; an entry longer than the row is clipped (the TUI's `key_lines`). */
function keyLines(items: Legend[], w: number, sep: number, palette: Palette): Line[] {
  const rows: Line[] = [[]];
  let used = 0;
  for (const legend of items) {
    const swatch = legend.role !== 'dim';
    const lead = swatch ? 2 : 0;
    const text = clipChars(legend.text, Math.max(0, w - lead));
    const n = lead + width(text);
    if (used > 0 && used + sep + n > w) {
      rows.push([]);
      used = 0;
    }
    const row = rows.at(-1)!;
    if (used > 0) {
      row.push(seg(' '.repeat(sep)));
      used += sep;
    }
    if (swatch) row.push(seg(legend.glyph, roleStyle(legend.role, palette)), dim(` ${text}`));
    else row.push(dim(text));
    used += n;
  }
  return rows.filter((r) => r.length > 0);
}

/**
 * A chart's key with the shapes on screen. The object's glyphs are those of
 * the cells; a picture draws a marker as a dot. `━` is a marker on the bars
 * and the cache strip only: a threshold is a dashed line in a picture too.
 */
function shownKey(c: Chart, items: Legend[], ctx: Ctx): Legend[] {
  const kind = ctx.pictures?.get(chartKey(c.id))?.kind;
  if (kind !== 'image' && kind !== 'svg') return items;
  return items.map((l) => (l.glyph === '┃' || (l.glyph === '━' && (c.id === 'cost_per_turn' || c.id === 'cache')) ? { ...l, glyph: '●' } : l));
}

/** The spend chart's key: a `┃` per jump, the line its cells draw, as its readout words it, then the legend (a budget, a spend limit). */
export function spendKey(c: Chart): Legend[] {
  const out: Legend[] = [];
  for (const m of c.markers) {
    if (m.kind !== 'jump') continue;
    const r = c.readouts.find((x) => x.x === m.x);
    if (r !== undefined) out.push({ role: m.role, text: r.text, glyph: '┃' });
  }
  return [...out, ...c.legend];
}

/** The turn numbers' places under a per-turn chart: every turn where it fits, or on the heat map the first, every fifth and the last (the TUI's `turn_number_places`). */
export function turnNumbers(spec: ChartSpec, cols: number): { at: number; label: string; turn: number }[] {
  const n = turnsIn(spec);
  const first = Math.floor(spec.x.from);
  const last = first + n - 1;
  const sparse = spec.kind === 'heat';
  const out: { at: number; label: string; turn: number }[] = [];
  let used = 0;
  for (let i = 0; i < n; i++) {
    const turn = first + i;
    if (sparse && !(turn === first || turn === last || turn % 5 === 0)) continue;
    const at = Math.floor((i * cols) / n);
    const label = String(turn);
    // On the heat map the last turn's label wins over a fifth's it would touch.
    if (sparse && turn === last && used > 0 && at < used + 1) {
      const prev = out.pop();
      if (prev !== undefined) used = prev.at;
    }
    if ((at < used && used > 0) || at + label.length > cols) continue;
    used = at + label.length + 1;
    out.push({ at, label, turn });
  }
  return out;
}

/** The x axis' labels under a time chart: its first value, then the object's marks at their `x`, one at the end right-aligned (the TUI's `axis_places`). */
export function axisPlaces(c: Chart, cols: number): { at: number; text: string; role: string }[] {
  const x = c.spec.x;
  const first = x.unit === 'min' ? `${axisLabel(x.unit, x.from)} min` : `${x.unit} ${axisLabel(x.unit, x.from)}`;
  const atEnd = (v: number): boolean => v >= x.to - 1e-9;
  const marks = c.axis.map((m) => ({ ...m }));
  if (!marks.some((m) => atEnd(m.x))) {
    const end = axisLabel(x.unit, x.to);
    marks.push({ x: x.to, text: x.unit === 'min' ? `${end} min` : end, role: 'dim' });
  }
  // The end first: it is placed whatever else fits (a stable sort, as Rust's).
  marks.sort((a, b) => Number(!atEnd(a.x)) - Number(!atEnd(b.x)));
  const out = [{ at: 0, text: first, role: 'dim' }];
  const span = Math.max(x.to - x.from, Number.MIN_VALUE);
  for (const m of marks) {
    const len = width(m.text);
    if (len > cols) continue;
    const start = atEnd(m.x) ? cols - len : Math.min(Math.round(((m.x - x.from) / span) * Math.max(0, cols - 1)), cols - len);
    const clear = out.every((p) => {
      const e = p.at + width(p.text);
      return start >= e + 2 || start + len + 2 <= p.at;
    });
    if (clear) out.push({ at: start, text: m.text, role: m.role });
  }
  return out.sort((a, b) => a.at - b.at);
}

function axisRow(c: Chart, indent: number, cols: number, palette: Palette): Line {
  const out: Line = [seg(' '.repeat(indent))];
  let used = 0;
  for (const p of axisPlaces(c, cols)) {
    out.push(seg(' '.repeat(p.at - used)), seg(p.text, roleStyle(p.role, palette)));
    used = p.at + width(p.text);
  }
  return out;
}

/** One hover area under a per-turn chart: the cells `x0..x1` and the turns it stands for (the first names its scope). */
export type TurnArea = { turn: number; turns: number[]; x0: number; x1: number };

/**
 * The turn columns of a per-turn chart `cols` cells wide: one area a turn,
 * or, where a turn would get no whole cell, one area per two turns (or as
 * many as it takes) — spec §8. The areas meet and cover the chart.
 */
export function turnAreas(spec: ChartSpec, cols: number): TurnArea[] {
  const n = turnsIn(spec);
  const first = Math.floor(spec.x.from);
  const k = Math.max(1, Math.ceil(n / Math.max(1, cols)));
  const out: TurnArea[] = [];
  for (let i = 0; i < n; i += k) {
    const turns = Array.from({ length: Math.min(k, n - i) }, (_, j) => first + i + j);
    const x0 = Math.floor((i * cols) / n);
    const x1 = Math.floor((Math.min(i + k, n) * cols) / n);
    const last = out.at(-1);
    if (x1 <= x0 && last !== undefined) {
      last.turns.push(...turns);
      continue;
    }
    out.push({ turn: turns[0]!, turns, x0, x1 });
  }
  return out;
}

/** The areas as the cells of a chart, each under its first turn. */
export const turnSpans = (spec: ChartSpec, cols: number): Span[] => turnAreas(spec, cols).map(({ turn, x0, x1 }) => ({ x: turn, x0, x1 }));

/** The hover scope a turn column and its readout share. */
export const turnScope = (chart: string, turn: number): string => `cctop-${chart}-turn-${turn}`;

/**
 * The turn numbers row, as the TUI writes it, cut into one keyed Box per
 * turn column: each joins its turn's hover scope (the pointer over the
 * column, in the flow, reveals the turn's readout) and holds its share of
 * the numbers as a plain Button that pins that turn's readout.
 */
function numbersRow(c: Chart, indent: number, cols: number, ctx: Ctx): Block {
  const lit = LIT[ctx.palette];
  const picked = ctx.readouts[c.id];
  const { Box, Button, Text, Raster } = ctx.el;
  let text = '';
  for (const p of turnNumbers(c.spec, cols)) text += ' '.repeat(p.at - text.length) + p.label;
  text = text.padEnd(cols);
  // An app frames every Button, wider than the turn's column: there they are words (#82).
  const actions = Raster === undefined ? undefined : ctx.actions;
  const parts: RenderElement[] = [];
  if (indent > 0) parts.push(textRow([seg(' '.repeat(indent))], ctx.el));
  for (const a of turnAreas(c.spec, cols)) {
    const label = text.slice(a.x0, a.x1);
    parts.push(
      <Box key={`hover-${c.id}-${a.turn}`} width={a.x1 - a.x0} flexShrink={0} {...litBox(turnScope(c.id, a.turn), lit, picked !== undefined && a.turns.includes(picked))}>
        {actions === undefined ? (
          <Text wrap="truncate" dimColor>
            {label}
          </Text>
        ) : (
          <Button key={`turn-${c.id}-${a.turn}`} label={label} plain dimColor onPress={() => actions.readout(c.id, a.turn)} />
        )}
      </Box>,
    );
  }
  return { el: <Box flexDirection="row">{parts}</Box>, rows: 1 };
}

/** How a chart's cells are cut: its turns, the scope of each, the colour that lights one, the turn that stays lit. */
export type SliceOptions = { spans: readonly Span[]; scope: (x: number) => string; lit: string; picked?: number };

/** The props of a Box that is lit under its turn's scope, and stays so while its turn is the pressed one. */
export const litBox = (scope: string, lit: string, isPicked: boolean): { hover: { scope: string; backgroundColor: string }; backgroundColor?: string } => ({
  hover: { scope, backgroundColor: lit },
  ...(isPicked ? { backgroundColor: lit } : {}),
});

/**
 * A picture placed on whole cells, or a blank box its size until it is drawn;
 * in an app its words are in that box, since none may come (#82).
 * With `slices` a Raster is cut into one a turn, each in a Box of the turn's
 * scope: the Box's background shows through the empty cells (one under the
 * whole Raster, or over it, does not). An Image cannot be cut.
 */
export function pictureEl(key: string, cols: number, rows: number, alt: string, ctx: Pick<Ctx, 'el' | 'pictures'>, slices?: SliceOptions): { el: RenderElement; cols: number; rows: number } {
  const { Box, Text, Raster, Image, Svg } = ctx.el;
  const p = ctx.pictures?.get(key);
  const isDrawn = p?.kind === 'svg' ? Svg !== undefined : p?.kind === 'image' ? Image !== undefined : p !== undefined && Raster !== undefined;
  if (p === undefined || !isDrawn) {
    const words = Raster === undefined && rows > 0 ? <Text wrap="wrap" maxLines={rows} dimColor>{alt}</Text> : null;
    return { el: <Box key={key} width={cols} height={rows} flexShrink={0}>{words}</Box>, cols, rows };
  }
  // The box is in cells, the drawing larger than any app's: it is shrunk to the box.
  if (p.kind === 'svg') return { el: <Box key={key} width={p.cols} height={p.rows} flexShrink={0} overflow="hidden">{Svg !== undefined && <Svg source={p.svg} alt={alt} />}</Box>, cols: p.cols, rows: p.rows };
  if (Raster === undefined || Image === undefined) throw new Error('a terminal draws cells and pictures');
  if (p.kind === 'image') return { el: <Image key={key} source={{ png: p.png }} columns={p.cols} rows={p.rows} alt={alt} />, cols: p.cols, rows: p.rows };
  if (slices === undefined || !canSlice(p, slices.spans)) return { el: <Raster key={key} columns={p.cols} rows={p.rows} cells={p.cells} />, cols: p.cols, rows: p.rows };
  const cut = slices.spans.map((s) => {
    const w = s.x1 - s.x0;
    const k = sliceKey(key, s.x);
    return (
      <Box key={k} width={w} height={p.rows} flexShrink={0} {...litBox(slices.scope(s.x), slices.lit, s.x === slices.picked)}>
        <Raster key={k} columns={w} rows={p.rows} cells={sliceCells(p.cells, p.cols, p.rows, s)} />
      </Box>
    );
  });
  return { el: <Box flexDirection="row">{cut}</Box>, cols: p.cols, rows: p.rows };
}

/** The chart's cells beside its label column, and what follows them on each row (the heat map's totals). */
function chartBand(c: Chart, d: Dims, labels: string[], ctx: Ctx, after: string[] = []): { block: Block; cols: number } {
  const { Box, Text } = ctx.el;
  const alt = c.readouts.at(-1)?.text ?? `${c.title} ${c.figure}`;
  const areas = TURN_CHARTS.includes(c.id) ? turnAreas(c.spec, d.cols) : [];
  const picked = areas.find((a) => a.turns.includes(ctx.readouts[c.id] ?? NaN))?.turn;
  const slices: SliceOptions = {
    spans: turnSpans(c.spec, d.cols),
    scope: (x) => turnScope(c.id, x),
    lit: LIT[ctx.palette],
    ...(picked === undefined ? {} : { picked }),
  };
  const pic = pictureEl(chartKey(c.id), d.cols, d.rows, alt, ctx, areas.length > 0 ? slices : undefined);
  const column = (lines: string[], w: number, key: string): RenderElement => (
    <Box key={key} flexDirection="column" width={w} flexShrink={0}>
      {Array.from({ length: pic.rows }, (_, i) => (
        <Box key={`${key}-${i}`}>
          <Text wrap="truncate" dimColor>
            {padCells(lines[i] ?? '', w)}
          </Text>
        </Box>
      ))}
    </Box>
  );
  const totals = Math.max(0, ...after.map((t) => width(t)));
  return {
    block: {
      el: (
        <Box flexDirection="row" height={pic.rows}>
          {d.gutter > 0 ? column(labels, d.gutter, `axis-${c.id}`) : null}
          <Box key={`plot-${c.id}`} width={pic.cols} height={pic.rows} flexShrink={0} position="relative">
            {pic.el}
          </Box>
          {totals > 0 ? column(after, totals, `after-${c.id}`) : null}
        </Box>
      ),
      rows: pic.rows,
    },
    cols: pic.cols,
  };
}

/** The y labels per row of a chart with an axis column: top, middle (half way down), bottom. */
function axisColumn(c: Chart, rows: number): string[] {
  const [top, mid, bottom] = yLabels(c.spec, rows);
  const last = rows - 1;
  return Array.from({ length: rows }, (_, i) => (i === 0 ? top : i === last ? bottom : i === Math.ceil(last / 2) ? mid : ''));
}

/** The readout lines a text takes: wrapped under the chart, at most two rows. */
function readoutLines(text: string, w: number): Line[] {
  return wrap([seg(text)], w, 2).slice(0, 2);
}

/** The readouts a per-turn chart reveals: one per turn shown, the latest when none is picked. */
function turnReadouts(c: Chart): Readout[] {
  const n = turnsIn(c.spec);
  const first = Math.floor(c.spec.x.from);
  return c.readouts.filter((r) => r.x >= first && r.x < first + n && Number.isInteger(r.x));
}

function padded(lines: Line[], rows: number, w: number): string[] {
  return Array.from({ length: rows }, (_, i) => padCells(splitCells((lines[i] ?? []).map((s) => s.text).join(''), Math.max(w, 0))[0], w));
}

/**
 * Rows `base` with each turn's readout laid over them, hidden until its turn
 * column is hovered (a turn number's press pins one as the base instead).
 */
function overlaid(c: Chart, base: Line[], w: number, ctx: Ctx, key: string, cap?: number): Block {
  const { Box, Text } = ctx.el;
  const turns = turnReadouts(c);
  const rows = cap ?? Math.max(base.length, ...turns.map((r) => readoutLines(r.text, w).length));
  return {
    el: (
      <Box key={key} flexDirection="column" height={rows} position="relative">
        {Array.from({ length: rows }, (_, i) => textRow(base[i] ?? [seg('')], ctx.el, `${key}-row-${i}`))}
        {turns.map((r) => (
          <Box key={`${key}-${r.x}`} position="absolute" top={0} left={0} width={w} height={rows} flexDirection="column" display="none" hover={{ scope: turnScope(c.id, r.x), display: 'flex' }}>
            {padded(readoutLines(r.text, w), rows, w).map((line, i) => (
              <Box key={`${key}-${r.x}-${i}`}>
                <Text wrap="truncate">{line}</Text>
              </Box>
            ))}
          </Box>
        ))}
      </Box>
    ),
    rows,
  };
}

/** The readout picked by a turn number's press, else the latest: the cost chart's row. */
function shownReadout(c: Chart, ctx: Ctx): Readout | undefined {
  const picked = ctx.readouts[c.id];
  return c.readouts.find((r) => r.x === picked) ?? c.readouts.at(-1);
}

/**
 * The cache's readouts: nothing on the screen until a turn column is
 * hovered or pressed, then that turn's sentence in the flow under the
 * countdown (beside the taller heat map, so the pair does not move).
 */
function hiddenReadouts(c: Chart, w: number, ctx: Ctx): Block | null {
  const { Box, Text } = ctx.el;
  const turns = turnReadouts(c);
  if (turns.length === 0) return null;
  const picked = ctx.readouts[c.id];
  return {
    el: (
      <Box key={`readout-${c.id}`} flexDirection="column">
        {turns.map((r) => (
          <Box key={`readout-${c.id}-${r.x}`} flexDirection="column" {...(r.x === picked ? {} : { display: 'none' as const, hover: { scope: turnScope(c.id, r.x), display: 'flex' as const } })}>
            {readoutLines(r.text, w).map((l, i) => (
              <Box key={`readout-${c.id}-${r.x}-${i}`}>
                <Text wrap="truncate">{l.map((s) => s.text).join('')}</Text>
              </Box>
            ))}
          </Box>
        ))}
      </Box>
    ),
    rows: turns.some((r) => r.x === picked) ? readoutLines(turns.find((r) => r.x === picked)!.text, w).length : 0,
  };
}

function column(blocks: Block[], ctx: Ctx, w?: number): Block {
  const { Box } = ctx.el;
  const sized = w === undefined ? {} : { width: w, flexShrink: 0 };
  return { el: <Box flexDirection="column" {...sized}>{blocks.map((b) => b.el)}</Box>, rows: blocks.reduce((n, b) => n + b.rows, 0) };
}

function lines(ls: Line[], ctx: Ctx): Block[] {
  return ls.map((l) => textBlock(l, ctx));
}

/** A section's head (title and verdict) and body (what follows the blank row), apart so a pair can align its bodies. */
type Section = { head: Block[]; body: Block[] };

function head(c: Chart, w: number, wrapW: number, ctx: Ctx): Block[] {
  return [textBlock(titleLine(c, w, ctx.palette), ctx, c.verdict.metricId ?? undefined), ...lines(verdictLines(c, wrapW), ctx)];
}

/** A chart with its y axis on the left. */
function axisChart(c: Chart, w: number, ctx: Ctx): { block: Block; d: Dims; cols: number } {
  const d = dims(c, w, ctx.sparkline);
  const band = chartBand(c, d, axisColumn(c, d.rows), ctx);
  return { block: band.block, d, cols: band.cols };
}

function contextBody(c: Chart, w: number, ctx: Ctx): Block[] {
  const out: Block[] = [];
  if (c.bar !== null) {
    const alt = c.barLegend.map((l) => l.text).join(' · ') || ' ';
    const bar = pictureEl(barKey(c.id), Math.min(MAX_COLS, Math.max(1, w)), 1, alt, ctx);
    out.push({ el: bar.el, rows: bar.rows });
    out.push(...lines(keyLines(c.barLegend, w, 2, ctx.palette), ctx));
  }
  // The threshold's name right-aligned above the chart (`auto-compact 967k`).
  const mark = clipChars(c.thresholds.map((t) => `${t.name} ${axisLabel(c.spec.y.unit, t.y)}`).join(' · '), w);
  out.push(textBlock([seg(' '.repeat(Math.max(0, w - width(mark)))), seg(mark, roleStyle('warn', ctx.palette))], ctx));
  const chart = axisChart(c, w, ctx);
  out.push(chart.block, textBlock(axisRow(c, chart.d.gutter, chart.cols, ctx.palette), ctx));
  out.push(...lines(keyLines(shownKey(c, c.legend, ctx), w, 2, ctx.palette), ctx));
  return out;
}

function spendBody(c: Chart, w: number, ctx: Ctx): Block[] {
  const chart = axisChart(c, w, ctx);
  return [chart.block, textBlock(axisRow(c, chart.d.gutter, chart.cols, ctx.palette), ctx), ...lines(keyLines(shownKey(c, spendKey(c), ctx), w, 2, ctx.palette), ctx)];
}

function costBody(c: Chart, w: number, ctx: Ctx): Block[] {
  const chart = axisChart(c, w, ctx);
  const out = [chart.block, numbersRow(c, chart.d.gutter, chart.cols, ctx)];
  const shown = shownReadout(c, ctx);
  if (shown !== undefined) out.push(overlaid(c, readoutLines(shown.text, w), w, ctx, `readout-${c.id}`));
  out.push(...lines(keyLines(shownKey(c, c.legend, ctx), w, 2, ctx.palette), ctx));
  return out;
}

function cacheBody(c: Chart, w: number, ctx: Ctx): Block[] {
  const d = dims(c, w, ctx.sparkline);
  const band = chartBand(c, d, [], ctx);
  const out = [band.block, numbersRow(c, 0, band.cols, ctx), ...lines(keyLines(shownKey(c, c.legend, ctx), w, 2, ctx.palette), ctx)];
  if (c.note !== null && c.bar !== null) {
    const { Box } = ctx.el;
    const [lead, rest] = countdownParts(c.note);
    const bar = pictureEl(barKey(c.id), countdownWidth(c.note, w), 1, c.note, ctx);
    out.push({ el: <Box flexDirection="row">{textRow([dim(lead), seg(rest, { bold: true }), seg('  ')], ctx.el)}{bar.el}</Box>, rows: 1 });
  }
  const hidden = hiddenReadouts(c, w, ctx);
  if (hidden !== null) out.push(hidden);
  if (c.prevent.length > 0) {
    out.push(blankBlock(ctx), textBlock([{ text: 'How to avoid each rebuild', dim: true, bold: true }], ctx));
    for (const p of c.prevent) {
      const headText = `turn ${p.turn}`;
      const indent = Math.max(PREVENT_INDENT, width(headText) + 1);
      out.push(textBlock([seg(headText, { color: THEME.red }), seg(' '.repeat(indent - width(headText))), dim(clipChars(`${p.cause} · ${tokens(p.tokens)}`, Math.max(0, w - indent)))], ctx));
      out.push(textBlock([seg(' '.repeat(indent)), seg(clipChars(p.habit, Math.max(0, w - indent)))], ctx));
    }
  }
  return out;
}

/** A tool's calls over the turns shown, beside its row of the heat map (the TUI's `heat_total`). */
export function heatTotal(s: { points?: { y: number }[] }): string {
  return String(Math.round((s.points ?? []).reduce((n, p) => n + Math.max(0, p.y), 0)));
}

function toolsBody(c: Chart, w: number, ctx: Ctx): Block[] {
  const d = dims(c, w, ctx.sparkline);
  const names = c.spec.series.map((s) => clipChars(s.name, NAME_MAX));
  const labels = d.gutter === 0 ? [] : names.map((n) => `${padCells(n, d.gutter - 1, true)} `);
  const room = w - (d.gutter + d.cols);
  const totals = ctx.sparkline ? [] : c.spec.series.map((s) => heatTotal(s as { points?: { y: number }[] })).map((t) => (room >= 2 + t.length ? `  ${t}` : ''));
  const band = chartBand(c, d, labels, ctx, totals);
  const key = keyLines(shownKey(c, c.legend, ctx), w, 3, ctx.palette);
  const out = [band.block, numbersRow(c, d.gutter, band.cols, ctx)];
  // Over the key's own rows: the pair does not grow under the pointer, nor for a turn that was pressed.
  const picked = c.readouts.find((r) => r.x === ctx.readouts[c.id]);
  const base = picked === undefined ? key : readoutLines(picked.text, w);
  if (key.length > 0) out.push(overlaid(c, base, w, ctx, `readout-${c.id}`, key.length));
  return out;
}

function section(c: Chart, w: number, wrapW: number, ctx: Ctx): Section {
  const h = head(c, w, wrapW, ctx);
  switch (c.id) {
    case 'context':
      return { head: h, body: contextBody(c, w, ctx) };
    case 'spend':
      return { head: h, body: spendBody(c, w, ctx) };
    case 'cost_per_turn':
      return { head: h, body: costBody(c, w, ctx) };
    case 'cache':
      return { head: h, body: cacheBody(c, w, ctx) };
    default:
      return { head: h, body: toolsBody(c, w, ctx) };
  }
}

/** A section stacked: its head, a blank row, its body. */
const stacked = (s: Section, ctx: Ctx): Block[] => [...s.head, blankBlock(ctx), ...s.body];

const rule = (w: number): Line => [dim('─'.repeat(w))];

/** Two sections side by side, a one-cell `│` between as tall as the taller; the heads padded to one height so both bodies start on one row. */
function pair(a: Section, b: Section, l: Layout, ctx: Ctx): Block {
  const { Box } = ctx.el;
  const heads = Math.max(a.head.length, b.head.length);
  const aligned = (s: Section): Block[] => [...s.head, ...Array.from({ length: heads + 1 - s.head.length }, () => blankBlock(ctx)), ...s.body];
  const left = column(aligned(a), ctx, l.left);
  const right = column(aligned(b), ctx, l.right);
  const rows = Math.max(left.rows, right.rows);
  const sep = column(
    Array.from({ length: rows }, () => textBlock([dim('│')], ctx)),
    ctx,
    1,
  );
  return {
    el: (
      <Box flexDirection="row">
        {left.el}
        {sep.el}
        {right.el}
      </Box>
    ),
    rows,
  };
}

/** What the overview body draws with: the elements, the pictures pane.tsx rendered, the picked readouts, the presses. */
export type OverviewChartsInput = {
  el: ChartElements;
  /** Rows pinned under the charts, above the footer: the coach's nudge. */
  pinned?: RenderElement[];
  pictures?: Pictures;
  /** What the key and the figures are coloured in; dark when not given. */
  palette?: Palette;
  readouts?: Record<string, number>;
  actions?: ChartsActions;
  /** The charts to show, in one column: what is behind one of the page's (#79). */
  only?: readonly string[];
};

/** The overview's rows at `columns`: no height limit, the pane's body scrolls. */
export function renderOverviewCharts(o: Overview, columns: number, input: OverviewChartsInput): RenderElement {
  const { Box } = input.el;
  const only = input.only;
  const l = oneColumn(layout(columns), only);
  const ctx: Ctx = { el: input.el, pictures: input.pictures, readouts: input.readouts ?? {}, actions: input.actions, sparkline: l.sparkline, palette: input.palette ?? 'dark' };
  const by = (id: string): Chart | undefined => o.charts.find((c) => c.id === id);
  const out: Block[] = [];
  if (only !== undefined) {
    // No rules, no footer: one body, as Console draws its own.
    only.forEach((id, i) => {
      const c = by(id);
      if (c !== undefined) out.push(...(i > 0 ? [blankBlock(ctx)] : []), ...stacked(section(c, l.inner, l.inner, ctx), ctx));
    });
    return (
      <Box flexDirection="column" paddingLeft={1}>
        {out.map((b) => b.el)}
      </Box>
    );
  }
  const context = by('context');
  if (context !== undefined) {
    out.push(...stacked(section(context, l.inner, l.inner, ctx), ctx), textBlock(rule(l.inner), ctx));
  }
  for (const [ida, idb] of [
    ['spend', 'cost_per_turn'],
    ['cache', 'tool_calls'],
  ] as const) {
    const a = by(ida);
    const b = by(idb);
    if (a === undefined || b === undefined) continue;
    // The left verdict keeps a cell clear of the rule.
    if (l.two) out.push(pair(section(a, l.left, Math.max(1, l.left - 1), ctx), section(b, l.right, l.right, ctx), l, ctx));
    else out.push(...stacked(section(a, l.inner, l.inner, ctx), ctx), blankBlock(ctx), ...stacked(section(b, l.inner, l.inner, ctx), ctx));
    out.push(textBlock(rule(l.inner), ctx));
  }
  for (const p of input.pinned ?? []) out.push({ el: p, rows: 1 });
  // Wrapped, never cut, as the TUI draws it.
  out.push(...lines(wrap([dim(o.footer)], l.inner, 0), ctx));
  return (
    <Box flexDirection="column" paddingLeft={1}>
      {out.map((b) => b.el)}
    </Box>
  );
}
