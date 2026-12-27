// The Overview page in the pane (#79), drawn from `page` of `cctop query
// overview`: context, cost, cache and tools over one row of turns, the
// coach's nudge as a band above them. The twin of src/ui/overview_page.rs,
// row for row (tests/pane/overview-page.test.ts reads its snapshots); the
// band and its buttons are the pane's alone. Under 60 columns every chart is
// one row, up to 99 the words stand above each chart, from 100 beside it.
import { splitCells } from '../cells';
import type { RenderElement } from 'claude-code';
import type { Drawn, Palette, PictureJob, Span } from '../charts';
import { bandRows, buttonRows, type BandButton } from './band';
import { fillTexts, type Coach } from './coach';
import type { CoachPage, TipButton } from './coach-page';
import { at, stringAt } from './format';
import { ACCENT, dim, fit, seg, textRow, width, type Line, type Seg } from './frame';
import { LEVEL, LIT, PALETTES, clipChars, drawnOf, litBox, pictureEl, roleStyle, specOf, turnScope, type ChartElements, type ChartSpec, type Dims, type Level, type Pictures } from './overview-charts';

// ------------------------------------------------------------------ the object

export type Slot = { x: number; label: string; fold: number; readout: string };
export type PageKey = { role: string; glyph: string; text: string; short: string };
export type Brief = { level: Level; text: string; side: string; todo: string | null; metricId: string | null };
export type PageChart = {
  id: string;
  /** The digit of the body behind it. */
  key: string;
  title: string;
  figure: string;
  figureSide: string;
  aside: string;
  asideSide: string;
  brief: Brief;
  spec: ChartSpec;
  top: string;
  bottom: string;
  limit: { y: number; label: string } | null;
  rows: { name: string; total: number }[];
  drawn: Drawn | undefined;
};
export type Page = { slots: Slot[]; charts: PageChart[]; key: PageKey[]; limits: string; limitsShort: string; limitsLevel: Level };

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const textAt = (v: unknown, key: string): string => stringAt(v, key) ?? '';
const levelOf = (v: unknown): Level => (v === 'watch' || v === 'act' ? v : 'good');
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);

/** The charts of a page, in its order. */
const IDS = ['context', 'cost', 'cache', 'tools'];

function chartOf(c: unknown): PageChart | null {
  const spec = specOf(at(c, 'spec'));
  if (spec === null) return null;
  const limit = at(c, 'limit');
  return {
    id: textAt(c, 'id'),
    key: textAt(c, 'key'),
    title: textAt(c, 'title'),
    figure: textAt(c, 'figure'),
    figureSide: textAt(c, 'figure_side'),
    aside: textAt(c, 'aside'),
    asideSide: textAt(c, 'aside_side'),
    brief: {
      level: levelOf(at(at(c, 'brief'), 'level')),
      text: stringAt(c, 'brief', 'text') ?? '',
      side: stringAt(c, 'brief', 'side') ?? '',
      todo: stringAt(c, 'brief', 'todo'),
      metricId: stringAt(c, 'brief', 'metric_id'),
    },
    spec,
    top: textAt(c, 'top'),
    bottom: textAt(c, 'bottom'),
    limit: limit === null || typeof limit !== 'object' ? null : { y: num(at(limit, 'y')), label: textAt(limit, 'label') },
    rows: list(at(c, 'rows')).map((r) => ({ name: textAt(r, 'name'), total: num(at(r, 'total')) })),
    drawn: drawnOf(at(c, 'drawn')),
  };
}

/** The page of an overview answer, or null before one came and from a `cctop` that sends none (before 0.12.0). */
export function pageOf(query: unknown): Page | null {
  const page = at(query, 'page');
  const charts = list(at(page, 'charts')).map(chartOf);
  if (!IDS.every((id, i) => charts[i]?.id === id)) return null;
  return {
    slots: list(at(page, 'slots')).map((s) => ({ x: num(at(s, 'x')), label: textAt(s, 'label'), fold: num(at(s, 'fold')), readout: textAt(s, 'readout') })),
    charts: charts.filter((c): c is PageChart => c !== null),
    key: list(at(page, 'key')).map((k) => ({ role: textAt(k, 'role'), glyph: textAt(k, 'glyph'), text: textAt(k, 'text'), short: textAt(k, 'short') })),
    limits: textAt(page, 'limits'),
    limitsShort: textAt(page, 'limits_short'),
    limitsLevel: levelOf(at(page, 'limits_level')),
  };
}

