// The Events page in the pane (#92), drawn from `cctop query events-page`: when
// trouble began, what made it good, what is still open and what to do about it.
// The twin of src/ui/events_page.rs, row for row (tests/pane/events-page.test.ts
// reads its snapshots); the buttons and the row under them are the pane's alone.
// Under 60 columns there are no lines, up to 99 the next step stands under the
// chart, from 100 beside it. In a long session several turns share a bar.
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { buttonRows, type BandButton } from './band';
import type { CoachElements } from './coach';
import { FILLED, wrap } from './coach-page';
import { spared, wrapped, type Item } from './files-page';
import { at, stringAt } from './format';
import { OK, clip, dim, seg, textRow, width, type Line, type Seg } from './frame';
import type { ViewElements } from './overview';
import { PALETTES } from './overview-charts';
import { barRows, captionRows, firstCut, noteRows, perOf, shared, type CaptionKey, type Look, type Note, type Part } from './timeline';

// ------------------------------------------------------------------ the object

type Pair = [string, string];
type Stand = 'open' | 'solved' | 'fixed';
export type Happened = { turn: number; state: Stand; names: string[]; said: Pair };
export type EventsPage = {
  /** All there is to say before the first tool call. */
  empty: string | null;
  headline: string;
  /** Long and short; `shared` where `{n}` turns share a bar; `keys`: what the colours are. */
  caption: { one: Pair; shared: Pair; keys: CaptionKey[] } | null;
  turns: { calls: number; solved: number; open: number }[];
  /** What a line leads to, by turn. */
  notes: Happened[];
  /** What else is open. */
  also: Happened[];
  more: string | null;
  next: { text: string; button: { label: string; short: string; text: string } } | null;
  /** The button that opens the log, long and short. */
  log: Pair | null;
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
const happened = (v: unknown): Happened => {
  const state = text(v, 'state');
  return { turn: num(at(v, 'turn')), state: state === 'solved' || state === 'fixed' ? state : 'open', names: strings(at(v, 'names')), said: pair(at(v, 'said')) };
};

/** The page of an answer, or null before one came and from a `cctop` without the verb (before 0.12.0): the log is drawn then. */
export function eventsPageOf(answer: unknown): EventsPage | null {
  const empty = stringAt(answer, 'empty');
  if (empty === null && stringAt(answer, 'headline') === null) return null;
  const [caption, next, log] = [at(answer, 'caption'), at(answer, 'next'), at(answer, 'log')];
  const button = at(next, 'button');
  return {
    empty,
    headline: text(answer, 'headline'),
    caption: Array.isArray(at(caption, 'one'))
      ? { one: pair(at(caption, 'one')), shared: pair(at(caption, 'shared')), keys: list(at(caption, 'keys')).map((k): CaptionKey => ({ paint: text(k, 'paint') === 'open' ? 'open' : 'solved', words: pair(at(k, 'words')) })) }
      : null,
    turns: list(at(answer, 'turns')).map((t) => ({ calls: num(at(t, 'calls')), solved: num(at(t, 'solved')), open: num(at(t, 'open')) })),
    notes: list(at(answer, 'notes')).map(happened),
    also: list(at(answer, 'also')).map(happened),
    more: stringAt(answer, 'more'),
    next: stringAt(next, 'text') === null ? null : { text: text(next, 'text'), button: { label: text(button, 'label'), short: text(button, 'short'), text: text(button, 'text') } },
    log: Array.isArray(log) ? pair(log) : null,
  };
}

// ---------------------------------------------------------------- the geometry

/** A mark and a blank, before a name. */
const MARK = 2;
/** The cells between the two columns. */
const GAP = 3;
/** Between a name and what is said of it in the same row. */
const APART = 2;

/** `t`: the cells of the chart and its notes; `words`: those of what else is open and of the next step; `rows`: of the bars. */
export type EventsLayout = { form: 'narrow' | 'stacked' | 'beside'; t: number; words: number; rows: number };

/** The TUI's `layout`. */
export function eventsLayout(p: EventsPage, columns: number): EventsLayout {
  const inner = Math.max(1, columns - 2);
  // With nothing open there is nothing to put beside the chart.
  const form = columns < 60 ? 'narrow' : columns < 100 || p.next === null ? 'stacked' : 'beside';
  const beside = Math.min(57, 35 + Math.floor(Math.max(0, inner - 98) / 4));
  const [t, words] = form === 'beside' ? [inner - beside - GAP, beside] : [inner, inner];
  return { form, t, words, rows: form === 'narrow' ? 4 : 7 };
}

/** A turn's bar: the calls that failed on top of the others. */
function partsOf(turns: EventsPage['turns']): Part[][] {
  return turns.map((t) => {
    const all: Part[] = [
      { value: Math.max(0, t.calls - t.solved - t.open), paint: 'rest' },
      { value: t.solved, paint: 'solved' },
      { value: t.open, paint: 'open' },
    ];
    return all.filter((x) => x.value > 0);
  });
}

/** With the turn, where no bar says it: in front where another one follows. */
const withTurn = (said: string, turn: number): string => (said.includes('in turn ') ? `turn ${turn}, ${said}` : `${said}, turn ${turn}`);

// -------------------------------------------------------------------- the rows

export type EventsPageInput = {
  /** With the Button where the pane can act. */
  el: ViewElements & Partial<Pick<CoachElements, 'Button'>>;
  palette: Palette;
  /** The text the pane last put in the prompt box. */
  filled?: string | null;
  /** The rows the page has, where the pane knows: with fewer than it takes the blank ones go. */
  height?: number;
  /** No colours (`NO_COLOR`). */
  isMono?: boolean;
  actions?: {
    /** Puts `text` in an empty prompt box; never sends it. */
    fill(text: string): void;
    /** Every event. */
    log(): void;
  };
};

/** The whole page at `columns`; the pane's body scrolls. */
export function renderEventsPage(p: EventsPage, columns: number, input: EventsPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Button } = el;
  const l = eventsLayout(p, columns);
  const s = shared(p.turns.length, l.t);
  const look: Look = { palette: input.palette, isMono: input.isMono === true };
  const colours = PALETTES[input.palette];
  const none = seg(' '.repeat(MARK));
  const row = (line: Line, key?: string): Item => ({ el: textRow(line, el, key) });
  const blank = (): Item => ({ ...row([seg(' ')]), isBlank: true });
  const bold = (x: string): Seg => seg(x, { bold: true });

  /** A failure that was made good has the same mark in grey and says `solved`. */
  const markOf = (state: Stand): Note['mark'] =>
    state === 'open' ? { glyph: '✗', style: { color: colours.crit, bold: true } } : state === 'solved' ? { glyph: '✗', style: { dim: true } } : { glyph: '✓', style: { color: colours.ok, bold: true } };
  const markSeg = (state: Stand): Seg => ({ ...markOf(state).style, text: `${markOf(state).glyph} ` });

  const noteOf = (h: Happened): Note => ({
    turn: h.turn,
    names: h.names,
    said: perOf(s) === 1 ? h.said : h.said.map((x) => withTurn(x, h.turn)),
    mark: markOf(h.state),
    ...(h.state === 'open' ? { line: colours.crit } : {}),
  });

  const caption = (): Line[] => {
    const c = p.caption;
    if (c === null) return [];
    const said = perOf(s) === 1 ? c.one : (c.shared.map((x) => x.replace('{n}', String(perOf(s)))) as Pair);
    return captionRows(said, c.keys, l.t, look);
  };

  /** Without a line: the name, and what is said with its turn below it. */
  const below = (h: Happened, room: number): Item[] => {
    const w = Math.max(1, room - MARK);
    const name = h.names.find((n) => width(n) <= w) ?? h.names[0] ?? '';
    return [...wrapped(name, w).map((x, i) => row([i === 0 ? markSeg(h.state) : none, bold(x)], 'open_failures')), ...wrapped(withTurn(h.said[0], h.turn), w).map((x) => row([none, dim(x)]))];
  };

  const chart = (): Item[] => {
    const isNarrow = l.form === 'narrow';
    const lined = isNarrow ? [] : [...p.notes];
    // A name that no place beside a line has the room for has rows of its own, and says its turn itself.
    for (let i = firstCut(lined.map(noteOf), s, l.t); i >= 0; i = firstCut(lined.map(noteOf), s, l.t)) lined.splice(i, 1);
    const others = p.notes.filter((h) => !lined.includes(h));
    return [
      ...wrapped(p.headline, l.t).map((x) => row([bold(x)], 'open_failures')),
      ...caption().map((x) => row(x, 'tool_calls')),
      ...(isNarrow ? [] : [blank()]),
      ...barRows(partsOf(p.turns), p.notes.map((h) => h.turn), l.t, l.rows, look, s).map((x) => row(x, 'tool_calls')),
      ...(lined.length === 0 && others.length > 0 ? [blank()] : []),
      ...noteRows(lined.map(noteOf), s, l.t).map((x) => row(x, 'open_failures')),
      ...others.flatMap((h) => below(h, l.t)),
    ];
  };

  /** One of the further open ones: in one row where that has the room. */
  const further = (h: Happened): Item[] => {
    const name = h.names[0] ?? '';
    const said = h.said.map((x) => withTurn(x, h.turn)).find((x) => MARK + width(name) + APART + width(x) <= l.words);
    return said === undefined ? below(h, l.words) : [row([markSeg(h.state), bold(name), seg(' '.repeat(APART)), dim(said)], 'open_failures')];
  };

  /** What else is open, how many have no row, the next step and the buttons; a row before each of them. */
  const rest = (): Item[] => {
    const out: Item[] = [];
    if (p.also.length > 0 || p.more !== null) out.push(blank());
    out.push(...p.also.flatMap(further));
    if (p.more !== null) out.push(...wrapped(p.more, Math.max(0, l.words - MARK)).map((x) => row([none, dim(x)], 'open_failures')));
    if (p.next !== null) {
      const runs = wrap([{ text: 'Next:', bold: true }, { text: ` ${p.next.text}`, bold: false }], Math.max(1, l.words));
      out.push(blank(), ...runs.map((r) => row(r.map((x) => (x.bold ? seg(x.text, { color: colours.accent, bold: true }) : seg(x.text))), 'open_failures')));
    }
    if (actions === undefined || Button === undefined) return out;
    const [fills, log] = [p.next?.button, p.log];
    const buttons: BandButton[] = [
      ...(fills === undefined ? [] : [{ id: 'do' as const, label: fills.label, short: fills.short, press: () => actions.fill(fills.text) }]),
      ...(log === null ? [] : [{ id: 'log' as const, label: log[0], short: log[1], press: () => actions.log() }]),
    ];
    if (buttons.length === 0) return out;
    out.push(blank(), ...buttonRows(buttons, l.words, input.palette, { ...el, Button }, 'events-page').map((x): Item => ({ el: x })));
    // The row after them: that the prompt is in the box, else blank.
    if (fills !== undefined) out.push(typeof input.filled === 'string' && input.filled === fills.text ? row([seg(clip(FILLED, l.words), { color: OK })]) : blank());
    return out;
  };

  const first = l.form === 'narrow' ? [] : [blank()];
  if (p.empty !== null || l.form !== 'beside') {
    const body = p.empty === null ? chart() : [row([dim('─'.repeat(l.t))], 'tool_calls'), ...wrapped(p.empty, l.t).map((x) => row([dim(x)]))];
    return (
      <Box flexDirection="column" paddingLeft={1}>
        {spared([...first, ...body, ...rest()], input.height).map((x) => x.el)}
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
      {column('events-left', l.t, [...first, ...chart()])}
      <Box width={GAP} flexShrink={0} />
      {column('events-right', l.words, rest())}
    </Box>
  );
}
