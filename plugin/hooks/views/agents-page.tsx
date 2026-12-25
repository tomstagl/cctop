// The Agents page in the pane (#90), drawn from `cctop query agents-page`: what
// the helpers of each turn cost, who failed or still works, the team, the
// workflow runs, what runs in the background and the servers that need you. The
// twin of src/ui/agents_page.rs, row for row (tests/pane/agents-page.test.ts
// reads its snapshots); the button, the row under it and the `›` of a run and
// of the last line are the pane's alone. Under 60 columns there are no lines,
// up to 99 the groups stand under the chart, from 100 beside it.
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { buttonRows, pressRow } from './band';
import type { CoachElements } from './coach';
import { FILLED } from './coach-page';
import { spared, wrapped, type Item } from './files-page';
import { at, stringAt } from './format';
import { OK, clip, dim, lineWidth, seg, textRow, width, type Line, type Seg } from './frame';
import type { ViewElements } from './overview';
import { PALETTES } from './overview-charts';
import { barMarks, barRows, captionRows, firstCut, litRow, noteLines, scale, type CaptionKey, type Look, type Mark, type Note, type Part } from './timeline';

// ------------------------------------------------------------------ the object

type Pair = [string, string];
type Work = 'failed' | 'stopped' | 'running' | 'unfinished' | 'done';
type MateState = 'working' | 'idle' | 'finished' | 'failed' | 'missing';
export type Helper = { turn: number | null; state: Work; hasLine: boolean; names: string[]; said: Pair };
export type Mate = { name: string; model: string; state: MateState; word: string; context: string | null; cost: string | null };
export type AgentsPage = {
  headline: string | null;
  /** Long and short; `folded` where the first bar is the average of turns 1 to `{n}`; `keys`: what the colours are. */
  caption: { all: Pair; folded: Pair; keys: CaptionKey[] } | null;
  turns: { usd: number; helpers: number; failed: number }[];
  none: string | null;
  helpers: Helper[];
  more: string | null;
  team: { words: string; total: Pair | null; cost: string | null; rows: Mate[]; more: { words: string; cost: string | null } | null } | null;
  runs: { run: string; words: string; failed: string | null; cost: string | null }[];
  runsMore: string | null;
  background: { name: string; time: Pair | null }[];
  backgroundMore: string | null;
  servers: { lines: { state: string; text: string }[]; button: { label: string; short: string; text: string } } | null;
  list: Pair | null;
};

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const strings = (v: unknown): string[] => list(v).filter((s): s is string => typeof s === 'string');
const text = (v: unknown, key: string): string => stringAt(v, key) ?? '';
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const pair = (v: unknown): Pair => {
  const [long = '', short = long] = strings(v);
  return [long, short];
};
const WORKS: readonly string[] = ['failed', 'stopped', 'running', 'unfinished', 'done'];
const MATES: readonly string[] = ['working', 'idle', 'finished', 'failed', 'missing'];
const oneOf = <T extends string>(all: readonly string[], v: string, other: T): T => (all.includes(v) ? (v as T) : other);

