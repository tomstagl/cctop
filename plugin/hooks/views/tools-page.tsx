// The Tools page in the pane (#89), drawn from `cctop query tools-page`: which
// turn filled the context, with what, what to do about it next time, and what
// is still broken. The twin of src/ui/tools_page.rs, row for row
// (tests/pane/tools-page.test.ts reads its snapshots); the buttons, the row
// under each and the `›` of the last line are the pane's alone. Under 60
// columns there are no lines, up to 99 the advice stands under the chart, from
// 100 beside it.
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { buttonRows, pressRow } from './band';
import type { CoachElements } from './coach';
import { FILLED, wrap } from './coach-page';
import { fileName, spared, wrapped, type Item } from './files-page';
import { at, stringAt } from './format';
import { OK, clip, dim, lineWidth, seg, textRow, width, type Line } from './frame';
import type { ViewElements } from './overview';
import { PALETTES } from './overview-charts';
import { barRows, fill, noteRows, paintColor, scale, type Look, type Part } from './timeline';

// ------------------------------------------------------------------ the object

type Pair = [string, string];
type PageButton = { label: string; short: string; text: string };
export type Large = { turn: number; tokens: number; names: string[]; size: Pair; advice: string };
export type ToolsPage = {
  empty: string | null;
  headline: string;
  /** Long and short; `folded` where the first bar is the average of turns 1 to `{n}`; `key`: what the strong colour is. */
  caption: { all: Pair; folded: Pair; key: Pair | null } | null;
  turns: number[];
  large: Large[];
  advice: { title: string; rows: { names: string[]; text: string }[]; button: PageButton } | null;
  broken: { what: string; said: string; button: PageButton } | null;
  table: string | null;
};

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const strings = (v: unknown): string[] => list(v).filter((s): s is string => typeof s === 'string');
/** A field as it came: a blank in it counts. */
const text = (v: unknown, key: string): string => {
  const s = at(v, key);
  return typeof s === 'string' ? s : '';
};
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const pair = (v: unknown): Pair => {
  const [long = '', short = long] = strings(v);
  return [long, short];
};
const buttonOf = (v: unknown): PageButton => ({ label: text(v, 'label'), short: text(v, 'short'), text: text(v, 'text') });

/** The page of an answer, or null before one came and from a `cctop` without the verb (before 0.12.0): the table of every tool is drawn then. */
export function toolsPageOf(answer: unknown): ToolsPage | null {
  const empty = stringAt(answer, 'empty');
  const table = stringAt(answer, 'table');
  if (empty === null && table === null) return null;
  const [caption, advice, broken] = [at(answer, 'caption'), at(answer, 'advice'), at(answer, 'broken')];
  const key = at(caption, 'key');
  return {
    empty,
    headline: text(answer, 'headline'),
    caption: Array.isArray(at(caption, 'all')) ? { all: pair(at(caption, 'all')), folded: pair(at(caption, 'folded')), key: Array.isArray(key) ? pair(key) : null } : null,
    turns: list(at(answer, 'turns')).map(num),
    large: list(at(answer, 'large')).map((l) => ({ turn: num(at(l, 'turn')), tokens: num(at(l, 'tokens')), names: strings(at(l, 'names')), size: pair(at(l, 'size')), advice: text(l, 'advice') })),
    advice: stringAt(advice, 'title') === null ? null : { title: text(advice, 'title'), rows: list(at(advice, 'rows')).map((r) => ({ names: strings(at(r, 'names')), text: text(r, 'text') })), button: buttonOf(at(advice, 'button')) },
    broken: stringAt(broken, 'what') === null ? null : { what: text(broken, 'what'), said: text(broken, 'said'), button: buttonOf(at(broken, 'button')) },
    table,
  };
}

// ---------------------------------------------------------------- the geometry

/** The longest advice, which has one row from 60 columns on. */
const ADVICE = 43;
/** `●` or `✗` and a blank, before a text. */
const MARK = 2;
/** `›` in the last line's last cell, and a blank before it. */
const PRESS = 2;
/** The cells between the two columns. */
const GAP = 3;
/** Between what is broken and its button. */
const APART = 3;

/** `t`: the cells of the chart and its notes; `words`: the advice's and what is broken's; `rows`: of the bars; `n`: the names in front of the advice. */
export type ToolsLayout = { form: 'narrow' | 'stacked' | 'beside'; t: number; words: number; rows: number; n: number };

