// The Files page in the pane (#91), drawn from `cctop query files-page`: the
// file Claude reads over and over, what was read most often, what changed
// most, the edits no test has seen. The twin of src/ui/files_page.rs, row for
// row (tests/pane/files-page.test.ts reads its snapshots); the button, the
// row under it and the `›` of a counted line are the pane's alone. Under 60
// columns there are no bars, up to 99 the tables stand under what stands out,
// from 100 beside it.
import { clipStart, splitCells } from '../cells';
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { buttonRows, pressRow } from './band';
import type { CoachElements } from './coach';
import { FILLED, wrap } from './coach-page';
import { at, stringAt } from './format';
import { OK, clip, dim, seg, textRow, width, type Line } from './frame';
import type { ViewElements } from './overview';
import { PALETTES } from './overview-charts';

// ------------------------------------------------------------------ the object

export type FileRow = { names: string[]; value: number | null; share: number; note: string; marked: boolean };
export type Section = { title: string; unit: string; note: string; rows: FileRow[]; rest: string | null; why: string | null };
export type FilesPage = {
  empty: string | null;
  tip: { names: string[]; said: string; why: string; next: string; button: { label: string; short: string; text: string } } | null;
  read: Section | null;
  changed: Section | null;
  more: string | null;
  untested: string | null;
};

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const names = (v: unknown): string[] => list(at(v, 'names')).filter((s): s is string => typeof s === 'string');
/** A field as it came: a blank in it counts. */
const textAt = (v: unknown, key: string): string => {
  const s = at(v, key);
  return typeof s === 'string' ? s : '';
};
const numAt = (v: unknown, key: string): number | null => {
  const n = at(v, key);
  return typeof n === 'number' && Number.isFinite(n) ? n : null;
};

function sectionOf(v: unknown): Section | null {
  if (stringAt(v, 'title') === null) return null;
  return {
    title: textAt(v, 'title'),
    unit: textAt(v, 'unit'),
    note: textAt(v, 'note'),
    rows: list(at(v, 'rows')).map((r) => ({ names: names(r), value: numAt(r, 'value'), share: numAt(r, 'share') ?? 0, note: textAt(r, 'note'), marked: at(r, 'marked') === true })),
    rest: stringAt(v, 'rest'),
    why: stringAt(v, 'why'),
  };
}

/** The page of an answer, or null before one came and from a `cctop` without the verb (before 0.12.0): the table of every file is drawn then. */
export function filesPageOf(answer: unknown): FilesPage | null {
  const page: FilesPage = {
    empty: stringAt(answer, 'empty'),
    tip: null,
    read: sectionOf(at(answer, 'read')),
    changed: sectionOf(at(answer, 'changed')),
    more: stringAt(answer, 'more'),
    untested: stringAt(answer, 'untested'),
  };
  if (page.empty === null && page.read === null && page.changed === null && page.more === null) return null;
  const tip = at(answer, 'tip');
  const button = at(tip, 'button');
  if (names(tip).length > 0) {
    page.tip = { names: names(tip), said: textAt(tip, 'said'), why: textAt(tip, 'why'), next: textAt(tip, 'next'), button: { label: textAt(button, 'label'), short: textAt(button, 'short'), text: textAt(button, 'text') } };
  }
  return page;
}

// ---------------------------------------------------------------- the geometry

/** The mark's cell and a blank, before every text. */
const MARK = 2;
/** Between a number, its bar and its note. */
const GAP = 2;
/** The cells of a note: `≈22k in one read`. */
const NOTE = 16;
/** The widest table. */
const WIDEST = 97;
/** The names' column is no narrower than this where there is room. */
const NAMES = 18;
/** `›` in a counted line's last cell, and a blank before it. */
const PRESS = 2;

/** `t`: the cells of a table; `n`, `v`, `b`: the name's, the number's and the bar's; `words`: those of the sentences, right of the mark; `gap`: between them and the tables beside them. */
export type FilesLayout = { form: 'narrow' | 'stacked' | 'beside'; t: number; n: number; v: number; b: number; note: boolean; words: number; gap: number };