/** The page of an answer, or null before one came and from a `cctop` without the verb (before 0.12.0): the list is drawn then. */
export function agentsPageOf(answer: unknown): AgentsPage | null {
  if (!Array.isArray(at(answer, 'turns')) || !Array.isArray(at(answer, 'helpers'))) return null;
  const [caption, team, servers] = [at(answer, 'caption'), at(answer, 'team'), at(answer, 'servers')];
  const more = at(team, 'more');
  const button = at(servers, 'button');
  return {
    headline: stringAt(answer, 'headline'),
    caption: Array.isArray(at(caption, 'all'))
      ? { all: pair(at(caption, 'all')), folded: pair(at(caption, 'folded')), keys: list(at(caption, 'keys')).map((k) => ({ paint: text(k, 'paint') === 'failed' ? 'failed' : 'strong', words: pair(at(k, 'words')) })) }
      : null,
    turns: list(at(answer, 'turns')).map((t) => ({ usd: num(at(t, 'usd')), helpers: num(at(t, 'helpers')), failed: num(at(t, 'failed')) })),
    none: stringAt(answer, 'none'),
    helpers: list(at(answer, 'helpers')).map((x) => {
      const turn = at(x, 'turn');
      return { turn: typeof turn === 'number' ? turn : null, state: oneOf<Work>(WORKS, text(x, 'state'), 'done'), hasLine: at(x, 'has_line') === true, names: strings(at(x, 'names')), said: pair(at(x, 'said')) };
    }),
    more: stringAt(answer, 'more'),
    team: stringAt(team, 'words') === null
      ? null
      : {
          words: text(team, 'words'),
          total: Array.isArray(at(team, 'total')) ? pair(at(team, 'total')) : null,
          cost: stringAt(team, 'cost'),
          rows: list(at(team, 'rows')).map((m) => ({ name: text(m, 'name'), model: text(m, 'model'), state: oneOf<MateState>(MATES, text(m, 'state'), 'missing'), word: text(m, 'word'), context: stringAt(m, 'context'), cost: stringAt(m, 'cost') })),
          more: stringAt(more, 'words') === null ? null : { words: text(more, 'words'), cost: stringAt(more, 'cost') },
        },
    runs: list(at(answer, 'runs')).map((r) => ({ run: text(r, 'run'), words: text(r, 'words'), failed: stringAt(r, 'failed'), cost: stringAt(r, 'cost') })),
    runsMore: stringAt(answer, 'runs_more'),
    background: list(at(answer, 'background')).map((t) => ({ name: text(t, 'name'), time: Array.isArray(at(t, 'time')) ? pair(at(t, 'time')) : null })),
    backgroundMore: stringAt(answer, 'background_more'),
    servers: list(at(servers, 'lines')).length === 0
      ? null
      : { lines: list(at(servers, 'lines')).map((l) => ({ state: text(l, 'state'), text: text(l, 'text') })), button: { label: text(button, 'label'), short: text(button, 'short'), text: text(button, 'text') } },
    list: Array.isArray(at(answer, 'list')) ? pair(at(answer, 'list')) : null,
  };
}

// ---------------------------------------------------------------- the geometry

/** A mark and a blank, before a name. */
const MARK = 2;
/** `›` in a row's last cell, and a blank before it: every sum ends there. */
const PRESS = 2;
/** The cells between the two columns. */
const GAP = 3;
/** Between a name and what stands at the row's end. */
const APART = 2;
/** A teammate's model, word and context, and its cost: the row without its name. */
const MODEL = 11;
const WORD = 10;
const CONTEXT = 5;
/** The column's least; it grows with the cost, a blank before it. */
const COST = 8;
const IN_CONTEXT = ' in context';
/** The name's column is no narrower than this where there is room. */
const NAMES = 10;
/** From here on a teammate has one row, where every name has the room. */
const ONE_ROW = 58;
/** Between a server's line and the button. */
const BUTTON = 3;

/** `t`: the cells of the chart, its notes and the helpers; `words`: the groups'; `rows`: of the bars; `n`: a teammate's name, where all of them have one row, else null. */
export type AgentsLayout = { form: 'narrow' | 'stacked' | 'beside'; t: number; words: number; rows: number; n: number | null };