// ---------------------------------------------------------------- the geometry

/** The labels left of the charts: `3: Cache` and a gap. */
const GUTTER = 9;
/** What stands right of the charts: `300k`, `97%`, a tool's calls. */
const RIGHT = 5;

export type Form = 'narrow' | 'stacked' | 'beside';
/** `inner`: the cells between the margins of one; `turn`: the cells a turn takes, its gap included; `slots`: the turns that fit; `words`: the column beside the charts. */
export type PageLayout = { form: Form; inner: number; turn: number; slots: number; words: number };

/** The TUI's `page_layout`. */
export function pageLayout(columns: number): PageLayout {
  const inner = Math.max(1, columns - 2);
  const form: Form = columns < 60 ? 'narrow' : columns < 100 ? 'stacked' : 'beside';
  const turn = form === 'narrow' ? 2 : form === 'stacked' ? 3 : 4;
  const words = form === 'beside' ? Math.min(48, 32 + Math.floor(Math.max(0, inner - 103) / 4)) : 0;
  const slots = Math.floor(Math.max(0, inner - (GUTTER + RIGHT + (words > 0 ? words + 1 : 0))) / turn);
  return { form, inner, turn, slots: Math.max(1, slots), words };
}

/** The turns the page keeps at this width: what the pane asks `cctop` for (the TUI's `page_turns`). */
export const pageTurns = (columns: number): number => pageLayout(columns).slots;

/** Where a chart is drawn: every chart of a page starts at the same cell and is as wide (the TUI's `page_dims`). */
export function pageDims(p: Page, c: PageChart, columns: number): Dims {
  const l = pageLayout(columns);
  const rows = l.form === 'narrow' || c.id === 'cache' ? 1 : c.id === 'tools' ? Math.max(1, c.rows.length) : l.form === 'beside' && c.id === 'context' ? 6 : 5;
  return { gutter: GUTTER, cols: Math.min(l.slots, Math.max(1, p.slots.length)) * l.turn, rows };
}

/** The page with the newest turns that fit `columns`: one read at a wider body has more until the next answer. */
const cutPage = (p: Page, columns: number): Page => {
  const { slots } = pageLayout(columns);
  return p.slots.length > slots ? { ...p, slots: p.slots.slice(-slots) } : p;
};

/** The cells of each slot in every chart of the page. */
export function pageSpans(p: Page, columns: number): Span[] {
  const { turn } = pageLayout(columns);
  return cutPage(p, columns).slots.map((s, i) => ({ x: s.x, x0: i * turn, x1: (i + 1) * turn }));
}

/** The picture key of a page's chart. */
export const pageKey = (id: string): string => `page-${id}`;
/** Which charts are pictures first when not all fit (`imagePlan`). */
const PICTURE_ORDER = ['context', 'cost', 'tools', 'cache'];

