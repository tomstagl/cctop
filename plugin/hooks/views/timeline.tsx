// Bars over turns, and lines from a turn down to what happened in it: the part
// the Tools page (#89) shares with the pages of the agents and the events. It
// knows none of them. A turn has a slot of four cells, a bar of three and a
// gap. In a session longer than the slots the first one is the grey average of
// all older turns, or several turns share each bar: the page's choice. The twin
// of src/ui/timeline.rs, row for row; what lights under the pointer (`litRow`,
// #80) is the pane's alone.
import { characters, splitCells } from '../cells';
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { fileName } from './files-page';
import { clip, dim, textRow, width, type Line, type Seg } from './frame';
import type { ViewElements } from './overview';
import { LIT, PALETTES, litBox, turnScope } from './overview-charts';

/** The cells of a turn, and of its bar. */
const SLOT = 4;
const BAR = 3;
/** Between a note's own mark and its name. */
const MARK = 2;
/** The most notes a chart has lines for. */
const NOTES = 3;

/** `rest`: what is there without being worth a word; `strong`: what the notes are about; `older`: the average of the older turns; `plain`: what is there beside the news, where the news has two colours; `failed`: what failed; `solved`, `open`: a call that failed and was made good, and one that is still open, on top of a bar in whole rows; the open one is hatched in colours too. */
export type Paint = 'rest' | 'strong' | 'older' | 'plain' | 'failed' | 'solved' | 'open';
/** A part of a bar, from the bottom up. */
export type Part = { value: number; paint: Paint };
/** `isMono`: no colours (`NO_COLOR`). */
export type Look = { palette: Palette; isMono: boolean };

const COLOURS = { rest: 'sand', strong: 'strong', older: 'dim', plain: 'plain', failed: 'crit', solved: 'strong', open: 'crit' } as const;
export const paintColor = (p: Paint, palette: Palette): string => PALETTES[palette][COLOURS[p]];

/** The character a part is drawn with where a cell is all of one: without colours it tells the parts apart; what is still open is always hatched. */
export const fill = (p: Paint, isMono: boolean): string => (p === 'open' ? '▚' : !isMono || p === 'strong' || p === 'solved' ? '█' : p === 'failed' ? '▚' : '▒');

/** `older`: how many of the oldest turns share the first slot; `per`: how many share each, 1 where it is left out. */
export type Scale = { slots: number; older: number; per?: number };

/** `turns` turns in `w` cells where several share a bar in a long session. */
export function shared(turns: number, w: number): Scale {
  const per = Math.max(1, Math.ceil(turns / Math.max(1, Math.floor((w + 1) / SLOT))));
  return { slots: Math.ceil(turns / per), older: 0, per };
}

/** The older ones averaged in a long session. */
export function scale(turns: number, w: number): Scale {
  const most = Math.max(1, Math.floor((w + 1) / SLOT));
  return turns <= most ? { slots: turns, older: 0 } : { slots: most, older: turns - (most - 1) };
}

/** How many turns share a bar. */
export const perOf = (s: Scale): number => s.per ?? 1;
/** The slot of turn `n`, counted from 1. */
const slotOf = (s: Scale, n: number): number => (s.older === 0 ? Math.floor((Math.max(1, n) - 1) / perOf(s)) : Math.max(0, n - s.older));
/** Under the middle of turn `n`'s bar. */
const lineAt = (s: Scale, n: number): number => slotOf(s, n) * SLOT + Math.floor(BAR / 2);
/** What stands under slot `i`: its turn, `‹47` for 47 older ones, the first of those that share it. */
const labelOf = (s: Scale, i: number): string => (s.older === 0 ? String(i * perOf(s) + 1) : i === 0 ? `‹${s.older}` : String(s.older + i));

// ------------------------------------------------------------------- the cells

type Style = Omit<Seg, 'text'>;
/** `ch` is empty in the second cell of a double-width character. */
type Cell = { ch: string; style: Style };
const PLAIN: Style = {};