/** The TUI's `layout`. */
export function toolsLayout(p: ToolsPage, columns: number): ToolsLayout {
  const inner = Math.max(1, columns - 2);
  // Without advice and without anything broken there is nothing to put beside the chart.
  const form = columns < 60 ? 'narrow' : columns < 100 || (p.advice === null && p.broken === null) ? 'stacked' : 'beside';
  const beside = Math.min(57, 35 + Math.floor(Math.max(0, inner - 98) / 4));
  const [t, words] = form === 'beside' ? [inner - beside - GAP, beside] : [inner, inner];
  const longest = Math.max(0, ...(p.advice?.rows ?? []).map((r) => width(r.names[0] ?? '')));
  return { form, t, words, rows: form === 'narrow' ? 4 : 6, n: Math.min(longest, Math.max(0, words - ADVICE - 1)) };
}

/** A turn's bar: its large results at the bottom, all else above them. */
function partsOf(p: ToolsPage): Part[][] {
  return p.turns.map((tokens, i) => {
    const strong = p.large.filter((l) => l.turn === i + 1).reduce((n, l) => n + l.tokens, 0);
    const both: Part[] = [
      { value: strong, paint: 'strong' },
      { value: Math.max(0, tokens - strong), paint: 'rest' },
    ];
    return both.filter((x) => x.value > 0);
  });
}

// -------------------------------------------------------------------- the rows

export type ToolsActions = {
  /** Puts `text` in an empty prompt box; never sends it. */
  fill(text: string): void;
  /** Every tool, in today's table; and back to the page. */
  table(): void;
  page(): void;
};

export type ToolsPageInput = {
  /** With the Button where the pane can act. */
  el: ViewElements & Partial<Pick<CoachElements, 'Button'>>;
  palette: Palette;
  /** The text the pane last put in the prompt box. */
  filled?: string | null;
  /** The rows the page has, where the pane knows: with fewer than it takes the blank ones go. */
  height?: number;
  /** No colours (`NO_COLOR`). */
  isMono?: boolean;
  actions?: Pick<ToolsActions, 'fill' | 'table'>;
};

