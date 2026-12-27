// The Coach page in the pane (#88), drawn from `page` of `cctop query coach`:
// what every turn cost as a hill that warms, the tip in a band, why in three
// sentences, its prompt and buttons, one line each for the cache and the
// tests. The twin of src/ui/coach_page.rs, row for row
// (tests/pane/coach-page.test.ts reads its snapshots); the buttons, the line
// under them and the `›` of the tests' row are the pane's alone. Under 60
// columns the chart is one row, up to 99 the words stand below it, from 100
// beside it.
import { characters, splitCells } from '../cells';
import type { RenderElement } from 'claude-code';
import type { Drawn, Palette, PictureJob } from '../charts';
import { bandRows, buttonRows, pressRow, type BandButton } from './band';
import { at, stringAt } from './format';
import { OK, clip, dim, seg, textRow, width, type Line, type Seg } from './frame';
import { PALETTES, drawnOf, pictureEl, roleStyle, specOf, type ChartElements, type ChartSpec, type Pictures } from './overview-charts';

// ------------------------------------------------------------------ the object

export type Run = { text: string; bold: boolean };
type End = { value: string; name: string };
export type TipButton = { label: string; short: string; kind: 'fill' | 'copy_rule' | 'copy_setting' | 'agents'; text: string };
export type Lane = { name: string; marks: { x: number; glyph: string; role: string; word: string }[]; text: string; short: string[]; quiet: number; press: string | null };
export type CoachPage = {
  slots: { x: number; fold: number }[];
  charts: { id: string; title: string; spec: ChartSpec; drawn: Drawn | undefined }[];
  noChart: string | null;
  headline: { art: string[]; label: string[]; line: string } | null;
  ends: [End, End] | null;
  after: { value: string; name: string; words: string[] } | null;
  tip: { rule: string | null; cls: string | null; title: string; side: string; why: Run[]; before: string; prompt: string | null; then: string; button: TipButton | null };
  cache: Lane;
  tests: Lane;
  /** How urgent what stands behind the page is, or null when nothing waits. */
  waiting: 'watch' | 'act' | null;
};

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const strings = (v: unknown): string[] => list(v).filter((s): s is string => typeof s === 'string');
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const waitingOf = (v: unknown): 'watch' | 'act' | null => (v === 'watch' || v === 'act' ? v : null);
/** A field as it came: a blank in it counts. */
const textAt = (v: unknown, key: string): string => {
  const s = at(v, key);
  return typeof s === 'string' ? s : '';
};
const KINDS: readonly string[] = ['fill', 'copy_rule', 'copy_setting', 'agents'];

/** What a press of a tip does, or null for a kind this version does not know. */
export function buttonOf(v: unknown): TipButton | null {
  const kind = stringAt(v, 'kind');
  if (kind === null || !KINDS.includes(kind)) return null;
  return { label: textAt(v, 'label'), short: textAt(v, 'short'), kind: kind as TipButton['kind'], text: textAt(v, 'text') };
}

const laneOf = (v: unknown): Lane => ({
  name: textAt(v, 'name'),
  marks: list(at(v, 'marks')).map((m) => ({ x: num(at(m, 'x')), glyph: textAt(m, 'glyph'), role: textAt(m, 'role'), word: textAt(m, 'word') })),
  text: textAt(v, 'text'),
  short: strings(at(v, 'short')),
  quiet: num(at(v, 'quiet')),
  press: stringAt(v, 'press'),
});