/** Rows written cell by cell (the TUI's `Block`); what does not fit is cut. */
class Cells {
  readonly rows: Cell[][] = [];
  constructor(readonly w: number) {}
  row(): number {
    this.rows.push(Array.from({ length: this.w }, () => ({ ch: ' ', style: PLAIN })));
    return this.rows.length - 1;
  }
  put(row: number, x: number, text: string, style: Style): void {
    let at = x;
    for (const ch of characters(text)) {
      const n = width(ch);
      // A double-width character goes whole or not at all.
      if (n > 0 && at >= 0 && at + n <= this.w) {
        this.free(row, at);
        this.free(row, at + n - 1);
        for (let i = 0; i < n; i++) this.rows[row]![at + i] = { ch: i === 0 ? ch : '', style };
      }
      at += n;
    }
  }
  /** Blanks the double-width character that has a half at `at`, before another is written there. */
  private free(row: number, at: number): void {
    const cells = this.rows[row]!;
    let [from, end] = [at, at + 1];
    while (from > 0 && cells[from]!.ch === '') from--;
    while (end < cells.length && cells[end]!.ch === '') end++;
    if (end - from > 1) for (let i = from; i < end; i++) cells[i] = { ...cells[i]!, ch: ' ' };
  }
  /** Runs of one style as one text; the blank cells at a row's end are nothing to write. */
  lines(): Line[] {
    return this.rows.map((row) => {
      const out: Line = [];
      let last: Style | null = null;
      for (const c of row) {
        const at = out.at(-1);
        const isSame = last !== null && (['color', 'bg', 'dim', 'bold'] as const).every((k) => last?.[k] === c.style[k]);
        if (at !== undefined && isSame) at.text += c.ch;
        else out.push({ ...c.style, text: c.ch });
        last = c.style;
      }
      const end = out.at(-1);
      if (end !== undefined && last === PLAIN && end.text.trim() === '') out.pop();
      return out.length === 0 ? [{ text: ' ' }] : out;
    });
  }
}

// -------------------------------------------------------------------- the bars

const sum = (parts: Part[]): number => parts.reduce((n, p) => n + p.value, 0);

/** The parts of the turns that share a bar: one of each paint, what failed on top. */
function summed(turns: Part[][]): Part[] {
  const out: Part[] = [];
  for (const p of turns.flat()) {
    const same = out.find((o) => o.paint === p.paint);
    if (same === undefined) out.push({ ...p });
    else same.value += p.value;
  }
  const rank = (p: Part): number => (p.paint === 'open' ? 2 : p.paint === 'solved' ? 1 : 0);
  return out.sort((a, b) => rank(a) - rank(b));
}

/** The parts of every slot: the average has one, over all the older turns. */
function stacked(turns: Part[][], s: Scale): Part[][] {
  const per = perOf(s);
  if (per > 1) return Array.from({ length: s.slots }, (_, i) => summed(turns.slice(i * per, (i + 1) * per)));
  const old = turns.slice(0, s.older);
  const mean: Part[][] = old.length === 0 ? [] : [[{ value: old.reduce((n, p) => n + sum(p), 0) / old.length, paint: 'older' }]];
  return [...mean, ...turns.slice(s.older)];
}

/** The height of `value` in eighths of a row; what is there is seen. */
const eighths = (value: number, largest: number, rows: number): number => (value > 0 && largest > 0 ? Math.min(rows * 8, Math.max(1, Math.round((value / largest) * rows * 8))) : 0);

/** `n` eighths of a cell from below. */
const eighth = (n: number): string => [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][Math.min(8, n)]!;

/** A failed part on top of another takes whole rows, whatever its share, and the ones below give way: the bar does not grow for it. In a bar of one row the open part has it all. */
function raised(tops: { top: number; paint: Paint }[]): void {
  for (let i = tops.length - 1; i > 0; i--) {
    const { top, paint } = tops[i]!;
    if (paint !== 'solved' && paint !== 'open') continue;
    const below = tops[i - 1]!;
    below.top = Math.min(below.top, Math.floor(Math.max(0, top - 1) / 8) * 8);
  }
}