/** The TUI's `layout`. */
export function agentsLayout(p: AgentsPage, columns: number): AgentsLayout {
  const inner = Math.max(1, columns - 2);
  // Without any group there is nothing to put beside the chart.
  const hasGroups = p.team !== null || p.runs.length > 0 || p.background.length > 0 || p.servers !== null;
  const form = columns < 60 ? 'narrow' : columns < 100 || !hasGroups ? 'stacked' : 'beside';
  const beside = Math.min(60, 35 + Math.floor(Math.max(0, inner - 98) / 4));
  const [t, words] = form === 'beside' ? [inner - beside - GAP, beside] : [inner, inner];
  const longest = Math.max(0, ...(p.team?.rows ?? []).map((m) => width(m.name)));
  const cost = Math.max(COST, ...(p.team?.rows ?? []).map((m) => width(m.cost ?? '') + 1));
  const others = MARK + 1 + MODEL + WORD + CONTEXT + IN_CONTEXT.length + cost + PRESS;
  return { form, t, words, rows: form === 'narrow' ? 4 : 6, n: words >= ONE_ROW && longest + others <= words ? Math.min(Math.max(longest, NAMES), words - others) : null };
}

/** A turn's bar: its helpers at the bottom, a failed one lowest, what Claude did itself above them. */
function partsOf(turns: AgentsPage['turns']): Part[][] {
  return turns.map((t) => {
    const all: Part[] = [
      { value: t.failed, paint: 'failed' },
      { value: t.helpers, paint: 'strong' },
      { value: t.usd - t.helpers - t.failed, paint: 'plain' },
    ];
    // What rounding leaves is no part.
    return all.filter((x) => x.value > 1e-5);
  });
}

/** `3m 22s, ≈$0.36, turn 3`. */
const withTurn = (said: string, turn: number | null): string => (turn === null ? said : said === '' ? `turn ${turn}` : `${said}, turn ${turn}`);

// -------------------------------------------------------------------- the rows

export type AgentsPageInput = {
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
    /** The list of them all. */
    list(): void;
    /** A run's detail. */
    open(run: string): void;
  };
};