/** The TUI's `layout`. */
export function filesLayout(p: FilesPage, columns: number): FilesLayout {
  const inner = Math.max(1, columns - 2);
  // Without a file that stands out there is nothing to put beside the tables.
  const form = columns < 60 ? 'narrow' : columns < 100 || p.tip === null ? 'stacked' : 'beside';
  const beside = Math.min(48, 34 + Math.floor(Math.max(0, inner - 98) / 4));
  const t = form === 'narrow' ? inner : Math.min(WIDEST, form === 'stacked' ? inner : inner - beside - MARK - 1);
  const words = form === 'beside' ? beside : Math.max(0, t - MARK);
  const v = form === 'narrow' ? Math.min(6, words) : 7;
  const b = form === 'narrow' ? 0 : Math.min(20, 11 + Math.floor(Math.max(0, t - 60) / 4));
  const note = form !== 'narrow' || t >= 44;
  const most = Math.max(0, t - MARK - v - (b > 0 ? GAP + b : 0) - (note ? GAP + NOTE : 0));
  const longest = Math.max(0, ...[p.read, p.changed].flatMap((s) => s?.rows ?? []).map((r) => width(r.names[0] ?? '')));
  const n = Math.min(most, Math.max(Math.min(NAMES, most), longest));
  return { form, t, n, v, b, note, words, gap: 1 + Math.min(2, Math.max(0, inner - (MARK + words + 1 + t))) };
}

/** The first of a file's names that fits `w` cells, else the last cut in its middle (the TUI's `name`). */
export function fileName(all: string[], w: number): string {
  const fits = all.find((x) => width(x) <= w);
  if (fits !== undefined) return fits;
  if (w <= 0) return '';
  const last = all.at(-1) ?? '';
  const head = Math.floor((w - 1) / 3);
  const tail = w - 1 - head;
  // One `…` where the cut meets one that is there already.
  return `${splitCells(last, head)[0].replace(/…+$/, '')}…${clipStart(last, tail + 1).replace(/^…+/, '')}`;
}

/** The filled cells of a row's bar. */
const filledCells = (r: FileRow, b: number): number => (r.share > 0 ? Math.min(Math.max(1, b), Math.max(1, Math.round(r.share * b))) : 0);

export const wrapped = (text: string, w: number): string[] => wrap([{ text, bold: false }], Math.max(1, w)).map((r) => r.map((x) => x.text).join(''));

// -------------------------------------------------------------------- the rows

export type FilesActions = {
  /** Puts `text` in an empty prompt box; never sends it. */
  fill(text: string): void;
  /** Every file, in today's table; and back to the page. */
  every(): void;
  page(): void;
};

export type FilesPageInput = {
  /** With the Button where the pane can act. */
  el: ViewElements & Partial<Pick<CoachElements, 'Button'>>;
  palette: Palette;
  /** The text the pane last put in the prompt box. */
  filled?: string | null;
  /** The rows the page has, where the pane knows: with fewer than it takes the blank ones go. */
  height?: number;
  /** No colours (`NO_COLOR`): the rest of a bar is left blank. */
  isMono?: boolean;
  actions?: Pick<FilesActions, 'fill' | 'every'>;
};

export type Item = { el: RenderElement; isBlank?: boolean };