/** One cell of a bar whose parts end at `tops` (in eighths, from below). */
function cellOf(tops: { top: number; paint: Paint }[], row: number, look: Look): Cell | null {
  const from = row * 8;
  // Whole rows where there are no colours.
  const up = (e: number): number => (look.isMono ? Math.ceil(e / 8) * 8 : e);
  const here: { n: number; paint: Paint }[] = [];
  let below = 0;
  for (const { top, paint } of tops) {
    const n = Math.min(up(top), from + 8) - Math.max(up(below), from);
    if (n > 0) here.push({ n, paint });
    below = top;
  }
  const [low, high] = here;
  if (low === undefined) return null;
  const color = (p: Paint): Style => (look.isMono ? PLAIN : { color: paintColor(p, look.palette) });
  const filled = here.reduce((n, h) => n + h.n, 0);
  if (filled === 8 && high === undefined) return { ch: fill(low.paint, look.isMono), style: color(low.paint) };
  if (filled === 8 && high !== undefined && here.length === 2) return { ch: eighth(low.n), style: { ...color(low.paint), bg: paintColor(high.paint, look.palette) } };
  // One cell has two colours at most: the largest part has it.
  const most = here.reduce((a, b) => (b.n > a.n ? b : a));
  return { ch: eighth(filled), style: color(most.paint) };
}

/** `rows` rows of bars and the one of their turns; those in `bold` stand out (the TUI's `bars`). */
export function barRows(turns: Part[][], bold: number[], w: number, rows: number, look: Look, s: Scale = scale(turns.length, w)): Line[] {
  const c = new Cells(w);
  const stacks = stacked(turns, s);
  const largest = Math.max(0, ...stacks.map(sum));
  for (let i = 0; i <= rows; i++) c.row();
  stacks.forEach((parts, i) => {
    const height = eighths(sum(parts), largest, rows);
    // Only a whole cell can be hatched.
    const total = parts.at(-1)?.paint === 'open' ? Math.ceil(height / 8) * 8 : height;
    let below = 0;
    const tops = parts.map((p, n) => {
      below += p.value;
      return { top: n === parts.length - 1 ? total : Math.min(total, eighths(below, largest, rows)), paint: p.paint };
    });
    raised(tops);
    for (let row = 0; row < rows; row++) {
      const cell = cellOf(tops, row, look);
      if (cell !== null) c.put(rows - 1 - row, i * SLOT, cell.ch.repeat(BAR), cell.style);
    }
  });
  const isBold = (i: number): boolean => bold.some((n) => slotOf(s, n) === i);
  // The newest turn has its number, then the average and the bold ones, then from the left whatever keeps a blank on both sides.
  const rank = (i: number): number => (i === s.slots - 1 ? 0 : s.older > 0 && i === 0 ? 1 : isBold(i) ? 2 : 3);
  const order = Array.from({ length: s.slots }, (_, i) => i).sort((a, b) => rank(a) - rank(b) || a - b);
  const placed: [number, number][] = [];
  for (const i of order) {
    const label = labelOf(s, i);
    const n = width(label);
    const isFree = (x: number): boolean => x + n <= w && !placed.some(([a, end]) => x <= end && a <= x + n);
    const middle = i * SLOT + (n < 2 ? 1 : 0);
    // A bold one moves a cell rather than go: its note names no turn.
    const at = middle + (isBold(i) && !isFree(middle) ? 1 : 0);
    if (!isFree(at)) continue;
    placed.push([at, at + n]);
    c.put(rows, at, label, isBold(i) ? { bold: true } : { dim: true });
  }
  return c.lines();
}

// ----------------------------------------------------------------- the caption

/** What a colour means, long and short. */
export type CaptionKey = { paint: Paint; words: [string, string] };

/** What the bars are (`said`, long and short) and what their colours mean, for the parts that are drawn: the first form that leaves all in one row, else the keys have rows of their own (the TUI's `caption`). */
export function captionRows(said: [string, string], keys: CaptionKey[], w: number, look: Look): Line[] {
  // A blank, `██` and a blank before the words of each.
  const need = (k: 0 | 1): number => keys.reduce((n, x) => n + 4 + width(x.words[k]), 0);
  const drawn = (some: CaptionKey[], k: 0 | 1): Line =>
    some.flatMap((x, i): Line => [
      ...(i > 0 ? [dim(' ')] : []),
      { text: fill(x.paint, look.isMono).repeat(2), ...(look.isMono ? {} : { color: paintColor(x.paint, look.palette) }) },
      dim(` ${x.words[k]}`),
    ]);
  const both = [0, 1] as const;
  for (const s of both) {
    for (const k of both) if (width(said[s]) + need(k) <= w) return [keys.length === 0 ? [dim(said[s])] : [dim(`${said[s]} `), ...drawn(keys, k)]];
  }
  const fits = dim(clip(said.find((x) => width(x) <= w) ?? said[1], w));
  // The first has no blank before it.
  const k = both.find((x) => need(x) <= w + 1);
  return [[fits], ...(k === undefined ? keys.map((x) => drawn([x], 1)) : [drawn(keys, k)])];
}