/** The whole page at `columns`; the pane's body scrolls. */
export function renderToolsPage(p: ToolsPage, columns: number, input: ToolsPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Button } = el;
  const l = toolsLayout(p, columns);
  const s = scale(p.turns.length, l.t);
  const look: Look = { palette: input.palette, isMono: input.isMono === true };
  const colours = PALETTES[input.palette];
  const none = seg(' '.repeat(MARK));
  const row = (line: Line, key?: string): Item => ({ el: textRow(line, el, key) });
  const blank = (): Item => ({ ...row([seg(' ')]), isBlank: true });

  /** What the bars are, and what the strong colour is where one is drawn: the first form that leaves both in one row, else the key has its own. */
  const caption = (): Line[] => {
    const c = p.caption;
    if (c === null) return [];
    const said = s.older === 0 ? c.all : (c.folded.map((x) => x.replace('{n}', String(s.older))) as Pair);
    const fits = clip(said.find((x) => width(x) <= l.t) ?? said[1], l.t);
    if (c.key === null || !p.large.some((x) => x.turn > s.older)) return [[dim(fits)]];
    const mark = seg(fill('strong', look.isMono).repeat(2), look.isMono ? {} : { color: paintColor('strong', input.palette) });
    for (const text of said) {
      for (const key of c.key) if (width(text) + 4 + width(key) <= l.t) return [[dim(`${text} `), mark, dim(` ${key}`)]];
    }
    return [[dim(fits)], [mark, dim(` ${c.key[0]}`)]];
  };

  /** `≈22k in one read`, with the turn where no bar says it. */
  const saidOf = (x: Large): string[] => {
    const turn = l.form !== 'narrow' && x.turn > s.older ? '' : `, turn ${x.turn}`;
    return x.size.map((size) => `${size}${turn}`);
  };

  /** Without room for lines: each result with its turn and its advice. */
  const listed = (): Item[] => {
    const w = Math.max(0, l.words - MARK);
    return [
      ...(p.large.length > 0 ? [blank()] : []),
      ...p.large.flatMap((x) => [
        row([dim('● '), seg(fileName(x.names, w), { bold: true })], 'top_ctx'),
        ...wrapped(saidOf(x)[0]!, w).map((r) => row([none, dim(r)])),
        ...wrapped(x.advice, w).map((r) => row([none, seg(r)])),
      ]),
    ];
  };

  const chart = (): Item[] => {
    const head = wrapped(p.headline, l.t).map((x) => row([seg(x, { bold: true })], 'top_ctx'));
    if (p.caption === null) return head;
    const bars = barRows(partsOf(p), p.large.map((x) => x.turn), l.t, l.rows, look);
    const notes = noteRows(p.large.map((x) => ({ turn: x.turn, names: x.names, said: saidOf(x), mark: { glyph: '●', style: { dim: true } } })), s, l.t);
    return [
      ...head,
      ...caption().map((x) => row(x, 'tokens_to_ctx')),
      ...(l.form === 'narrow' ? [] : [blank()]),
      ...bars.map((x) => row(x, 'tokens_to_ctx')),
      ...(l.form === 'narrow' ? listed() : notes.map((x) => row(x, 'top_ctx'))),
    ];
  };

  /** Its rows, `w` cells wide; none where the pane cannot act. */
  const button = (id: 'do' | 'fix', b: PageButton, w: number): RenderElement[] =>
    actions === undefined || Button === undefined ? [] : buttonRows([{ id, label: b.label, short: b.short, press: () => actions.fill(b.text) }], w, input.palette, { ...el, Button }, 'tools-page');
  /** The row after a button: that its text is in the box, else blank. */
  const after = (b: PageButton): Item => {
    const isOurs = actions !== undefined && typeof input.filled === 'string' && input.filled === b.text;
    return isOurs ? row([seg(clip(FILLED, l.words), { color: OK })]) : blank();
  };

  const advice = (a: NonNullable<ToolsPage['advice']>): Item[] => {
    if (l.form === 'narrow') return [];
    const rows = a.rows.flatMap((r): Item[] => {
      if (l.form === 'beside') return [row([seg(fileName(r.names, l.words), { bold: true })], 'top_ctx'), ...wrapped(r.text, Math.max(0, l.words - MARK)).map((x) => row([none, seg(x)]))];
      const name = fileName(r.names, l.n);
      return [row([seg(name, { bold: true }), seg(' '.repeat(l.n + 1 - width(name))), seg(r.text)], 'top_ctx')];
    });
    return [row([seg(a.title, { color: colours.accent, bold: true })]), ...rows];
  };

  const broken = (b: NonNullable<ToolsPage['broken']>): Item[] => {
    const runs = wrap([{ text: b.what, bold: true }, { text: b.said, bold: false }], Math.max(1, l.words - MARK));
    const lines = runs.map((r, i): Line => [i === 0 ? seg('✗ ', { color: colours.crit, bold: true }) : none, ...r.map((x) => (x.bold ? seg(x.text, { bold: true }) : dim(x.text)))]);
    const first = lines[0] ?? [];
    const room = l.words - lineWidth(first) - APART;
    // On its row where it fits, else below.
    if (lines.length === 1 && actions !== undefined && Button !== undefined && width(b.button.label) + 2 <= room) {
      return [{ el: <Box flexDirection="row">{textRow([...first, seg(' '.repeat(APART))], el, 'open_failures')}{button('fix', b.button, room)}</Box> }];
    }
    return [...lines.map((x) => row(x, 'open_failures')), ...button('fix', b.button, l.words).map((x): Item => ({ el: <Box flexDirection="row">{x}</Box> }))];
  };

  /** What to do, what is broken, and the line to every tool; a row between each of them. */
  const rest = (): Item[] => {
    const out: Item[] = [];
    let gap = blank();
    if (p.advice !== null) {
      const words = advice(p.advice);
      const press = button('do', p.advice.button, l.words).map((x): Item => ({ el: x }));
      if (words.length > 0) out.push(blank(), ...words);
      if (press.length > 0) out.push(blank(), ...press);
      gap = after(p.advice.button);
    }
    if (p.broken !== null) {
      out.push(gap, ...broken(p.broken));
      gap = after(p.broken.button);
    }
    if (p.table !== null) {
      const line = [dim(clip(p.table, Math.max(0, l.words - PRESS)))];
      out.push(gap, actions === undefined || Button === undefined ? row(line, 'tool_calls') : { el: <Box key="tool_calls">{pressRow(line, l.words, input.palette, { ...el, Button }, 'tools-table', actions.table)}</Box> });
    }
    return out;
  };

  const first = l.form === 'narrow' ? [] : [blank()];
  if (p.empty !== null || l.form !== 'beside') {
    const body = p.empty !== null ? wrapped(p.empty, l.t).map((x) => row([dim(x)])) : [...chart(), ...rest()];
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
      {column('tools-left', l.t, [...first, ...chart()])}
      <Box width={GAP} flexShrink={0} />
      {column('tools-right', l.words, rest())}
    </Box>
  );
}