/** The whole page at `columns`; the pane's body scrolls. */
export function renderFilesPage(p: FilesPage, columns: number, input: FilesPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Button } = el;
  const l = filesLayout(p, columns);
  const colours = PALETTES[input.palette];
  const mark = seg('◆ ', { color: colours.warn, bold: true });
  const none = seg(' '.repeat(MARK));
  const row = (line: Line, key?: string): Item => ({ el: textRow(line, el, key) });
  const blank = (): Item => ({ ...row([seg(' ')]), isBlank: true });
  /** The blank rows between two parts. */
  const apart = (): Item[] => (l.form === 'narrow' ? [blank()] : [blank(), blank()]);

  const tipItems = (): Item[] => {
    const tip = p.tip;
    if (tip === null) return [];
    const head = clip(`${fileName(tip.names, Math.max(0, l.words - width(tip.said)))}${tip.said}`, l.words);
    const NEXT = 'Next:';
    const out = [row([mark, seg(head, { bold: true })], 'file_rereads'), ...wrapped(tip.why, l.words).map((x) => row([none, dim(x)]))];
    wrapped(`${NEXT} ${tip.next}`, l.words).forEach((x, i) => {
      const rest = i === 0 && x.startsWith(NEXT) ? x.slice(NEXT.length) : x;
      out.push(row([none, ...(rest === x ? [] : [seg(NEXT, { color: colours.accent, bold: true })]), seg(rest)]));
    });
    if (actions === undefined || Button === undefined) return out;
    const buttons = [{ id: 'do' as const, label: tip.button.label, short: tip.button.short, press: () => actions.fill(tip.button.text) }];
    const rows = buttonRows(buttons, l.words, input.palette, { ...el, Button }, 'files-page');
    out.push(blank(), ...rows.map((x): Item => ({ el: <Box flexDirection="row">{textRow([none], el)}{x}</Box> })));
    const isOurs = typeof input.filled === 'string' && input.filled === tip.button.text;
    out.push(isOurs ? row([none, seg(clip(FILLED, l.words), { color: OK })]) : blank());
    return out;
  };

  /** A counted line: its whole row opens every file, where the pane can act. */
  const counted = (text: string, id: string): Item => {
    const line = [none, dim(clip(text, Math.max(0, l.t - MARK - PRESS)))];
    if (actions === undefined || Button === undefined) return row(line);
    return { el: pressRow(line, l.t, input.palette, { ...el, Button }, `files-${id}`, actions.every) };
  };

  const fileRow = (r: FileRow, key: string): Item => {
    const name = fileName(r.names, l.n);
    const value = clip(r.value === null ? '—' : String(r.value), l.v);
    const line: Line = [r.marked ? mark : none, seg(name, { bold: true }), seg(' '.repeat(l.n + l.v - width(name) - width(value))), seg(value, { bold: true })];
    if (l.b > 0) {
      const full = filledCells(r, l.b);
      // Only its colour tells the rest from the bar.
      const rest = input.isMono === true ? seg(' '.repeat(l.b - full)) : seg('▆'.repeat(l.b - full), { color: colours.track });
      line.push(seg(' '.repeat(GAP)), seg('▆'.repeat(full), { color: r.marked ? colours.warn : colours.dim }), rest);
    }
    const note = clip(r.note, NOTE);
    if (l.note && note !== '') line.push(seg(' '.repeat(GAP)), r.marked ? seg(note, { color: colours.warn }) : dim(note));
    return row(line.filter((s) => s.text !== ''), key);
  };

  const section = (s: Section, key: string): Item[] => {
    const unit = clip(s.unit, l.n + l.v);
    const title = clip(s.title, Math.max(0, l.n + l.v - width(s.unit) - 1));
    const head = [none, dim(title + ' '.repeat(Math.max(0, l.n + l.v - width(title) - width(unit))) + unit)];
    if (l.note && s.note !== '') head.push(dim(' '.repeat(GAP + (l.b > 0 ? l.b + GAP : 0)) + s.note));
    return [
      row(head),
      ...s.rows.map((r) => fileRow(r, key)),
      ...(s.rest === null ? [] : [counted(s.rest, `${key}-rest`)]),
      ...(s.why === null ? [] : wrapped(s.why, l.t - MARK).map((x) => row([none, dim(x)]))),
    ];
  };

  const tables = (): Item[] => {
    const read = p.read === null ? [] : section(p.read, 'file_touches');
    const changed = p.changed === null ? [] : section(p.changed, 'file_lines');
    const both = [...read, ...(read.length > 0 && changed.length > 0 ? apart() : []), ...changed];
    // Of neither table: not one more row of the one above.
    const more = p.more === null ? [] : [...(both.length > 0 ? [blank()] : []), counted(p.more, 'more')];
    return [...both, ...more];
  };
  const untested = (lead: Item[]): Item[] => (p.untested === null ? [] : [...lead, row([none, seg(clip(p.untested, l.words))], 'coach_rework')]);
  // The button brings a blank row of its own above it.
  const afterTip = (): Item[] => (p.tip === null ? [] : actions === undefined || Button === undefined ? apart() : apart().slice(1));
  const first = l.form === 'narrow' ? [] : [blank()];

  if (p.empty !== null || l.form !== 'beside') {
    const body = p.empty !== null ? wrapped(p.empty, l.words).map((x) => row([none, dim(x)])) : [...tipItems(), ...afterTip(), ...tables(), ...untested(apart())];
    return (
      <Box flexDirection="column" paddingLeft={1}>
        {spared([...first, ...body], input.height).map((x) => x.el)}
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
      {column('files-left', MARK + l.words, [...first, ...tipItems(), ...untested(afterTip())])}
      <Box width={l.gap} flexShrink={0} />
      {column('files-right', l.t, [...first, ...tables()])}
    </Box>
  );
}

/** `items` for `height` rows: the blank ones go, from the top (the TUI's `page_rows_in`). */
export function spared(items: Item[], height: number | undefined): Item[] {
  let over = height === undefined ? 0 : items.length - height;
  return items.filter((x) => {
    if (over <= 0 || x.isBlank !== true) return true;
    over -= 1;
    return false;
  });
}