/** The page of a coach answer, or null before one came and from a `cctop` that sends none (before 0.12.0): the cards are drawn then. */
export function coachPageOf(query: unknown): CoachPage | null {
  const page = at(query, 'page');
  const tip = at(page, 'tip');
  if (stringAt(tip, 'title') === null) return null;
  const headline = at(page, 'headline');
  const after = at(page, 'after');
  const [first, last] = list(at(page, 'ends')).map((e): End => ({ value: textAt(e, 'value'), name: textAt(e, 'name') }));
  return {
    slots: list(at(page, 'slots')).map((s) => ({ x: num(at(s, 'x')), fold: num(at(s, 'fold')) })),
    charts: list(at(page, 'charts')).flatMap((c) => {
      const spec = specOf(at(c, 'spec'));
      return spec === null ? [] : [{ id: textAt(c, 'id'), title: textAt(c, 'title'), spec, drawn: drawnOf(at(c, 'drawn')) }];
    }),
    noChart: stringAt(page, 'no_chart'),
    headline: headline === null || typeof headline !== 'object' ? null : { art: strings(at(headline, 'art')), label: strings(at(headline, 'label')), line: textAt(headline, 'line') },
    ends: first === undefined || last === undefined ? null : [first, last],
    after: after === null || typeof after !== 'object' ? null : { value: textAt(after, 'value'), name: textAt(after, 'name'), words: strings(at(after, 'words')) },
    tip: {
      rule: stringAt(tip, 'rule'),
      cls: stringAt(tip, 'class'),
      title: textAt(tip, 'title'),
      side: textAt(tip, 'side'),
      why: list(at(tip, 'why')).map((r) => ({ text: textAt(r, 'text'), bold: at(r, 'bold') === true })),
      before: textAt(tip, 'before'),
      prompt: stringAt(tip, 'prompt'),
      then: textAt(tip, 'then'),
      button: buttonOf(at(tip, 'button')),
    },
    cache: laneOf(at(page, 'cache')),
    tests: laneOf(at(page, 'tests')),
    waiting: waitingOf(at(page, 'waiting')),
  };
}

// ---------------------------------------------------------------- the geometry

/** Right of the hill with a tip to start fresh: a gap of 4, then 14 cells for the block after `/clear` and its words. */
const AFTER = 18;
/** Where the block starts in them, and how wide it is. */
const BLOCK = { at: 9, cols: 6 };
/** Where the words above it and its name start. */
const AFTER_WORDS = 4;
/** The widest column of a turn. */
const WIDEST = 8;
/** `Cache ` and `Tests `. */
const NAME = 6;
/** Between the large number and the words beside it, and the row of the chart those start on. */
const LABEL_GAP = 3;
const LABEL_ROW = 2;
/** Between the chart and the words beside it. */
const BESIDE_GAP = 3;

/** `left`: the cells of the chart, the cache and the tests; `words`: those of the band, the sentences and the prompt; `rows`: the chart's; `base`: the least cells of a turn. */
export type CoachLayout = { form: 'narrow' | 'stacked' | 'beside'; inner: number; left: number; words: number; rows: number; base: number; slots: number; after: boolean };

/** The TUI's `layout`. */
export function coachLayout(columns: number, hasAfter: boolean): CoachLayout {
  const inner = Math.max(1, columns - 2);
  const form = columns < 60 ? 'narrow' : columns < 100 ? 'stacked' : 'beside';
  const words = form === 'beside' ? Math.min(60, 48 + Math.floor(Math.max(0, inner - 103) / 4)) : inner;
  const left = form === 'beside' ? inner - words - BESIDE_GAP : inner;
  const [rows, base] = form === 'narrow' ? [1, 2] : [9, 3];
  // On fewer cells the third sentence says it alone.
  const after = hasAfter && inner >= 40;
  return { form, inner, left, words, rows, base, slots: Math.max(1, Math.floor((left - (after ? AFTER : 0)) / base)), after };
}

/** Everything the rows are drawn from. */
type Geo = { p: CoachPage; l: CoachLayout; shown: CoachPage['slots']; turn: number };

function geoOf(p: CoachPage, columns: number): Geo {
  const l = coachLayout(columns, p.after !== null);
  const shown = p.slots.slice(-l.slots);
  const room = l.left - (l.after ? AFTER : 0);
  return { p, l, shown, turn: Math.min(WIDEST, Math.max(l.base, Math.floor(room / Math.max(1, shown.length)))) };
}

const hillCols = (g: Geo): number => Math.max(1, g.shown.length) * g.turn;