/** Every picture the page draws at `columns`: what pane.tsx renders off the render hook, each with `cctop`'s own drawing of it when there is one (the engine's before the answer's). */
export function pageJobs(p: Page, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[] {
  const spans = pageSpans(p, columns);
  const jobs = p.charts.map((c) => {
    const d = pageDims(p, c, columns);
    const native = engine?.get(pageKey(c.id)) ?? c.drawn;
    return { key: pageKey(c.id), spec: c.spec, cols: d.cols, rows: d.rows, cells: pageLayout(columns).form === 'narrow', spans, ...(native ? { native } : {}) };
  });
  const rank = (key: string): number => PICTURE_ORDER.findIndex((id) => pageKey(id) === key);
  return jobs.sort((a, b) => rank(a.key) - rank(b.key));
}

// -------------------------------------------------------------------- the rows

/** `Watch` and two cells. */
const LEVEL_CELLS = 7;
/** Where the figures start in the titles above a chart. */
const FIGURE = 12;
const TALLER = 'taller = more calls';

/** A run of text, or a press: a Button drawn `1: Context` with the digit the engine's own chrome, and `rest` (a metric's number) in it after the name. */
type Part = Seg & { press?: { key: string; hotkey?: string; rest?: Seg[]; onPress: () => void } };
/** What stands on a row, each run at its column. */
type Placed = [number, Part[]];

const chrome = (p: Part): string => (p.press?.hotkey === undefined ? '' : `${p.press.hotkey}: `);
const partWidth = (p: Part): number => width(chrome(p)) + width(p.text) + (p.press?.rest ?? []).reduce((n, s) => n + width(s.text), 0);
const partsWidth = (ps: Part[]): number => ps.reduce((n, p) => n + partWidth(p), 0);

/** A press with more than its name, as the press of its name and the rest beside it: the form that can be cut. */
const loose = (p: Part): Part[] => (p.press?.rest === undefined ? [p] : [{ ...p, press: { ...p.press, rest: undefined } }, ...p.press.rest]);

/** Runs placed on a row `w` cells wide; what would lie over an earlier one starts after it (the TUI's `place`). */
function place(w: number, parts: Placed[]): Part[] {
  const out: Part[] = [];
  let used = 0;
  for (const [x, runs] of parts) {
    if (x > used) {
      out.push(seg(' '.repeat(x - used)));
      used = x;
    }
    // A name and its number that do not fit are cut like any text; the name stays a press while it fits.
    const cut = partsWidth(runs) > w - used ? runs.flatMap(loose) : runs;
    for (const run of cut) {
      const room = w - used;
      const n = partWidth(run);
      if (room <= 0 || n === 0) continue;
      used += Math.min(n, room);
      // A press that does not fit is its text alone, cut.
      out.push(n > room ? { ...run, text: clipChars(`${chrome(run)}${run.text}`, room), press: undefined } : run);
    }
  }
  return out;
}

/** `s` in rows of at most `w` cells, broken at blanks; a longer word is cut (the TUI's `verdict::words`). */
function words(s: string, w: number): string[] {
  const out: string[] = [];
  for (const raw of s.split(/\s+/).filter((x) => x !== '')) {
    const word = clipChars(raw, w);
    const last = out.at(-1);
    if (last !== undefined && width(last) + 1 + width(word) <= w) out[out.length - 1] = `${last} ${word}`;
    else out.push(word);
  }
  return out;
}

/** A row of a brief and the cell its bold part (the `Do:`) starts at. */
type BriefRow = [string, number];

/** The words beside a chart (the TUI's `Brief::side_rows`): the `Do:` starts a row of its own unless that makes one row more. */
export function sideRows(b: Brief, w: number): BriefRow[] {
  const side = words(b.side, w).map((r): BriefRow => [r, width(r)]);
  if (b.todo === null) return side;
  const apart = [...side, ...words(b.todo, w).map((r): BriefRow => [r, 0])];
  let left = b.side.split(/\s+/).filter((x) => x !== '').length;
  const joined = words(`${b.side} ${b.todo}`, w).map((r): BriefRow => {
    const here = r.split(' ');
    const n = Math.min(left, here.length);
    left -= n;
    const at = here.slice(0, n).reduce((sum, x) => sum + width(x) + 1, 0);
    return [r, n === here.length ? at - 1 : at];
  });
  return joined.length < apart.length ? joined : apart;
}

/** The words under a title: one row where the sentence fits, in its shorter form if need be (the TUI's `Brief::rows`). */
export function briefRows(b: Brief, w: number): BriefRow[] {
  for (const s of [b.text, b.side]) {
    const row = b.todo === null ? s : `${s} ${b.todo}`;
    if (width(row) <= w) return [[row, width(s)]];
  }
  return sideRows(b, w);
}

/** The turns' labels, each at its slot's first cell: the newest first, then the average of the older turns, then from the left whatever keeps a blank on both sides (the TUI's `label_places`). */
export function labelPlaces(p: Page, turn: number): { at: number; label: string }[] {
  const n = p.slots.length;
  const order = p.slots.map((_, i) => i).sort((a, b) => Number(a !== n - 1) - Number(b !== n - 1) || Number(p.slots[a]?.fold === 0) - Number(p.slots[b]?.fold === 0) || a - b);
  const out: { at: number; label: string }[] = [];
  for (const i of order) {
    const start = i * turn;
    const label = p.slots[i]?.label ?? '';
    const end = start + width(label);
    if (out.every((o) => end < o.at || start > o.at + width(o.label))) out.push({ at: start, label });
  }
  return out.sort((a, b) => a.at - b.at);
}

// ------------------------------------------------------------------ the band

/** The coach's current nudge as the page says it: its urgency, its words, what it saves, what its first button does, its rule. */
export type Band = { cls: string; title: string; saving: string; button: TipButton | null; id: string };

/** The band of a coach object: none without a nudge. Title and button are the Coach page's (#88); from a `cctop` that sends none, the nudge's headline and its first text to put in the prompt box. */
export function bandOf(coach: Coach | null, page: CoachPage | null): Band | null {
  const n = coach?.nudge ?? null;
  if (n === null) return null;
  // The coach words a saving as `≈$1.80/turn` or `~8.16M/turn`; any other text is a sentence of its own.
  const saving = /^[≈~]/.test(n.saving) ? `saves ${n.saving}` : n.saving;
  const tip = page?.tip.rule === n.id ? page.tip : null;
  const text = fillTexts(n)[0] ?? n.fixPrompt;
  const own: TipButton | null = text === null ? null : { label: 'Put the prompt in the box', short: 'Put in the box', kind: 'fill', text };
  return { cls: n.cls, title: tip?.title ?? n.headline, saving, button: tip === null ? own : tip.button, id: n.id };
}

export type PageActions = {
  /** A chart's number, `2: Limits` or `5: Work` pressed: what is behind it. */
  open(id: string): void;
  /** A turn's number pressed: the page's last line says that turn. */
  readout(turn: number): void;
  /** The band's first button: puts its text in an empty prompt box (never sends it), copies a rule, or opens the agents view. */
  press(b: TipButton): void;
  snooze(rule: string): void;
  /** The Coach view, which explains the nudge. */
  why(): void;
};

export type PageInput = {
  el: ChartElements;
  pictures?: Pictures;
  palette?: Palette;
  band: Band | null;
  /** The live workflow run's row, in place of a blank one. */
  strip: Line | null;
  /** The turn whose number was pressed. */
  picked?: number;
  actions?: PageActions;
};

/** Everything a row is drawn from. */
type Draw = { p: Page; l: PageLayout; columns: number; input: PageInput; palette: Palette };

const bold = (text: string): Part => seg(text, { bold: true });

/** `1: Context`, and `rest` in the same press: a Button where the pane can act, its text otherwise. */
function viewParts(d: Draw, hotkey: string, name: string, id: string, rest?: Seg[]): Part[] {
  const actions = d.input.actions;
  if (actions === undefined) return [seg(`${hotkey}: `, { color: ACCENT, bold: true }), bold(name), ...(rest ?? [])];
  return [{ ...bold(name), press: { key: `page-open-${hotkey}`, hotkey, ...(rest === undefined ? {} : { rest }), onPress: () => actions.open(id) } }];
}

const chartView = (d: Draw, c: PageChart, rest?: Seg[]): Part[] => viewParts(d, c.key, c.title, c.id, rest);

/** One row as an element: a Text, or a Box of Texts and Buttons when something on it is pressed. */
function rowEl(d: Draw, parts: Part[], key?: string): RenderElement {
  const { Box, Button, Text } = d.input.el;
  if (parts.every((p) => p.press === undefined)) return textRow(partsWidth(parts) === 0 ? [seg(' ')] : parts, d.input.el, key);
  const out: RenderElement[] = [];
  let run: Line = [];
  const flush = (): void => {
    if (run.length > 0) out.push(textRow(run, d.input.el));
    run = [];
  };
  for (const p of parts) {
    if (p.press === undefined) {
      run.push(p);
      continue;
    }
    flush();
    out.push(
      <Button key={p.press.key} label={p.text} {...(p.press.hotkey === undefined ? {} : { hotkey: p.press.hotkey })} plain onPress={p.press.onPress}>
        {[p, ...(p.press.rest ?? [])].map((s) => (
          <Text color={s.color} dimColor={s.dim} bold={s.bold}>
            {s.text}
          </Text>
        ))}
      </Button>,
    );
  }
  flush();
  return (
    <Box {...(key === undefined ? {} : { key })} flexDirection="row">
      {out}
    </Box>
  );
}

const row = (d: Draw, parts: Placed[], key?: string): RenderElement => rowEl(d, place(d.l.inner, parts), key);
/** A blank row: a Text without a character would take none in Claude Code. */
const blank = (d: Draw): RenderElement => textRow([seg(' ')], d.input.el);
const chart = (d: Draw, id: string): PageChart => d.p.charts.find((c) => c.id === id)!;
const rightAt = (end: number, parts: Part[]): Placed => [Math.max(0, end - partsWidth(parts)), parts];

const levelPart = (b: Brief): Part => seg(LEVEL[b.level].label, { color: LEVEL[b.level].color, bold: true });
const briefParts = ([text, at]: BriefRow): Part[] => {
  const [a, b] = splitCells(text, at);
  return [seg(a), bold(b)];
};

/** A brief's rows from column `x`, the level in front of the first. */
const sentence = (b: Brief, rows: BriefRow[], x: number): Placed[][] => rows.map((r, i) => [...(i === 0 ? ([[x, [levelPart(b)]]] as Placed[]) : []), [x + LEVEL_CELLS, briefParts(r)]]);

/** `1: Context  412k of 1M      about 12 turns left`. */
function titleRow(d: Draw, c: PageChart): RenderElement {
  const used = FIGURE + width(c.figure);
  const aside: Placed[] = c.aside !== '' && used + 2 + width(c.aside) <= d.l.inner ? [rightAt(d.l.inner, [dim(c.aside)])] : [];
  const gap = FIGURE - partsWidth(chartView(d, c));
  return row(d, [[0, chartView(d, c, [seg(' '.repeat(Math.max(0, gap))), seg(c.figure)])], ...aside], c.brief.metricId ?? undefined);
}

const brief = (d: Draw, c: PageChart): RenderElement[] => sentence(c.brief, briefRows(c.brief, Math.max(1, d.l.inner - LEVEL_CELLS)), 0).map((r) => row(d, r));

/** A chart's picture on its rows, the runs left of it and right of it (`after`, by column) beside each. */
function band(d: Draw, c: PageChart, before: Placed[][], after: Placed[][]): RenderElement {
  const { Box } = d.input.el;
  const dims = pageDims(d.p, c, d.columns);
  const start = GUTTER + dims.cols;
  // Drawn where the picture cannot be, and on its first row alone: a second would lie over the rows below.
  const alt = clipChars(`${c.title} ${c.figure}`, dims.cols);
  const pic = pictureEl(pageKey(c.id), dims.cols, dims.rows, alt, { el: d.input.el, pictures: d.input.pictures }, {
    spans: pageSpans(d.p, d.columns),
    scope: slotScope,
    lit: LIT[d.palette],
    ...(d.input.picked === undefined ? {} : { picked: d.input.picked }),
  });
  const side = (rows: Placed[][], x: number, w: number, key: string): RenderElement => (
    <Box key={key} flexDirection="column" width={w} flexShrink={0}>
      {Array.from({ length: dims.rows }, (_, i) => rowEl(d, place(w, (rows[i] ?? []).map(([at, parts]): Placed => [at - x, parts]))))}
    </Box>
  );
  return (
    <Box flexDirection="row" height={dims.rows}>
      {side(before, 0, GUTTER, `page-before-${c.id}`)}
      <Box key={`page-plot-${c.id}`} width={dims.cols} height={dims.rows} flexShrink={0}>
        {pic.el}
      </Box>
      {side(after, start, Math.max(0, d.l.inner - start), `page-after-${c.id}`)}
    </Box>
  );
}

/** The axis' ends left of a chart, and the Watch line's label right of it on the row the renderer draws it. */
function axisSides(d: Draw, c: PageChart): { before: Placed[][]; after: Placed[][] } {
  const { cols, rows } = pageDims(d.p, c, d.columns);
  const last = rows - 1;
  const before: Placed[][] = Array.from({ length: rows }, (_, i) => (last > 0 && (i === 0 || i === last) ? [[0, [dim(i === 0 ? c.top : c.bottom)]]] : []));
  const at = c.limit === null || last === 0 ? -1 : last - Math.min(last, Math.floor((c.limit.y / c.spec.y.to) * rows));
  const after: Placed[][] = Array.from({ length: rows }, (_, i) => (i === at && c.limit !== null ? [[GUTTER + cols, [seg(c.limit.label, { color: PALETTES[d.palette].warn })]]] : []));
  return { before, after };
}

const withWords = (after: Placed[][], said: Placed[][], rows: number): Placed[][] => Array.from({ length: rows }, (_, i) => [...(after[i] ?? []), ...(said[i] ?? [])]);

/** The hover scope a turn's number shares with what the page's last line says of it. */
export const slotScope = (x: number): string => turnScope('page', x);

/**
 * The turn numbers, one keyed Box per slot in the flow: the pointer over one
 * lights the turn in every chart and shows it in the last line, a press keeps
 * both. The newest is
 * bold. `after`: what else stands on the row.
 */
function numbers(d: Draw, after: Placed[] = []): RenderElement {
  const { Box, Button, Text, Raster } = d.input.el;
  const cols = pageDims(d.p, chart(d, 'cache'), d.columns).cols;
  let text = '';
  for (const o of labelPlaces(d.p, d.l.turn)) text += ' '.repeat(Math.max(0, o.at - width(text))) + o.label;
  const chars = [...text.padEnd(cols)];
  // An app frames every Button, wider than the turn's column: there they are words (#82).
  const actions = Raster === undefined ? undefined : d.input.actions;
  const n = d.p.slots.length;
  // The newest turn's label may pass its slot: the last Box takes the rest.
  const cells = d.p.slots.map((s, i) => ({ s, label: chars.slice(i * d.l.turn, i === n - 1 ? undefined : (i + 1) * d.l.turn).join('') }));
  const used = GUTTER + chars.length;
  return (
    <Box flexDirection="row">
      {textRow([seg(' '.repeat(GUTTER))], d.input.el)}
      {cells.map(({ s, label }, i) => {
        const style = i === n - 1 ? { bold: true } : { dimColor: true };
        return (
          <Box key={`page-hover-${s.x}`} width={width(label)} flexShrink={0} {...litBox(slotScope(s.x), LIT[d.palette], s.x === d.input.picked)}>
            {actions === undefined ? (
              <Text wrap="truncate" {...style}>
                {label}
              </Text>
            ) : (
              <Button key={`page-turn-${s.x}`} label={label} plain onPress={() => actions.readout(s.x)}>
                <Text {...style}>{label}</Text>
              </Button>
            )}
          </Box>
        );
      })}
      {n === 0 ? textRow([seg(' '.repeat(cols))], d.input.el) : null}
      {after.length > 0 ? rowEl(d, place(Math.max(0, d.l.inner - used), after.map(([x, parts]): Placed => [x - used, parts]))) : null}
    </Box>
  );
}

/** The marks' key in rows of `w`: each entry in the first row with room (the TUI's `key`). */
function keyRows(d: Draw, w: number, short: boolean): Part[][] {
  const rows: { used: number; parts: Part[] }[] = [];
  for (const k of d.p.key) {
    const said = short ? k.short : k.text;
    const n = 2 + width(said);
    const entry: Part[] = [seg(k.glyph, roleStyle(k.role, d.palette)), dim(` ${said}`)];
    const fits = rows.find((r) => r.used + 2 + n <= w);
    if (fits === undefined) rows.push({ used: n, parts: entry });
    else {
      fits.used += 2 + n;
      fits.parts.push(seg('  '), ...entry);
    }
  }
  return rows.map((r) => r.parts);
}

/** The cache's strip with its share right of it, ending at column `end`. */
function strip(d: Draw, end: number, said: Placed[] = []): RenderElement {
  const c = chart(d, 'cache');
  const actions = d.input.actions;
  // The chart stands between the name and the number: a press each.
  const share: Part = { ...seg(c.figure), ...(actions === undefined ? {} : { press: { key: `page-figure-${c.key}`, onPress: () => actions.open(c.id) } }) };
  return band(d, c, [[[0, chartView(d, c)]]], [[rightAt(end, [share]), ...said]]);
}

/** The tools' rows: name, cells, the calls of the whole session. */
function tools(d: Draw, end: number, said: Placed[][] = []): RenderElement {
  const c = chart(d, 'tools');
  const names = c.rows.map((r): Placed[] => [[0, [bold(clipChars(r.name, GUTTER - 1))]]]);
  const totals = c.rows.map((r): Placed[] => [rightAt(end, [seg(String(r.total))])]);
  return band(d, c, names, withWords(totals, said, Math.max(1, c.rows.length)));
}

/** `Turn 14 (now): $2.33, …`: its head bold, cut to `w`. */
function readoutParts(readout: string, w: number): Part[] {
  const at = readout.indexOf(':');
  const head = at < 0 ? `${readout}:` : readout.slice(0, at + 1);
  return place(w, [[0, [bold(head), seg(at < 0 ? '' : readout.slice(at + 1))]]]);
}

/** The page's word on a turn: the newest, the one pressed, or the one under the pointer over it. */
function turnBox(d: Draw, w: number): RenderElement {
  const { Box, Text } = d.input.el;
  const slots = d.p.slots;
  const shown = slots.find((s) => s.x === d.input.picked) ?? slots.at(-1);
  const base = shown === undefined ? [dim('No turn yet.')] : readoutParts(shown.readout, w);
  return (
    <Box key="page-turn" width={w} height={1} flexShrink={0} position="relative">
      {textRow(base, d.input.el)}
      {slots.map((s) => (
        <Box key={`page-readout-${s.x}`} position="absolute" top={0} left={0} width={w} height={1} display="none" hover={{ scope: slotScope(s.x), display: 'flex' }}>
          <Text wrap="truncate">
            {readoutParts(s.readout, w).map((p) => (
              <Text bold={p.bold === true}>{p.text}</Text>
            ))}
            {' '.repeat(Math.max(0, w - width(s.readout)))}
          </Text>
        </Box>
      ))}
    </Box>
  );
}

/** The limits: quiet, or from Watch on with their level's word and colour. */
const limitsParts = (d: Draw, said: string): Part[] => {
  const level = d.p.limitsLevel;
  return viewParts(d, '2', 'Limits', 'limits', [seg('  '), level === 'good' ? dim(said) : seg(`${LEVEL[level].label} ${said}`, { color: LEVEL[level].color, bold: true })]);
};
const workParts = (d: Draw): Part[] => viewParts(d, '5', 'Work', 'work');

/** `2: Limits  41% of 5 hours, …` and `5: Work`, short where they are too long. */
function limitsRow(d: Draw): RenderElement {
  const work = rightAt(d.l.inner, workParts(d));
  const long = limitsParts(d, d.p.limits);
  const said = partsWidth(long) + 2 <= work[0] ? long : limitsParts(d, d.p.limitsShort);
  // The way to `5` stays; the words before it are cut.
  return row(d, [[0, place(Math.max(0, work[0] - 2), [[0, said]])], work]);
}

function axisChart(d: Draw, id: string): RenderElement {
  const c = chart(d, id);
  const { before, after } = axisSides(d, c);
  return band(d, c, before, after);
}

function narrow(d: Draw): RenderElement[] {
  const c = chart(d, 'tools');
  const total = String(c.rows.reduce((n, r) => n + r.total, 0));
  return [
    ...['context', 'cost'].flatMap((id) => [titleRow(d, chart(d, id)), ...brief(d, chart(d, id)), axisChart(d, id)]),
    numbers(d),
    ...keyRows(d, d.l.inner, false).map((k) => row(d, [[0, k]])),
    strip(d, d.l.inner),
    ...brief(d, chart(d, 'cache')),
    band(d, c, [[[0, chartView(d, c)]]], [[rightAt(d.l.inner, [seg(total)])]]),
    ...brief(d, c),
    turnBox(d, d.l.inner),
    limitsRow(d),
  ];
}

function stackedRows(d: Draw): RenderElement[] {
  const c = chart(d, 'tools');
  return [
    titleRow(d, chart(d, 'context')),
    ...brief(d, chart(d, 'context')),
    axisChart(d, 'context'),
    blank(d),
    titleRow(d, chart(d, 'cost')),
    ...brief(d, chart(d, 'cost')),
    axisChart(d, 'cost'),
    numbers(d),
    ...keyRows(d, d.l.inner, false).map((k) => row(d, [[0, k]])),
    blank(d),
    strip(d, d.l.inner),
    ...brief(d, chart(d, 'cache')),
    blank(d),
    tools(d, d.l.inner),
    row(d, [[0, chartView(d, c)], [GUTTER, [dim(TALLER)]]]),
    ...brief(d, c),
    blank(d),
    turnBox(d, d.l.inner),
    limitsRow(d),
  ];
}

function besideRows(d: Draw): RenderElement[] {
  // The words follow the chart, however few its turns, two cells from the figures between them.
  const end = GUTTER + pageDims(d.p, chart(d, 'cache'), d.columns).cols + RIGHT - 1;
  const x = end + 2;
  const room = d.l.words - LEVEL_CELLS;
  const title = (c: PageChart): Placed[] => [[x, chartView(d, c, [seg('  '), seg(c.figureSide)])]];
  const said = (c: PageChart): Placed[][] => sentence(c.brief, sideRows(c.brief, room), x);
  // `rows` words, the last ones at the bottom.
  const spread = (top: Placed[][], bottom: Placed[][], from: number): Placed[][] => [...top, ...Array.from({ length: Math.max(0, from - top.length) }, (): Placed[] => []), ...bottom];
  const ctx = chart(d, 'context');
  const aside = words(ctx.asideSide, room).map((a): Placed[] => [[x + LEVEL_CELLS, [dim(a)]]]);
  const ctxSides = axisSides(d, ctx);
  const cost = chart(d, 'cost');
  const key = keyRows(d, room, true).map((k): Placed[] => [[x + LEVEL_CELLS, k]]);
  const costWords = spread([title(cost), ...said(cost)], key, 4);
  const costSides = axisSides(d, cost);
  const c = chart(d, 'tools');
  const last: Placed[] = [[x, [...chartView(d, c), seg('  '), dim(TALLER)]]];
  const low = spread([...said(chart(d, 'cache')), ...said(c)], [last], 4);
  const drawn = Math.max(1, c.rows.length);
  const limits = (text: string): Placed => rightAt(d.l.inner, [...limitsParts(d, text), seg('  '), ...workParts(d)]);
  const newest = d.p.slots.at(-1)?.readout ?? 'No turn yet.';
  let right = limits(d.p.limits);
  if (width(newest) + 2 > right[0]) right = limits(d.p.limitsShort);
  const turnWidth = Math.max(0, right[0] - 2);
  const { Box } = d.input.el;
  return [
    band(d, ctx, ctxSides.before, withWords(ctxSides.after, spread([title(ctx), ...said(ctx)], aside, 6 - Math.min(6, aside.length)), 6)),
    blank(d),
    band(d, cost, costSides.before, withWords(costSides.after, costWords, 5)),
    numbers(d, costWords[5] ?? []),
    blank(d),
    strip(d, end, low[0]),
    tools(d, end, low.slice(1)),
    ...low.slice(1 + drawn).map((r) => row(d, r)),
    blank(d),
    <Box flexDirection="row">
      {turnBox(d, turnWidth)}
      {rowEl(d, place(d.l.inner - turnWidth, [[right[0] - turnWidth, right[1]]]))}
    </Box>,
  ];
}

/** The nudge as a band across the page. */
const nudgeBand = (d: Draw, b: Band): RenderElement[] => bandRows({ cls: b.cls, title: b.title, side: b.saving }, d.l.inner, d.l.form !== 'narrow', d.palette, d.input.el);

/** Its buttons: what the tip asks for, snooze it, the Coach view; as many as fit one row. */
function nudgeButtons(d: Draw, b: Band): RenderElement[] {
  const actions = d.input.actions;
  const first = b.button;
  const all: BandButton[] = [];
  if (first !== null) all.push({ id: 'do', label: first.label, short: first.short, press: () => actions?.press(first) });
  all.push({ id: 'snooze', label: 'Snooze', press: () => actions?.snooze(b.id) }, { id: 'why', label: 'Why?', press: () => actions?.why() });
  return buttonRows(all, d.l.inner, d.palette, d.input.el, 'page-band').slice(0, 1);
}

/** The whole page at `columns`: the band and its buttons while the coach has a nudge, then the TUI's rows. The pane's body scrolls. */
export function renderPage(p: Page, columns: number, input: PageInput): RenderElement {
  const { Box } = input.el;
  const l = pageLayout(columns);
  const d: Draw = { p: cutPage(p, columns), l, columns, input, palette: input.palette ?? 'dark' };
  const out: RenderElement[] = [];
  // The strip as Console draws it brings its own margin.
  const run = input.strip === null ? [] : [textRow(fit(input.strip.map((s, i) => (i === 0 ? { ...s, text: s.text.replace(/^ /, '') } : s)), l.inner), input.el, 'workflow_failed')];
  if (input.band !== null) {
    out.push(...nudgeBand(d, input.band));
    if (l.form !== 'narrow') out.push(blank(d));
    out.push(...nudgeButtons(d, input.band));
    out.push(...(run.length > 0 ? run : l.form === 'narrow' ? [] : [blank(d)]));
  } else out.push(...(run.length > 0 ? run : l.form === 'narrow' ? [] : [blank(d)]));
  out.push(...(l.form === 'narrow' ? narrow(d) : l.form === 'stacked' ? stackedRows(d) : besideRows(d)));
  return (
    <Box flexDirection="column" paddingLeft={1}>
      {out}
    </Box>
  );
}
