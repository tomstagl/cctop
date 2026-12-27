// How many cells text takes in a terminal (#111): a Chinese, Japanese or
// Korean character and an emoji take two, a combining mark none. The views
// measure, cut and pad by this, never by the number of characters, as the
// TUI does (src/cells.rs, whose table is widths.ts).
import { NO_CELL, TWO_CELLS } from './widths';

// The runs as [from, to) pairs in one ascending list.
function runs(packed: string): number[] {
  const out: number[] = [];
  let at = 0;
  for (const n of packed.split(' ')) out.push((at += parseInt(n, 36)));
  return out;
}

const none = runs(NO_CELL);
const two = runs(TWO_CELLS);

// Whether `cp` is in a run: an odd number of bounds is at or below it.
function isIn(bounds: readonly number[], cp: number): boolean {
  let [lo, hi] = [0, bounds.length];
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((bounds[mid] ?? 0) <= cp) lo = mid + 1;
    else hi = mid;
  }
  return lo % 2 === 1;
}

const pointCells = (cp: number): number => (cp < 0x300 && cp !== 0xad ? 1 : isIn(two, cp) ? 2 : isIn(none, cp) ? 0 : 1);

// No character here is wide, joined or a mark: one cell each.
const isPlain = (text: string): boolean => {
  for (const c of text) if (pointCells(c.codePointAt(0) ?? 0) !== 1) return false;
  return !/[\u{1f1e6}-\u{1f1ff}]/u.test(text);
};

const segmenter = typeof Intl === 'object' && 'Segmenter' in Intl ? new Intl.Segmenter('en', { granularity: 'grapheme' }) : null;

/** The characters as a person counts them: an emoji of several code points, or a letter with its marks, is one. */
export function characters(text: string): string[] {
  if (segmenter === null || isPlain(text)) return [...text];
  return [...segmenter.segment(text)].map((s) => s.segment);
}

function charCells(c: string): number {
  const points = [...c].map((x) => x.codePointAt(0) ?? 0);
  const sum = points.reduce((n, cp) => n + pointCells(cp), 0);
  // `❤️` asks for the emoji; a joined or tinted emoji is drawn as one.
  if (points.includes(0xfe0f)) return 2;
  return points.length > 1 && isIn(two, points[0] ?? 0) ? 2 : sum;
}

/** The cells `text` takes. */
export function width(text: string): number {
  if (/^[\x20-\x7e]*$/.test(text)) return text.length;
  return characters(text).reduce((n, c) => n + charCells(c), 0);
}

/** Its first `cells` cells and the rest; a double-width character that would cross the edge is in the rest. */
export function splitCells(text: string, cells: number): [string, string] {
  let [used, at] = [0, 0];
  for (const c of characters(text)) {
    used += charCells(c);
    if (used > cells) break;
    at += c.length;
  }
  return [text.slice(0, at), text.slice(at)];
}

/** `text` cut to `cells` with `…`, or as it is when it fits. */
export function clip(text: string, cells: number): string {
  if (width(text) <= cells) return text;
  return cells <= 0 ? '' : `${splitCells(text, cells - 1)[0]}…`;
}

/** `text` cut to `cells` from its start, `…` before the end it keeps. */
export function clipStart(text: string, cells: number): string {
  let left = width(text);
  if (left <= cells) return text;
  let at = 0;
  for (const c of characters(text)) {
    if (left <= cells - 1) break;
    left -= charCells(c);
    at += c.length;
  }
  return cells <= 0 ? '' : `…${text.slice(at)}`;
}

/** Blanks after `text` up to `cells`, or before it. */
export function padCells(text: string, cells: number, isRight = false): string {
  const fill = ' '.repeat(Math.max(0, cells - width(text)));
  return isRight ? fill + text : text + fill;
}