// ------------------------------------------------------------------- the notes

/** What happened in a turn: its name, longest first; what stands under it, longest first (a leading `≈` hangs in the cell before); its mark; the colour of its line, none for a grey one. */
export type Note = { turn: number; names: string[]; said: string[]; mark: { glyph: string; style: Style }; line?: string };

/** Where a note's text goes, and the cells free there for its name and for what stands under it. */
type Place = { note: number; at: number; isLeft: boolean; name: number; said: number };

/** The four places a note can have next: the leftmost beside its line on the left or on the right, the rightmost on the right or on the left. */
function places(lines: number[], w: number): Place[] {
  const place = (note: number, isLeft: boolean): Place => {
    const x = lines[note]!;
    const before = Math.max(-Infinity, ...lines.filter((l) => l < x));
    const after = Math.min(Infinity, ...lines.filter((l) => l > x));
    const goesOn = lines.filter((l) => l === x).length > 1;
    const at = isLeft ? (before === -Infinity ? 0 : before + 2) : x + 2;
    const from = at + MARK;
    const right = after === Infinity ? w : after - 1;
    // Left of the line: a blank and one `─` before the corner.
    const name = isLeft ? x - 2 - from : right - from;
    return { note, at, isLeft, name: Math.max(0, name), said: Math.max(0, (isLeft && goesOn ? x - 1 : right) - from) };
  };
  const last = lines.length - 1;
  return [place(0, true), place(0, false), place(last, false), place(last, true)];
}

const hangs = (said: string): number => (said.startsWith('≈') ? 1 : 0);

const fits = (p: Place, name: string, said: string): boolean => width(name) <= p.name && width(said) - hangs(said) <= p.said;

/** Which note comes next and where, by its index: the first place its longest name and words fit, then any name of it, then the widest (the TUI's `placed`). */
function placed(notes: Note[], s: Scale, w: number): { i: number; p: Place }[] {
  const left = notes.slice(0, NOTES).map((n, i) => ({ n, i })).sort((a, b) => slotOf(s, a.n.turn) - slotOf(s, b.n.turn));
  const lines = left.map((x) => lineAt(s, x.n.turn));
  const out: { i: number; p: Place }[] = [];
  while (left.length > 0) {
    const all = places(lines, w);
    const said = (q: Place): string => left[q.note]!.n.said[0] ?? '';
    const p =
      all.find((q) => fits(q, left[q.note]!.n.names[0] ?? '', said(q))) ??
      all.find((q) => left[q.note]!.n.names.some((name) => fits(q, name, said(q)))) ??
      all.reduce((a, b) => (Math.min(b.name, b.said) > Math.min(a.name, a.said) ? b : a));
    out.push({ i: left.splice(p.note, 1)[0]!.i, p });
    lines.splice(p.note, 1);
  }
  return out;
}

/** The first note, by its index, that `noteRows` would have to cut; -1 for none (the TUI's `first_cut`). */
export function firstCut(notes: Note[], s: Scale, w: number): number {
  const cut = placed(notes, s, w).find(({ i, p }) => !notes[i]!.names.some((name) => notes[i]!.said.some((said) => fits(p, name, said))));
  return cut?.i ?? -1;
}