/** The whole page at `columns`; the pane's body scrolls. */
export function renderAgentsPage(p: AgentsPage, columns: number, input: AgentsPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Button } = el;
  const l = agentsLayout(p, columns);
  const s = scale(p.turns.length, l.t);
  const look: Look = { palette: input.palette, isMono: input.isMono === true };
  const colours = PALETTES[input.palette];
  const none = seg(' '.repeat(MARK));
  const bold = (x: string): Seg => seg(x, { bold: true });
  const row = (line: Line, key?: string): Item => ({ el: textRow(line, el, key) });
  /** A row whose turns light under the pointer; a background is a colour, so not without colours. */
  const lit = (line: Line, marks: readonly Mark[], key: string): Item => (look.isMono ? row(line, key) : { el: litRow(line, marks, 'agents', input.palette, el, key) });
  const blank = (): Item => ({ ...row([seg(' ')]), isBlank: true });
  const coloured = (glyph: string, color: string): Seg => seg(`${glyph} `, { color, bold: true });
  /** `line`, and `end` where every sum of `w` cells ends. */
  const ending = (line: Line, end: Seg, w: number): Line => (end.text === '' ? line : [...line, seg(' '.repeat(Math.max(0, w - PRESS - lineWidth(line) - width(end.text)))), end]);

  const markOf = (x: Work): Seg => (x === 'failed' ? coloured('✗', colours.crit) : x === 'done' ? coloured('✓', colours.ok) : dim(x === 'stopped' ? '■ ' : '◐ '));
  const mateMark: Record<MateState, Seg> = { working: coloured('●', colours.accent), idle: dim('○ '), finished: coloured('✓', colours.ok), failed: coloured('✗', colours.crit), missing: coloured('—', colours.warn) };

  const caption = (): Line[] => {
    const c = p.caption;
    if (c === null) return [];
    const said = s.older === 0 ? c.all : (c.folded.map((x) => x.replace('{n}', String(s.older))) as Pair);
    // A key where a bar has its colour: the older turns' has none.
    const shown = partsOf(p.turns.slice(s.older));
    return captionRows(said, c.keys.filter((k) => shown.some((parts) => parts.some((x) => x.paint === k.paint))), l.t, look);
  };

  /** A name in rows of `w` cells right of its mark, the first ending in `end`. */
  const nameRows = (mark: Seg, name: string, w: number, key: string, end: (first: Line) => Line = (x) => x): Item[] =>
    wrapped(name, w).map((x, i) => (i === 0 ? row(end([mark, bold(x)]), key) : row([none, bold(x)])));

  /** A helper without a line: in one row where its name has the room, else what is said stands below the name. */
  const helper = (x: Helper): Item[] => {
    const said = x.said.map((t) => withTurn(t, x.turn));
    const room = (t: string): number => Math.max(0, l.t - MARK - APART - width(t) - PRESS);
    // The name whole before all that is said, and with its state's words.
    const fits = x.names.flatMap((n) => said.map((t) => [n, t] as const)).find(([n, t]) => width(n) <= room(t));
    if (fits !== undefined && l.form !== 'narrow') return [row(ending([markOf(x.state), bold(fits[0])], dim(fits[1]), l.t), 'agent_state')];
    const w = Math.max(0, l.t - MARK);
    return [...nameRows(markOf(x.state), x.names.find((n) => width(n) <= w) ?? x.names[0] ?? '', w, 'agent_state'), ...wrapped(said[0]!, w).map((t) => row([none, dim(t)]))];
  };

  const noteOf = (x: Helper): Note => {
    const { text: glyph, ...style } = markOf(x.state);
    return { turn: x.turn!, names: x.names, said: x.said.map((t) => withTurn(t, x.turn! > s.older ? null : x.turn)), mark: { glyph: glyph.trim(), style } };
  };

  const chart = (): Item[] => {
    const isNarrow = l.form === 'narrow';
    const lines = p.helpers.filter((x) => x.hasLine && x.turn !== null);
    const turns = lines.map((x) => x.turn!);
    // A name that no place beside a line has the room for has a row of its own, and says its turn itself.
    const lined = isNarrow ? [] : [...lines];
    for (let i = firstCut(lined.map(noteOf), s, l.t); i >= 0; i = firstCut(lined.map(noteOf), s, l.t)) lined.splice(i, 1);
    const others = p.helpers.filter((x) => !lined.includes(x));
    return [
      ...(p.headline === null ? [] : wrapped(p.headline, l.t).map((x) => row([bold(x)], 'agent_state'))),
      ...caption().map((x) => row(x, 'cost_per_turn')),
      ...(p.turns.length === 0 ? [] : [...(isNarrow ? [] : [blank()]), ...barRows(partsOf(p.turns), turns, l.t, l.rows, look).map((x) => lit(x, barMarks(s, l.t), 'cost_per_turn'))]),
      ...(p.none === null ? [] : [...(p.caption !== null && !isNarrow ? [blank()] : []), ...wrapped(p.none, l.t).map((x) => row([dim(x)]))]),
      // The lines' first row stands between them and the chart, else a blank.
      ...(lined.length === 0 && others.length > 0 ? [blank()] : []),
      ...noteLines(lined.map(noteOf), s, l.t).map((x) => lit(x.line, x.marks, 'agent_state')),
      ...others.flatMap(helper),
      ...(p.more === null ? [] : wrapped(p.more, Math.max(0, l.t - MARK)).map((x) => row([none, dim(x)]))),
    ];
  };

  const headRoom = (title: string, end: string | null): number => Math.max(0, l.words - width(title) - APART - (end === null ? 0 : width(end) + 1) - PRESS);
  /** A group's name, its words and its sum; the words go on below where the row is too short, right of the name. */
  const head = (title: string, words: string, end: Seg | null): Line[] =>
    wrapped(words, headRoom(title, end?.text ?? null)).map((x, i) => (i === 0 ? ending([bold(title), seg(' '.repeat(APART)), dim(x)], end ?? seg(''), l.words) : [seg(' '.repeat(width(title) + APART)), dim(x)]));

  /** The commands and how long they run, all in the long form where every name has the room beside it, else in the short one; below its name where that has none either. */
  const background = (all: AgentsPage['background']): Line[] => {
    const title = 'Background';
    const hasRoom = (t: { name: string }, time: string): boolean => width(t.name) <= headRoom(title, time);
    // Two blanks: with one, a name and `42 minutes` read as one text.
    const form = all.every((t) => t.time === null || hasRoom(t, ` ${t.time[0]}`)) ? 0 : 1;
    return all.flatMap((t, i) => {
      const time = t.time?.[form] ?? null;
      const isBeside = time !== null && hasRoom(t, time);
      return [...head(i === 0 ? title : ' '.repeat(title.length), t.name, isBeside ? dim(time) : null), ...(time === null || isBeside ? [] : [ending([], dim(time), l.words)])];
    });
  };

  const mate = (m: Mate): Item[] => {
    const cost = bold(m.cost ?? '');
    if (l.n !== null) {
      const model = clip(m.model, MODEL - 1);
      const context = m.context === null ? [] : [seg(m.context.padStart(CONTEXT)), dim(IN_CONTEXT)];
      const cells = [mateMark[m.state], bold(m.name), seg(' '.repeat(l.n + 1 - width(m.name))), dim(model), seg(' '.repeat(MODEL - width(model))), seg(m.word.padEnd(WORD)), ...context];
      return [row(ending(cells, cost, l.words), 'teammate_state')];
    }
    const room = Math.max(0, l.words - (MARK + 1 + width(cost.text) + PRESS));
    const isBeside = width(m.name) + APART + width(m.word) <= room;
    const under = [...(isBeside ? [] : [m.word]), ...(m.model === '' ? [] : [m.model]), ...(m.context === null ? [] : [`${m.context}${IN_CONTEXT}`])].join(', ');
    const first = isBeside
      ? [row(ending([mateMark[m.state], bold(m.name), seg(' '.repeat(APART)), seg(m.word)], cost, l.words), 'teammate_state')]
      : nameRows(mateMark[m.state], m.name, room, 'teammate_state', (x) => ending(x, cost, l.words));
    return [...first, ...wrapped(under, Math.max(0, l.words - MARK)).map((x) => row([none, dim(x)]))];
  };

  /** The teammates without a row; what they cost stands below the words where they leave it no room. */
  const counted = (more: { words: string; cost: string | null }): Line[] => {
    const cost = dim(more.cost ?? '');
    const isBeside = MARK + width(more.words) + APART + width(cost.text) + PRESS <= l.words;
    if (isBeside) return [ending([none, dim(more.words)], cost, l.words)];
    const words = wrapped(more.words, Math.max(0, l.words - MARK)).map((x): Line => [none, dim(x)]);
    return cost.text === '' ? words : [...words, ending([], cost, l.words)];
  };

  const team = (t: NonNullable<AgentsPage['team']>): Item[] => {
    const words = t.total === null ? [t.words] : t.total.map((x) => `${t.words}, ${x}`);
    const cost = t.cost === null ? null : bold(t.cost);
    const fits = words.find((x) => width(x) <= headRoom('Team', t.cost));
    const w = Math.max(0, l.words - MARK);
    const first = fits !== undefined ? head('Team', fits, cost) : [ending([bold('Team')], cost ?? seg(''), l.words), ...wrapped(words.find((x) => width(x) <= w) ?? words[0]!, w).map((x): Line => [none, dim(x)])];
    return [...first.map((x) => row(x, 'team_cost')), ...t.rows.flatMap(mate), ...(t.more === null ? [] : counted(t.more).map((x) => row(x, 'team_cost')))];
  };

  /** The failed ones of a run in colour too, where the words have not been broken. */
  const reddened = (line: Line, failed: string | null): Line =>
    line.flatMap((x) => {
      const i = failed === null || x.dim !== true ? -1 : x.text.lastIndexOf(failed);
      return i < 0 ? [x] : [dim(x.text.slice(0, i)), seg(failed!, { color: colours.crit }), dim(x.text.slice(i + failed!.length))].filter((y) => y.text !== '');
    });

  const run = (r: AgentsPage['runs'][number], title: string): Item[] =>
    head(title, r.words, r.cost === null ? null : bold(r.cost)).map((x, i): Item => {
      const line = reddened(x, r.failed);
      if (i > 0 || actions === undefined || Button === undefined) return row(line, 'workflow_failed');
      return { el: <Box key="workflow_failed">{pressRow(line, l.words, input.palette, { ...el, Button }, `agents-run-${r.run}`, () => actions.open(r.run))}</Box> };
    });

  const servers = (x: NonNullable<AgentsPage['servers']>): Item[] => {
    const marks: Record<string, Seg> = { login: coloured('◆', colours.warn), failed: coloured('✗', colours.crit) };
    const lines = x.lines.flatMap((y) => wrapped(y.text, Math.max(0, l.words - MARK)).map((t, i): Line => [i === 0 ? (marks[y.state] ?? coloured('■', colours.warn)) : none, bold(t)]));
    if (actions === undefined || Button === undefined) return lines.map((y) => row(y, 'mcp_calls'));
    const { label, short, text: fills } = x.button;
    const button = (w: number): RenderElement[] => buttonRows([{ id: 'do', label, short, press: () => actions.fill(fills) }], w, input.palette, { ...el, Button }, 'agents-page');
    const last = lines.at(-1)!;
    const room = l.words - lineWidth(last) - BUTTON;
    // On its row where it fits, else below.
    if (width(label) + 2 <= room) {
      return [...lines.slice(0, -1).map((y) => row(y, 'mcp_calls')), { el: <Box flexDirection="row">{textRow([...last, seg(' '.repeat(BUTTON))], el, 'mcp_calls')}{button(room)}</Box> }];
    }
    return [...lines.map((y) => row(y, 'mcp_calls')), ...button(l.words).map((y): Item => ({ el: <Box flexDirection="row">{y}</Box> }))];
  };

  /** The team, the runs, what runs in the background, the servers and the line to them all; a row before each of them. */
  const groups = (): Item[] => {
    const out: Item[] = [];
    if (p.team !== null) out.push(blank(), ...team(p.team));
    if (p.runs.length > 0 || p.background.length > 0) out.push(blank());
    p.runs.forEach((r, i) => out.push(...run(r, i === 0 ? 'Workflow' : ' '.repeat(8))));
    if (p.runsMore !== null) out.push(...head(' '.repeat(8), p.runsMore, null).map((x) => row(x, 'workflow_failed')));
    out.push(...background(p.background).map((x) => row(x)));
    if (p.backgroundMore !== null) out.push(...head(' '.repeat(10), p.backgroundMore, null).map((x) => row(x)));
    let gap = blank();
    if (p.servers !== null) {
      out.push(gap, ...servers(p.servers));
      const isOurs = actions !== undefined && input.filled === p.servers.button.text;
      gap = isOurs ? row([seg(clip(FILLED, l.words), { color: OK })]) : blank();
    }
    if (p.list !== null) {
      const w = Math.max(0, l.words - PRESS);
      const line = [dim(clip(p.list.find((x) => width(x) <= w) ?? p.list[1], w))];
      out.push(gap, actions === undefined || Button === undefined ? row(line, 'agent_workflows') : { el: <Box key="agent_workflows">{pressRow(line, l.words, input.palette, { ...el, Button }, 'agents-list', actions.list)}</Box> });
    }
    return out;
  };

  const first = l.form === 'narrow' ? [] : [blank()];
  if (l.form !== 'beside') {
    return (
      <Box flexDirection="column" paddingLeft={1}>
        {spared([...first, ...chart(), ...groups()], input.height).map((x) => x.el)}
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
      {column('agents-left', l.t, [...first, ...chart()])}
      <Box width={GAP} flexShrink={0} />
      {column('agents-right', l.words, groups())}
    </Box>
  );
}