/** The picture key of a chart of the page. */
export const coachKey = (id: string): string => `coach-${id}`;

/** The pictures the page draws at `columns`, each with `cctop`'s own drawing of it when there is one: the answer's (a snooze's is newer than the engine's), else the engine's. The TUI's `dims`, src/pane_draw.rs `coach_boxes`. */
export function coachJobs(p: CoachPage, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[] {
  const g = geoOf(p, columns);
  return p.charts
    .filter((c) => c.id !== 'after' || g.l.after)
    .map((c) => {
      const native = c.drawn ?? engine?.get(coachKey(c.id));
      return { key: coachKey(c.id), spec: c.spec, cols: c.id === 'after' ? BLOCK.cols : hillCols(g), rows: g.l.rows, cells: g.l.form === 'narrow', ...(native ? { native } : {}) };
    });
}

type Points = { x: number; y: number }[];

/** The rows a value fills in a chart of `rows`, as the renderer counts them. */
function filled(p: CoachPage, id: string, x: number, rows: number): number {
  const spec = p.charts.find((c) => c.id === id)?.spec;
  if (spec === undefined) return 0;
  const points = spec.series.flatMap((s) => list(at(s, 'points')) as Points);
  const y = Math.max(0, ...points.filter((q) => q.x === x).map((q) => q.y));
  if (y <= 0 || spec.y.to <= 0) return 0;
  return Math.min(rows, Math.ceil(Math.max(1, Math.round((y / spec.y.to) * rows * 8)) / 8));
}

/** Whether no bar reaches into the large number or the words beside it. */
function numberFits(g: Geo): boolean {
  const { p, l, shown, turn } = g;
  const large = p.headline;
  if (large === null || l.rows < large.art.length) return false;
  return large.art.every((art, row) => {
    const label = large.label[row - LABEL_ROW];
    const to = width(art) + (label === undefined ? 0 : LABEL_GAP + width(label) + 1);
    return to <= shown.length * turn && shown.every((s, i) => i * turn >= to || l.rows - filled(p, 'cost', s.x, l.rows) > row);
  });
}

/** The words above the block after `/clear` and the row they start on (the TUI's `after_words`). */
function afterWords(g: Geo): { from: number; words: string[] } {
  const { p, l } = g;
  if (p.after === null || l.rows < 2) return { from: 0, words: [] };
  const free = l.rows - filled(p, 'after', 1, l.rows);
  if (free === 0) return { from: 0, words: [] };
  if (free < 3) return { from: 0, words: p.after.words.slice(1, 2) };
  return { from: Math.min(3, Math.max(0, free - 4)), words: p.after.words };
}

/** Runs broken at blanks into rows of at most `w` cells, at most `most` rows, the last one cut with `…` when there is more (the TUI's `wrap`). */
export function wrap(runs: Run[], w: number, most = Infinity): Run[][] {
  type Cell = [string, boolean];
  const words: Cell[][] = [[]];
  for (const r of runs) {
    for (const c of characters(r.text)) {
      if (c === ' ') words.push([]);
      else words.at(-1)?.push([c, r.bold]);
    }
  }
  const cells = (row: Cell[]): number => row.reduce((n, [c]) => n + width(c), 0);
  // What stays before a `…` in the last cell.
  const cutRow = (row: Cell[]): Cell[] => {
    const kept = [...row];
    while (kept.length > 0 && cells(kept) > w - 1) kept.pop();
    return [...kept, ['…', false]];
  };
  const rows: Cell[][] = [];
  for (const whole of words.filter((x) => x.length > 0)) {
    const word: Cell[] = cells(whole) > w ? cutRow(whole) : whole;
    const row = rows.at(-1);
    if (row !== undefined && cells(row) + 1 + cells(word) <= w) row.push([' ', row.at(-1)?.[1] === true && word[0]?.[1] === true], ...word);
    else rows.push([...word]);
  }
  const cut = rows.slice(0, most);
  if (rows.length > most) cut[most - 1] = cutRow(cut[most - 1] ?? []);
  return cut.map((row) => {
    const out: Run[] = [];
    for (const [c, bold] of row) {
      const last = out.at(-1);
      if (last !== undefined && last.bold === bold) last.text += c;
      else out.push({ text: c, bold });
    }
    return out;
  });
}

/** The most rows of the sentences, and of all the words under the band: the button stands on row 27 of a pane 62 columns wide. */
const mostRows = (form: CoachLayout['form'], hasPrompt: boolean): [number, number] => (form === 'narrow' ? [Infinity, Infinity] : form === 'beside' ? [6, 11] : hasPrompt ? [4, 7] : [5, 7]);

const whyRows = (g: Geo): Run[][] => wrap(g.p.tip.why, g.l.words, mostRows(g.l.form, g.p.tip.prompt !== null)[0]);

/** The step before the prompt, its rows, the step after it. */
function promptRows(g: Geo): { text: string; step: boolean }[] {
  const { prompt, before, then } = g.p.tip;
  if (prompt === null) return [];
  const w = Math.max(1, g.l.words - 2);
  const rows = (text: string, step: boolean, most?: number) => wrap([{ text, bold: false }], w, most).map((r) => ({ text: r.map((x) => x.text).join(''), step }));
  const [a, z] = [rows(before, true), rows(then, true)];
  const used = whyRows(g).length + a.length + z.length;
  return [...a, ...rows(prompt, false, Math.min(4, Math.max(1, mostRows(g.l.form, true)[1] - used))), ...z];
}

type Tone = 'quiet' | 'dots' | 'plain' | { role: string };
type LaneRun = [string, Tone];

/** A line of the session in `w` cells (the TUI's `lane`): its name, dots, the marks under their turns, and its words right of the last mark; left of it where they do not fit, then the shorter ones the same way, then cut. */
function lane(l: Lane, g: Geo, w: number): LaneRun[] {
  // The middle of its turn, or before the row's last two cells where the turn begins there.
  const cellOf = (x: number): number => {
    const from = g.shown.findIndex((s) => s.x === x) * g.turn;
    return from < 0 ? Infinity : Math.max(NAME, Math.min(from + Math.floor(g.turn / 2), Math.max(from, w - 1)));
  };
  let marks = l.marks.map((m) => ({ ...m, at: cellOf(m.x) })).filter((m) => m.at <= w);
  const last = marks.at(-1)?.at;
  // A mark that would touch the last one leaves it alone.
  if (last !== undefined) marks = [...marks.slice(0, -1).filter((m) => m.at + 2 <= last), ...marks.slice(-1)];
  const right = last === undefined ? NAME : last + 2;
  const left = last === undefined ? 0 : last - 1;
  const fits = (s: string): { said: string; isRight: boolean } | null => (right + width(s) <= w ? { said: s, isRight: true } : NAME + width(s) <= left ? { said: s, isRight: false } : null);
  const rooms = [Math.max(0, w - right), Math.max(0, left - NAME)] as const;
  const fit = [l.text, ...l.short].map(fits).find((x) => x !== null);
  const { said, isRight } = fit ?? { said: clip(l.short.at(-1) ?? l.text, Math.max(...rooms)), isRight: rooms[0] >= rooms[1] };
  const words: LaneRun[] = [
    [splitCells(said, l.quiet)[0], 'quiet'],
    [splitCells(said, l.quiet)[1], 'plain'],
  ];
  const pieces: [number, LaneRun[]][] = [];
  if (!isRight) {
    // The words end before the mark they are about; one before it goes.
    marks = marks.slice(-1);
    pieces.push([left - width(said), words]);
  }
  let free = NAME;
  for (const m of marks) {
    const lead = width(m.word) + 1;
    const hasWord = m.word !== '' && free + lead <= m.at;
    pieces.push([hasWord ? m.at - lead : m.at, [...(hasWord ? ([[`${m.word} `, 'plain']] as LaneRun[]) : []), [m.glyph, { role: m.role }]]]);
    free = m.at + 1;
  }
  if (isRight) pieces.push([Math.min(right, w), words]);
  const out: LaneRun[] = [[l.name, 'quiet']];
  let used = width(l.name);
  pieces.forEach(([x, runs], i) => {
    const gap = Math.max(0, x - used);
    // Dots only from the name to the first piece.
    if (i === 0 && gap > 2) out.push([' ', 'plain'], ['┈'.repeat(gap - 2), 'dots'], [' ', 'plain']);
    else out.push([' '.repeat(gap), 'plain']);
    used += gap;
    for (const run of runs) {
      used += width(run[0]);
      out.push(run);
    }
  });
  return out.filter(([text]) => text !== '');
}

// -------------------------------------------------------------------- the rows

export type CoachPageActions = {
  /** The tip's one action: fills an empty prompt box (never sends), copies a rule, or opens the agents view. */
  press(b: TipButton): void;
  /** Puts `text` in an empty prompt box; never sends it. */
  fill(text: string): void;
  snooze(rule: string): void;
  /** The whole advice, what is next and the lights, the limits among them. */
  why(): void;
};

export type CoachPageInput = {
  el: ChartElements;
  pictures?: Pictures;
  palette?: Palette;
  /** The text the coach last put in the prompt box. */
  filled?: string | null;
  /** The rows the page has, where the pane knows: with fewer than it takes the blank ones go, then the band's edges. */
  height?: number;
  actions?: CoachPageActions;
};

/** A row (or a chart of `rows`), and whether the page can do without it. */
type Item = { el: RenderElement; rows: number; spare?: 'blank' | 'edge' };

export const FILLED = '✓ In your prompt box, not sent.';
/** What `Why?` says without a tip: what is behind the page. */
export const MORE = 'Limits and later tips';
/** After it when something waits there: the lights' own marks and colours. */
const WAITING = { watch: { glyph: '◐', role: 'warn' }, act: { glyph: '●', role: 'crit' } } as const;

const boldRun = (text: string): Seg => seg(text, { bold: true });

/** The chart block: the hill with the number over it, the block after `/clear` with its words, and what stands under both. */
function chartItems(g: Geo, input: CoachPageInput): Item[] {
  const { p, l } = g;
  const { Box, Text } = input.el;
  const row = (line: Line, key?: string): Item => ({ el: textRow(line.length === 0 ? [seg(' ')] : line, input.el, key), rows: 1 });
  if (p.noChart !== null) return [row([dim(p.noChart)])];
  const cols = hillCols(g);
  const picture = (id: string, w: number): RenderElement => pictureEl(coachKey(id), w, l.rows, clip(p.charts.find((c) => c.id === id)?.title ?? '', w), { el: input.el, pictures: input.pictures }).el;
  /** Text over blank cells of a chart: it paints only its own. */
  const over = (key: string, left: number, top: number, cells: number, lines: RenderElement[]): RenderElement => (
    <Box key={key} position="absolute" left={left} top={top} width={cells} height={lines.length} flexDirection="column">
      {lines}
    </Box>
  );
  const said = (key: string, left: number, top: number, lines: Seg[]): RenderElement => over(key, left, top, Math.max(...lines.map((s) => width(s.text))), lines.map((s) => textRow([s], input.el)));
  // The number's cells painted to their edges, as a chart's full cell is.
  const fg = PALETTES[input.palette ?? 'dark'].fg;
  const pixels = (art: string): RenderElement => (
    <Box>
      <Text wrap="truncate">
        {(art.match(/ +|[^ ]+/g) ?? [' ']).map((run) => (run.startsWith(' ') ? run : <Text color={fg} backgroundColor={fg}>{run}</Text>))}
      </Text>
    </Box>
  );
  const large = input.el.Raster !== undefined && numberFits(g) ? p.headline : null;
  const words = l.after ? afterWords(g) : { from: 0, words: [] };
  const chart = (
    <Box key="coach-chart" flexDirection="row" height={l.rows}>
      <Box key="coach-plot" width={cols} height={l.rows} flexShrink={0} position="relative">
        {picture('cost', cols)}
        {large === null ? null : over('coach-number', 0, 0, width(large.art[0] ?? ''), large.art.map(pixels))}
        {large === null ? null : said('coach-number-of', width(large.art[0] ?? '') + LABEL_GAP, LABEL_ROW, large.label.map((x) => seg(x)))}
      </Box>
      {l.after ? (
        <Box key="coach-after" width={AFTER} height={l.rows} flexShrink={0} position="relative" flexDirection="row">
          <Box width={BLOCK.at} height={l.rows} flexShrink={0} />
          {picture('after', BLOCK.cols)}
          {words.words.length === 0 ? null : said('coach-after-words', AFTER_WORDS, words.from, words.words.map((x, i) => (words.words.length === 1 || i === 1 ? boldRun(x) : dim(x))))}
        </Box>
      ) : null}
    </Box>
  );
  const values: Line = [];
  const names: Line = [];
  if (p.ends !== null) {
    const [a, z] = p.ends;
    if (g.shown.length > 1) {
      values.push(seg(a.value), seg(' '.repeat(Math.max(1, cols - width(a.value) - width(z.value)))), boldRun(z.value));
      names.push(dim(a.name), seg(' '.repeat(Math.max(1, cols - width(a.name) - width(z.name)))), dim(z.name));
    } else {
      values.push(boldRun(z.value), seg(' '.repeat(Math.max(0, cols - width(z.value)))));
      names.push(dim(z.name), seg(' '.repeat(Math.max(0, cols - width(z.name)))));
    }
  }
  if (p.after !== null && l.after) {
    values.push(seg(' '.repeat(BLOCK.at)), boldRun(p.after.value));
    names.push(seg(' '.repeat(AFTER_WORDS)), dim(p.after.name));
  }
  return [{ el: chart, rows: l.rows }, row(values, l.after ? 'cost_after_clear' : undefined), row(names)];
}

/** The cache's and the tests' lines. While edits are untested the tests' whole row is a press and ends with `›`. */
function laneItems(g: Geo, input: CoachPageInput): Item[] {
  const { Box } = input.el;
  const palette = input.palette ?? 'dark';
  const w = Math.max(1, g.l.left - 2);
  const segOf = ([text, tone]: LaneRun): Seg => {
    if (tone === 'quiet') return dim(text);
    if (tone === 'dots') return seg(text, { color: PALETTES[palette].track });
    if (tone === 'plain') return seg(text);
    return seg(text, { ...roleStyle(tone.role, palette), bold: true });
  };
  return [g.p.cache, g.p.tests].map((l, i) => {
    const key = i === 0 ? 'coach_cache' : 'coach_rework';
    const line = lane(l, g, w).map(segOf);
    const press = l.press;
    const actions = input.actions;
    if (press === null || actions === undefined) return { el: textRow(line, input.el, key), rows: 1 };
    return {
      el: (
        <Box key={key} flexDirection="row">
          {pressRow(line, g.l.left, palette, input.el, 'coach-page-tests', () => actions.fill(press))}
        </Box>
      ),
      rows: 1,
    };
  });
}

/** The band, the sentences, the prompt, the buttons and what a press of one did. */
function tipItems(g: Geo, input: CoachPageInput): Item[] {
  const { l } = g;
  const t = g.p.tip;
  const palette = input.palette ?? 'dark';
  const actions = input.actions;
  const tall = l.form !== 'narrow';
  const row = (line: Line): Item => ({ el: textRow(line, input.el), rows: 1 });
  const blank: Item[] = tall ? [{ ...row([seg(' ')]), spare: 'blank' }] : [];
  const band = bandRows({ cls: t.cls, title: t.title, side: t.side }, l.words, tall, palette, input.el);
  const out: Item[] = band.map((el, i) => ({ el, rows: 1, ...(tall && i !== 1 ? { spare: 'edge' as const } : {}) }));
  out.push(...whyRows(g).map((r) => row(r.map((x) => seg(x.text, x.bold ? { bold: true } : {})))));
  const prompt = promptRows(g);
  if (prompt.length > 0) out.push(...blank);
  for (const x of prompt) out.push(row([seg('▎', { color: PALETTES[palette].accent }), seg(' '), x.step ? dim(x.text) : seg(x.text)]));
  out.push(...blank);
  const buttons: BandButton[] = [];
  const b = t.button;
  const rule = t.rule;
  if (b !== null) buttons.push({ id: 'do', label: b.label, short: b.short, press: () => actions?.press(b) });
  if (rule !== null) buttons.push({ id: 'snooze', label: 'Snooze', press: () => actions?.snooze(rule) });
  const mark = rule === null && g.p.waiting !== null ? { mark: WAITING[g.p.waiting] } : {};
  buttons.push({ id: 'why', label: rule === null ? MORE : 'Why?', ...mark, press: () => actions?.why() });
  out.push(...buttonRows(buttons, l.words, palette, input.el, 'coach-page').map((el) => ({ el, rows: 1 })));
  const filled = input.filled ?? null;
  const isOurs = filled !== null && (filled === g.p.tests.press || (b?.kind === 'fill' && b.text === filled));
  if (isOurs) out.push(row([seg(clip(FILLED, l.words), { color: OK })]));
  else out.push(...blank);
  return out;
}

const rowsOf = (items: Item[]): number => items.reduce((n, x) => n + x.rows, 0);

/** `items` for `height` rows: the blank ones go from the top, then both edges of the band (the TUI's `page_rows_in`). */
function spared(items: Item[], height: number | undefined): Item[] {
  let over = height === undefined ? 0 : rowsOf(items) - height;
  const left = items.filter((x) => {
    if (over <= 0 || x.spare !== 'blank') return true;
    over -= 1;
    return false;
  });
  return over > 0 ? left.filter((x) => x.spare !== 'edge') : left;
}

/** The whole page at `columns`; the pane's body scrolls. */
export function renderCoachPage(p: CoachPage, columns: number, input: CoachPageInput): RenderElement {
  const { Box } = input.el;
  const g = geoOf(p, columns);
  const { l } = g;
  // An app has type sizes, and its face may lack the blocks of the large number (#82).
  const isApp = input.el.Raster === undefined;
  const line = p.headline !== null && (isApp || !numberFits(g)) ? p.headline.line : null;
  const { Text } = input.el;
  const first: Item[] = line !== null && isApp ? [{ el: <Text size="title" weight="bold">{line}</Text>, rows: 1 }] : line !== null ? [{ el: textRow([boldRun(clip(line, l.left))], input.el), rows: 1 }] : l.form === 'narrow' ? [] : [{ el: textRow([seg(' ')], input.el), rows: 1, spare: 'blank' }];
  const blank = (): Item => ({ el: textRow([seg(' ')], input.el), rows: 1, spare: 'blank' });
  const chart = [...first, ...chartItems(g, input)];
  const lanes = laneItems(g, input);
  const tip = tipItems(g, input);
  if (l.form !== 'beside') {
    const all = spared([...chart, ...(l.form === 'stacked' ? [blank()] : []), ...tip, ...lanes], input.height);
    return (
      <Box flexDirection="column" paddingLeft={1}>
        {all.map((x) => x.el)}
      </Box>
    );
  }
  const column = (key: string, w: number, items: Item[]): RenderElement => (
    <Box key={key} flexDirection="column" width={w} flexShrink={0}>
      {items.map((x) => x.el)}
    </Box>
  );
  return (
    <Box flexDirection="row" paddingLeft={1}>
      {column('coach-left', l.left, [...chart, blank(), ...lanes])}
      <Box width={BESIDE_GAP} flexShrink={0} />
      {column('coach-right', l.words, [blank(), ...tip])}
    </Box>
  );
}