/** The rows of `noteRows` with the cells of each note's name and words. */
export function noteLines(notes: Note[], s: Scale, w: number): { line: Line; marks: Mark[] }[] {
  const c = new Cells(w);
  const marks: Mark[][] = [];
  const order = placed(notes, s, w);
  if (order.length === 0) return [];
  const DIM: Style = { dim: true };
  const styleOf = (color: string | undefined): Style => (color === undefined ? DIM : { color });
  // In the order `placed` counts them.
  const lines = notes.slice(0, NOTES).map((n) => ({ x: lineAt(s, n.turn), color: n.line })).sort((a, b) => a.x - b.x);
  // Of the lines in one cell the coloured one is seen.
  const styleAt = (x: number): Style => styleOf(lines.find((l) => l.x === x && l.color !== undefined)?.color);
  const draw = (row: number): void => lines.forEach(({ x }) => c.put(row, x, '│', styleAt(x)));
  draw(c.row());
  for (const { i, p } of order) {
    const note = notes[i]!;
    const corner = styleAt(lineAt(s, note.turn));
    const { x, color } = lines.splice(p.note, 1)[0]!;
    const [row, under] = [c.row(), c.row()];
    draw(row);
    draw(under);
    const goesOn = lines.some((l) => l.x === x);
    const name = fileName(note.names, p.name);
    c.put(row, p.at, note.mark.glyph, note.mark.style);
    c.put(row, p.at + MARK, name, { bold: true });
    const mark = (at: number, from: number, to: number): void => void (marks[at] = [{ slot: slotOf(s, note.turn), x0: Math.max(0, from), x1: Math.min(w, to) }]);
    mark(row, p.at, p.at + MARK + width(name));
    if (p.isLeft) {
      const from = p.at + MARK + width(name) + 1;
      c.put(row, Math.min(from, x), '─'.repeat(Math.max(0, x - from)), styleOf(color));
      c.put(row, x, goesOn ? '┤' : '╯', corner);
    } else c.put(row, x, goesOn ? '├' : '╰', corner);
    const whole = note.said.find((t) => width(t) - hangs(t) <= p.said) ?? note.said.at(-1);
    if (whole === undefined) continue;
    const said = clip(whole, p.said + hangs(whole));
    c.put(under, p.at + MARK - hangs(said), said, DIM);
    mark(under, p.at + MARK - hangs(said), p.at + MARK - hangs(said) + width(said));
  }
  return c.lines().map((line, i) => ({ line, marks: marks[i] ?? [] }));
}

/** Lines from the notes' turns down to the notes: one row of lines, then two rows a note (the TUI's `notes`). */
export const noteRows = (notes: Note[], s: Scale, w: number): Line[] => noteLines(notes, s, w).map((x) => x.line);

// ----------------------------------------------------------- under the pointer

/** What of a row belongs to a turn: its slot (from 0; turns that share a bar light together), its cells. */
export type Mark = { slot: number; x0: number; x1: number };

/** The marks of the rows `barRows` draws: each slot's four cells, the last one without its gap. */
export const barMarks = (s: Scale, w: number): Mark[] => Array.from({ length: s.slots }, (_, slot) => ({ slot, x0: slot * SLOT, x1: Math.min(w, slot * SLOT + (slot === s.slots - 1 ? BAR : SLOT)) }));

/** The cells `from..to` of a line, blanks where it has none. */
function cutLine(line: Line, from: number, to: number): Line {
  const out: Line = [];
  let at = 0;
  for (const x of line) {
    const text = splitCells(splitCells(x.text, Math.max(0, to - at))[0], Math.max(0, from - at))[1];
    if (text !== '') out.push({ ...x, text });
    at += width(x.text);
  }
  return at >= to ? out : [...out, { text: ' '.repeat(to - Math.max(from, at)) }];
}

/** A row cut at its marks: each a Box of its slot's scope on `page`, the rest plain Texts. The pointer over one lights all of its turn. */
export function litRow(line: Line, marks: readonly Mark[], page: string, palette: Palette, el: ViewElements, key?: string): RenderElement {
  if (marks.length === 0) return textRow(line, el, key);
  const { Box, Text } = el;
  const texts = (part: Line): RenderElement => (
    <Text wrap="truncate">
      {part.map((s) => (
        <Text color={s.color} dimColor={s.dim} bold={s.bold} {...(s.bg === undefined ? {} : { backgroundColor: s.bg })}>
          {s.text}
        </Text>
      ))}
    </Text>
  );
  const end = line.reduce((n, s) => n + width(s.text), 0);
  const out: RenderElement[] = [];
  let at = 0;
  for (const m of [...marks].sort((a, b) => a.x0 - b.x0)) {
    if (m.x0 > at) out.push(<Box width={m.x0 - at} flexShrink={0}>{texts(cutLine(line, at, m.x0))}</Box>);
    out.push(
      <Box width={m.x1 - m.x0} flexShrink={0} {...litBox(turnScope(page, m.slot), LIT[palette], false)}>
        {texts(cutLine(line, m.x0, m.x1))}
      </Box>,
    );
    at = m.x1;
  }
  if (end > at) out.push(<Box width={end - at} flexShrink={0}>{texts(cutLine(line, at, end))}</Box>);
  return (
    <Box {...(key === undefined ? {} : { key })} flexDirection="row">
      {out}
    </Box>
  );
}
