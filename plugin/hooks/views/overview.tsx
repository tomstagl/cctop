// The Overview view: Console (PRD dashboard-v2 §4) drawn from `cctop query
// dashboard` (src/dashboard.rs, schema 2) the way the TUI draws it
// (src/ui/dashboard.rs): the header line with the phase cell right-aligned,
// six cells — each a keyed Box of plain Buttons sharing one scope and one
// press, the digit the engine's own chrome — the act line as a target of its
// own with `a: advisor` at the right, the rule line naming the open body with
// `0: home`, then the open body's rows. The pane has four colours and no hex
// (views/frame.tsx), so a slice's series step is carried by weight and by the
// alternating fill glyph alone.
//
// Before the binary answers, the engine's own header and a waiting line; on a
// binary whose object is not schema 2, one line naming the cctop this pane
// needs (FR-16). Inline placement (the classic renderer's few rows above the
// prompt) is the strip: the status line, the coach's L1 line, the act line.
import type { ElementTable, RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { DETAILS, TESTED_WITH, detailOf, failedBeforeAnswer, isSupported, usageRows, type Model, type Placement, type TurnState } from '../model';
import { coachOf, type CoachActions } from './coach';
import { DASH, ageCountdown, ageLong, agesOf, at, isMissing, shownClock, stringAt } from './format';
import { ACCENT, THEME, clip, dim, fit, join, seg, textRow, width, lineWidth, type Line, type Seg } from './frame';
import { PALETTES, overviewOf, renderOverviewCharts, type ChartElements, type Pictures } from './overview-charts';
import { bandOf, pageOf, renderPage, type Page } from './overview-page';

/** The elements a view draws with, as `$.ui.resolve(e)` answers them. */
export type ViewElements = Pick<ElementTable<'terminal'>, 'Box' | 'Text'>;

export const NEEDS_BINARY = 'needs the cctop binary';

/** The dashboard object's schema this pane draws; an older binary sends 1. */
export const SCHEMA = 2;

/** Three cells per row from this many body columns; two below (the prototype's ladder). */
export const THREE_CELLS = 80;
/** A cell's middle form from this many cells wide; the short one below. */
export const MID_CELL = 28;
/** The act line's right-aligned `a: advisor` from this width. */
export const ACT_TAIL = 66;
/** The act line's full copy from this width; the short one below. */
export const ACT_FULL = 72;

/** The four palette colours a view may name. */
export type Color = 'green' | 'yellow' | 'red' | 'cyan';

export type Badge = { label: 'bin' | 'shim' | 'hooks'; on: boolean; text?: string };

export type Header = {
  status: TurnState;
  turn: number;
  elapsed: string;
  model: string;
  mode: string | null;
  effort: string;
  badges: Badge[];
};

const STATUS_MARK: Record<TurnState, string> = { busy: '●', idle: '○', waiting: '◆' };
const STATUS_PILL: Record<TurnState, string> = { busy: 'BUSY', idle: 'IDLE', waiting: 'WAITING' };

function turnElapsedMs(model: Model, now: number): number | null {
  return model.turn.startedAt === null || model.turn.state === 'idle' ? null : Math.max(0, now - model.turn.startedAt);
}

/** The engine's own header: what the pane knows before the binary answers. */
export function header(model: Model, now: number): Header {
  const summary = model.query.summary;
  const elapsed = turnElapsedMs(model, now);
  return {
    status: model.turn.state,
    turn: model.turn.number,
    // Only while a turn runs, so seconds: the pane's ages follow one rule.
    elapsed: elapsed === null ? DASH : ageLong(agesOf(model), elapsed),
    model: model.modelName ?? stringAt(summary, 'session', 'model') ?? DASH,
    mode: stringAt(summary, 'session', 'permission_mode'),
    effort: stringAt(summary, 'session', 'effort') ?? DASH,
    badges: [
      { label: 'bin', on: model.binary === 'present' },
      // Limits come from the status-line shim alone, so their presence is its.
      { label: 'shim', on: at(summary, 'limits') !== undefined && !isMissing(summary, 'limits') },
      // TESTED_WITH names the Claude Code version the `$` contract was
      // checked against (pane.tsx re-exports it; scripts/check-plugin-types.sh
      // catches drift), shown here whether or not the hooks are installed.
      { label: 'hooks', on: at(summary, 'hooks_installed') === true, text: `hooks ${TESTED_WITH}` },
    ],
  };
}

function statusPill(status: TurnState): Line {
  const text = `${STATUS_MARK[status]} ${STATUS_PILL[status]}`;
  if (status === 'busy') return [seg(text, { color: THEME.green, bold: true })];
  if (status === 'waiting') return [seg(text, { color: THEME.yellow, bold: true })];
  return [dim(text)];
}

/** The `bin · shim · hooks 2.1.273` badges, the on ones green. */
export function badgesLine(badges: Badge[]): Line {
  return join(
    badges.map((b) => [b.on ? seg(b.text ?? b.label, { color: THEME.green }) : dim(b.text ?? b.label)]),
    seg(' '),
  );
}

// ---------------------------------------------------------------- the object

export type Cell = { key: string; id: string; opens: string; label: Seg[]; mid: Seg[]; short: Seg[] };
export type Act = { key: string; opens: string; line: Seg[]; short: Seg[]; tag: string; nudge: string | null; blocked: boolean; acting: boolean };
export type Slice = { label: string; tokens: number; step: number };
export type Body = { key: string; id: string; title: string; keys: string; rows: Seg[][]; slices: Slice[] };
export type Dashboard = {
  schema: number;
  headerLine: string;
  /** The header's workspace items (`header.workspace`), priority order, inside `headerLine`; dropped from the right to fit. */
  workspace: string[];
  /** The amber hooks badge (`header.hooks`, `hooks: 7 new`) between the facts and the phase; null when the install is current. */
  hooksBadge: string | null;
  /** The data rules (`header.rules`, `ZDR HIPAA rules`) read from the pane's own `$.session.info()`, beside the hooks badge; null when none is listed. */
  rulesBadge: string | null;
  /** The header's second row, the workflow strip, while a run is live (`header.workflow`); null otherwise. */
  workflow: Seg[] | null;
  phase: { glyph: string; word: string; elapsed: string; tokens: string[] };
  cells: Cell[];
  act: Act;
  bodies: Body[];
  /** Nudges are shown this session; false on the control arm of the coach's own measurement (`cctop run --coach off|auto`). */
  exposed: boolean;
  lines: { l1: string; l2: string };
  /** The session's model id, turn and length (`header.model`, `header.turn`, `header.elapsed`): the view bar's right end. */
  facts: { model: string; turn: number | null; elapsed: string };
};

/** A tone as the binary tags it, to the pane's segment style: the series
 * steps by weight (the pane has no ramp — dim, plain, bold). */
function toned(text: string, tone: unknown): Seg {
  switch (tone) {
    case 'dim':
    case 's0':
      return dim(text);
    case 'accent':
      return seg(text, { color: ACCENT });
    case 'ok':
      return seg(text, { color: THEME.green });
    case 'warn':
      return seg(text, { color: THEME.yellow });
    case 'crit':
      return seg(text, { color: THEME.red });
    case 'bold':
    case 's2':
      return seg(text, { bold: true });
    default:
      return seg(text);
  }
}

function segsOf(v: unknown): Seg[] {
  if (!Array.isArray(v)) return [];
  return v.map((s) => toned(stringAt(s, 'text') ?? '', at(s, 'tone'))).filter((s) => s.text !== '');
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((t): t is string => typeof t === 'string') : [];
}

/** The `schema` of a dashboard object, or null when there is none yet. */
export function schemaOf(query: unknown): number | null {
  if (query === null || typeof query !== 'object') return null;
  const s = at(query, 'schema');
  return typeof s === 'number' ? s : null;
}

/** The dashboard object as the pane reads it, or null before the binary answered or on another schema. */
export function dashboardOf(query: unknown): Dashboard | null {
  if (schemaOf(query) !== SCHEMA) return null;
  const cells = at(query, 'cells');
  const bodies = at(query, 'bodies');
  const act = at(query, 'act');
  if (!Array.isArray(cells) || !Array.isArray(bodies) || act === null || typeof act !== 'object') return null;
  const phase = at(query, 'header', 'phase');
  return {
    schema: SCHEMA,
    headerLine: stringAt(query, 'header', 'line') ?? '',
    workspace: strings(at(query, 'header', 'workspace')),
    hooksBadge: stringAt(query, 'header', 'hooks') ?? null,
    rulesBadge: stringAt(query, 'header', 'rules') ?? null,
    workflow: Array.isArray(at(query, 'header', 'workflow')) ? segsOf(at(query, 'header', 'workflow')) : null,
    phase: {
      glyph: stringAt(phase, 'glyph') ?? '○',
      word: stringAt(phase, 'word') ?? '',
      elapsed: stringAt(phase, 'elapsed') ?? DASH,
      tokens: strings(at(phase, 'tokens')),
    },
    cells: cells.map((c) => ({
      key: stringAt(c, 'key') ?? '',
      id: stringAt(c, 'id') ?? '',
      opens: stringAt(c, 'opens') ?? '',
      label: segsOf(at(c, 'label')),
      mid: segsOf(at(c, 'mid')),
      short: segsOf(at(c, 'short')),
    })),
    act: {
      key: stringAt(act, 'key') ?? 'a',
      opens: stringAt(act, 'opens') ?? 'advisor',
      line: segsOf(at(act, 'line')),
      short: segsOf(at(act, 'short')),
      tag: stringAt(act, 'tag') ?? '',
      nudge: stringAt(act, 'nudge'),
      blocked: at(act, 'blocked') === true,
      acting: at(act, 'acting') === true,
    },
    bodies: bodies.map((b) => ({
      key: stringAt(b, 'key') ?? '',
      id: stringAt(b, 'id') ?? '',
      title: stringAt(b, 'title') ?? '',
      keys: stringAt(b, 'keys') ?? '',
      rows: Array.isArray(at(b, 'rows')) ? (at(b, 'rows') as unknown[]).map(segsOf) : [],
      slices: Array.isArray(at(b, 'slices'))
        ? (at(b, 'slices') as unknown[]).map((s) => ({
            label: stringAt(s, 'label') ?? '',
            tokens: typeof at(s, 'tokens') === 'number' ? (at(s, 'tokens') as number) : 0,
            step: typeof at(s, 'step') === 'number' ? (at(s, 'step') as number) : 0,
          }))
        : [],
    })),
    exposed: at(query, 'exposed') !== false,
    lines: { l1: stringAt(query, 'lines', 'l1') ?? '', l2: stringAt(query, 'lines', 'l2') ?? '' },
    facts: {
      model: stringAt(query, 'header', 'model') ?? '',
      turn: typeof at(query, 'header', 'turn') === 'number' ? (at(query, 'header', 'turn') as number) : null,
      elapsed: stringAt(query, 'header', 'elapsed') ?? '',
    },
  };
}

/** `claude-opus-5-5` → `Opus 5.5`, `claude-sonnet-4-5-20250929` → `Sonnet 4.5`; any other id as it is. */
export function modelName(id: string): string {
  const parts = id.replace(/^claude-/, '').split('-');
  if (parts.length > 1 && /^\d{8}$/.test(parts.at(-1) ?? '')) parts.pop();
  const [family, ...version] = parts;
  if (family === undefined || !/^[a-z]+$/.test(family) || version.length === 0 || !version.every((v) => /^\d+$/.test(v))) return id;
  return `${family.charAt(0).toUpperCase()}${family.slice(1)} ${version.join('.')}`;
}

/** The view bar's right end (POC 7): `Opus 5.5 · turn 14 · 41m`, from the dashboard's header, else what the engine knows. */
export function barFacts(model: Model): string {
  const d = dashboardOf(model.query.dashboard);
  const id = d?.facts.model || model.modelName || '';
  const turn = d?.facts.turn ?? (model.turn.number > 0 ? model.turn.number : null);
  const parts = [id === '' ? '' : modelName(id), turn === null ? '' : `turn ${turn}`, d?.facts.elapsed ?? ''].filter((p) => p !== '');
  // A screen reader reads a lone `·` as a token: commas there.
  return parts.join(model.sessionFacts?.isScreenReader === true ? ', ' : ' · ');
}

/** The line the pane draws on a binary whose object is another schema (FR-16). */
export function schemaMismatch(schema: number): string {
  return `cctop ${schema < SCHEMA ? '0.6.0 or newer' : 'newer than this pane'} needed: the binary sends dashboard schema ${schema}, this pane draws ${SCHEMA} — brew upgrade cctop && claude plugin update cctop@cctop`;
}

// -------------------------------------------------------------- the surface

export type OverviewActions = {
  /** A cell's, the act line's or `0 home`'s press: open that body in place. */
  open(id: string): void;
  /** `? keys` pressed: expand the rule line into the key map, or collapse it. */
  keys(keys: boolean): void;
  /** A turn number pressed under one of the overview's per-turn charts: show that turn's readout. */
  readout(chart: string, turn: number): void;
  /** The nudge's `open in Coach`, or the band's `Why?`, pressed: the Coach view. */
  coach?(): void;
  /** The band's buttons (#79): the coach's own, so a fill never sends and never replaces a draft. */
  nudge?: Pick<CoachActions, 'fill' | 'snooze'>;
};

/** What body 1 draws its charts with: the full element table (Raster, Image) and the pictures pane.tsx rendered. */
export type OverviewCharts = { el: ChartElements; pictures: Pictures };

/** What the pane's keys are, when the rule line is expanded: the hotkeys, and the pointer. */
export const PANE_KEYS = '1-6 a 0 body  ·  click a cell, the act line or home  ·  the view bar for the other views';

/** The elements the Overview draws with: the views' Box and Text, plus Button for the targets. */
export type OverviewElements = Pick<ElementTable<'terminal'>, 'Box' | 'Text' | 'Button'>;

/** The header facts with as many workspace items as leave the facts before them and those items within `room`; what follows the items is cut by the clip. The binary's `dashboard::fit_workspace`, character for character. */
export function fitWorkspace(facts: string, items: string[], room: number): string {
  if (items.length === 0) return facts;
  const mid = ` · ${items.join(' · ')}`;
  const at = facts.lastIndexOf(mid);
  if (at < 0) return facts;
  const base = facts.slice(0, at);
  const after = facts.slice(at + mid.length);
  for (let n = items.length; n >= 0; n--) {
    const out = base + items.slice(0, n).map((i) => ` · ${i}`).join('');
    if ([...out].length <= room || n === 0) return out + after;
  }
  return facts;
}

/** The facts keep at least this many cells for the hooks badge to show (the TUI's `MIN_FACTS_WITH_BADGE`). */
const MIN_FACTS_WITH_BADGE = 12;

/** Row 1: ` cctop`, the session facts dim, the phase cell right-aligned in its colour. */
function headerLine(d: Dashboard, columns: number): Line {
  const facts = d.headerLine.replace(/^cctop\s+/, '');
  const phaseText = clip(`${d.phase.glyph} ${d.phase.word} ${d.phase.elapsed}`, Math.min(40, Math.max(0, columns - 10)));
  const roomFor = (b: string): number => columns - 8 - width(phaseText) - 2 - (b === '' ? 0 : width(b) + 2);
  // Too narrow to leave the facts MIN_FACTS_WITH_BADGE cells: the badge goes first, the phase cell stays.
  // The hooks badge and the data rules, two cells apart (the TUI's `header_badge`).
  const both = [d.hooksBadge, d.rulesBadge].filter((b): b is string => b !== null).join('  ');
  const badge = both !== '' && roomFor(both) >= MIN_FACTS_WITH_BADGE ? both : '';
  const badgeRoom = badge === '' ? 0 : width(badge) + 2;
  const factsRoom = Math.max(0, roomFor(badge));
  const factsText = clip(fitWorkspace(facts, d.workspace, factsRoom), factsRoom);
  const padCells = Math.max(0, columns - 8 - width(factsText) - width(phaseText) - badgeRoom);
  const phaseStyle: Omit<Seg, 'text'> =
    d.phase.glyph === '◆' ? { color: THEME.yellow, bold: true } : d.phase.glyph === '○' ? { dim: true, bold: true } : { color: THEME.green, bold: true };
  return [seg(' cctop  ', { color: ACCENT, bold: true }), dim(factsText), seg(' '.repeat(padCells)), ...(badge === '' ? [] : [seg(`${badge}  `, { color: THEME.yellow })]), seg(phaseText, phaseStyle)];
}

/** The cell text form for the width: wide at ≥ 80 columns, mid at cells ≥ 28, short below. */
export function cellForm(columns: number, cellWidth: number): (c: Cell) => Seg[] {
  if (columns >= THREE_CELLS) return (c) => c.label;
  if (cellWidth >= MID_CELL) return (c) => c.mid;
  return (c) => c.short;
}

// A cell: a keyed Box of plain Buttons sharing one scope and one press —
// the first carries the hotkey (the engine draws `1: ctx 35%`), the rest of
// the label and the padding are Buttons too, so the whole area presses and
// lights (FR-13). The open body's cell is Text in `ok`, bold: the one state
// that is not a target. Without Buttons (a test's bare elements, the inline
// strip) every part is Text and the digit is drawn as the engine would.
function cellBox(c: Cell, text: Seg[], cw: number, active: boolean, el: OverviewElements, actions: OverviewActions | undefined): RenderElement {
  const { Box, Button } = el;
  // `1: ` is the engine's; the text has the rest of the cell, cut a cell
  // short so the gap to the next cell survives (the TUI's `cw - 4`), the
  // gap a Button of one space so the whole area presses.
  const body = [...fit(text, Math.max(1, cw - 4)), seg(' ')];
  const first = body[0] ?? seg('');
  const rest = body.slice(1);
  if (actions === undefined || active) {
    const style: Omit<Seg, 'text'> = active ? { color: THEME.green, bold: true } : { color: ACCENT, bold: true };
    const line: Line = [seg(`${c.key}: `, style), ...(active ? body.map((s) => ({ text: s.text, color: THEME.green, bold: true })) : body)];
    return textRow(line, el, `cell_${c.id}`);
  }
  const scope = `cctop-cell-${c.id}`;
  const press = () => actions.open(c.opens);
  return (
    <Box key={`cell_${c.id}`} flexDirection="row" hover={{ scope }}>
      <Button key={`cell-${c.id}`} label={first.text} hotkey={c.key} plain dimColor={first.dim === true} onPress={press} />
      {rest.map((s, i) => (
        <Button key={`cell-${c.id}-${i}`} label={s.text} plain dimColor={s.dim === true} onPress={press} />
      ))}
    </Box>
  );
}

/** Rows 2–4: the cells, three per row at ≥ 80 columns, two below. */
function cellRows(d: Dashboard, open: string, columns: number, el: OverviewElements, actions: OverviewActions | undefined): RenderElement[] {
  const { Box } = el;
  const perRow = columns >= THREE_CELLS ? 3 : 2;
  const cw = Math.floor(Math.max(0, columns - 2) / perRow);
  const form = cellForm(columns, cw);
  const out: RenderElement[] = [];
  for (let i = 0; i < d.cells.length; i += perRow) {
    const cells = d.cells.slice(i, i + perRow).map((c) => (
      <Box width={cw} flexShrink={0}>
        {cellBox(c, form(c), cw, c.opens === open, el, actions)}
      </Box>
    ));
    out.push(
      <Box key={`cells_${i}`} flexDirection="row">
        {textRow([seg(' ')], el)}
        {cells}
      </Box>,
    );
  }
  return out;
}

/** Word-wrap segments into rows of at most `columns` cells, breaking at spaces (FR-7). */
export function wrap(segs: Seg[], columns: number, indent: number): Line[] {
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
        const trimmed = word.replace(/^ +/, '');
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

// Row 5: the act line, the whole of it a target (a keyed Box of plain
// Buttons in the advisor's scope) with `a: advisor` right-aligned at
// ACT_TAIL columns; wrapped onto a second row rather than cut.
function actRows(d: Dashboard, open: string, columns: number, el: OverviewElements, actions: OverviewActions | undefined): RenderElement[] {
  const { Box, Button } = el;
  const text = columns >= ACT_FULL ? d.act.line : d.act.short;
  const segs: Seg[] = [dim(' '), ...text];
  if (d.act.tag !== '' && columns >= ACT_FULL) segs.push(dim(`  ${d.act.tag}`));
  if (d.act.acting) segs.push(dim(' · acting…'));
  const tailWidth = columns >= ACT_TAIL ? 'a: advisor '.length : 0;
  const rows = wrap(segs, Math.max(1, columns - tailWidth - 1), 3).slice(0, 2);
  const active = open === d.act.opens;
  const out: RenderElement[] = [];
  rows.forEach((row, i) => {
    const line = fit(row, Math.max(1, columns - (i === 0 ? tailWidth : 0)));
    if (actions === undefined || active) {
      const tail: Line = i === 0 && tailWidth > 0 ? [seg('a: ', { color: active ? THEME.green : ACCENT, bold: true }), dim('advisor ')] : [];
      out.push(textRow([...line, ...tail], el, i === 0 ? 'advice_saving' : undefined));
      return;
    }
    const scope = 'cctop-cell-advisor';
    const press = () => actions.open(d.act.opens);
    out.push(
      <Box key={i === 0 ? 'advice_saving' : `act_${i}`} flexDirection="row" hover={{ scope }}>
        {line.map((s, j) => (
          <Button key={`act-${i}-${j}`} label={s.text} plain dimColor={s.dim === true} onPress={press} />
        ))}
        {i === 0 && tailWidth > 0 ? <Button key="act-advisor" label="advisor " hotkey="a" plain dimColor onPress={press} /> : null}
      </Box>,
    );
  });
  return out;
}

// Row 6: `─── title ─────── 0: home  ·  ? keys ───`, the home a plain
// Button with hotkey 0 and `? keys` a plain Button that expands the tail
// into the pane's key map (the TUI's `?`); short widths lose `? keys`,
// then the word `home`, as the TUI does.
function ruleRow(body: Body, expanded: boolean, columns: number, el: OverviewElements, actions: OverviewActions | undefined): RenderElement {
  const { Box, Button } = el;
  const home = body.id === 'events';
  const head: Line = [dim('─── '), seg(body.title, { bold: true }), dim(' ')];
  const homeText = '0: home';
  const keysText = expanded ? clip(PANE_KEYS, Math.max(1, columns - lineWidth(head) - 1 - width(homeText) - 5 - 4)) : '? keys';
  let withKeys = expanded || lineWidth(head) + 1 + width(homeText) + 5 + width(keysText) + 4 <= columns;
  let tailWidth = 1 + width(homeText) + (withKeys ? 5 + width(keysText) : 0) + 4;
  let bare = false;
  if (lineWidth(head) + tailWidth > columns) {
    withKeys = false;
    bare = true;
    tailWidth = 1 + 1 + 4;
  }
  const rule = dim('─'.repeat(Math.max(0, columns - lineWidth(head) - tailWidth)));
  const keyStyle: Omit<Seg, 'text'> = { color: home ? THEME.green : ACCENT, bold: true };
  if (actions === undefined || bare) {
    const tail: Line = bare
      ? [seg('0', keyStyle)]
      : [seg('0: ', keyStyle), dim('home'), ...(withKeys ? (expanded ? [dim('  ·  '), dim(keysText)] : [dim('  ·  '), seg('?', { color: ACCENT, bold: true }), dim(' keys')]) : [])];
    return textRow([...head, rule, dim(' '), ...tail, dim(' ───')], el, `rule_${body.id}`);
  }
  const homePart: RenderElement = home ? textRow([seg('0: ', keyStyle), dim('home')], el) : <Button key="cell-home" label="home" hotkey="0" plain dimColor onPress={() => actions.open('events')} />;
  const keysPart: RenderElement[] = withKeys
    ? [textRow([dim('  ·  ')], el), <Button key="rule-keys" label={keysText} plain dimColor onPress={() => actions.keys(!expanded)} />]
    : [];
  return (
    <Box key={`rule_${body.id}`} flexDirection="row">
      {textRow([...head, rule, dim(' ')], el)}
      {homePart}
      {keysPart}
      {textRow([dim(' ───')], el)}
    </Box>
  );
}

/** The engine's own reading (`$.session.usage`): the context and the rate
 * limits on one line — the pane's figures with no binary behind them. */
export function engineUsageLine(model: Model, now: number): Line | null {
  if (model.usage === null) return null;
  // The countdowns by the answer's clock while idle (whole minutes, #72).
  const ages = agesOf(model);
  const rows = usageRows(model.usage, shownClock(model, now), (ms) => ageCountdown(ages, ms)).filter((r) => r.key !== 'cost');
  if (rows.length === 0) return null;
  return [seg(' '), ...join(rows.map((r) => [dim(`${r.label.toLowerCase()} `), seg(r.value)]), dim(' · '))];
}

/** The inline form (the classic renderer's few rows above the prompt): the status line, the engine's usage line, the strip, the act line. */
function renderInline(model: Model, el: ViewElements, columns: number, now: number): RenderElement {
  const { Box } = el;
  const head = header(model, now);
  const rows: RenderElement[] = [
    textRow(
      [...statusPill(head.status), seg(` · turn ${head.turn} · ${head.elapsed} · ${head.model} · ${head.effort}  `), ...badgesLine(head.badges)],
      el,
      'session_status',
    ),
  ];
  const usage = engineUsageLine(model, now);
  if (usage !== null) rows.push(textRow(fit(usage, columns), el, 'context_size'));
  const d = dashboardOf(model.query.dashboard);
  if (d !== null) {
    if (d.lines.l1 !== '') rows.push(textRow([seg(` ${d.lines.l1}`)], el, 'coach_context'));
    rows.push(textRow(fit([dim(' '), ...d.act.short], columns), el, 'advice_saving'));
  }
  return <Box flexDirection="column">{rows}</Box>;
}

/**
 * Body 1 is the overview (mod-pane US-007), what the Overview opens on
 * (spec §5.2, POC 7): the charts of `cctop query overview` at the TUI's
 * sizes, with the pictures pane.tsx rendered for them and the act line (the
 * nudge) pinned under them above the footer; a line until the binary has
 * answered.
 */
function overviewBody(model: Model, el: ViewElements, columns: number, buttons: { el: OverviewElements; actions: OverviewActions; charts?: OverviewCharts } | undefined, pinned: RenderElement[], only?: readonly string[]): RenderElement {
  const { Box } = el;
  const o = overviewOf(model.query.overview);
  if (o === null) {
    // Drawn only when the binary has the verb (an older one draws the
    // dashboard's context rows instead): until it answers, a wait.
    const text = failedBeforeAnswer(model, 'overview') ?? 'waiting for cctop query overview…';
    return (
      <Box flexDirection="column">
        {textRow([dim(` ${text}`)], el, 'body_context')}
        <Box flexDirection="column" paddingLeft={1}>
          {pinned}
        </Box>
      </Box>
    );
  }
  // Without the terminal's table (another surface, a test's bare elements)
  // the pictures are blank boxes; the turn numbers keep Console's Buttons.
  const bare = { ...el, Button: buttons?.el.Button ?? el.Box, Raster: el.Box, Image: el.Box } as unknown as ChartElements;
  const actions = buttons?.actions;
  return renderOverviewCharts(o, columns, {
    palette: model.palette,
    el: buttons?.charts?.el ?? bare,
    ...(buttons?.charts ? { pictures: buttons.charts.pictures } : {}),
    readouts: model.readouts,
    pinned,
    ...(only === undefined ? {} : { only }),
    ...(actions ? { actions: { readout: (chart: string, turn: number) => actions.readout(chart, turn) } } : {}),
  });
}

/** The Overview page (#79), the coach's nudge as a band above it. */
function pageBody(model: Model, d: Dashboard, page: Page, columns: number, el: ViewElements, buttons: { el: OverviewElements; actions: OverviewActions; charts?: OverviewCharts } | undefined): RenderElement {
  // Without the terminal's table the pictures are blank boxes, as in `overviewBody`.
  const bare = { ...el, Button: buttons?.el.Button ?? el.Box, Raster: el.Box, Image: el.Box } as unknown as ChartElements;
  const actions = buttons?.actions;
  const picked = model.readouts.page;
  return renderPage(page, columns, {
    el: buttons?.charts?.el ?? bare,
    ...(buttons?.charts ? { pictures: buttons.charts.pictures } : {}),
    palette: model.palette,
    // The control arm of the coach's own measurement sees no nudge.
    band: d.exposed ? bandOf(coachOf(model.query.coach)) : null,
    strip: d.workflow,
    ...(picked === undefined ? {} : { picked }),
    ...(actions === undefined
      ? {}
      : {
          actions: {
            open: actions.open,
            readout: (turn: number) => actions.readout('page', turn),
            fill: (text: string) => actions.nudge?.fill(text),
            snooze: (rule: string) => actions.nudge?.snooze(rule),
            why: () => actions.coach?.(),
          },
        }),
  });
}

/** What is behind one of the page's numbers: its charts as the overview drew them before #79, or the dashboard's rows; `0: overview` goes back. */
function detailBody(model: Model, d: Dashboard, shown: Body, columns: number, el: ViewElements, buttons: { el: OverviewElements; actions: OverviewActions; charts?: OverviewCharts } | undefined): RenderElement[] {
  const { Box } = el;
  const actions = buttons?.actions;
  const head: Line = [dim('─── '), seg(shown.title, { bold: true }), dim(' ')];
  const back = '0: overview';
  const rule = dim('─'.repeat(Math.max(0, columns - lineWidth(head) - 1 - width(back) - 4)));
  const Button = buttons?.el.Button;
  const out: RenderElement[] = [
    actions === undefined || Button === undefined ? (
      textRow([...head, rule, dim(' '), seg('0: ', { color: ACCENT, bold: true }), dim('overview'), dim(' ───')], el, `rule_${shown.id}`)
    ) : (
      <Box key={`rule_${shown.id}`} flexDirection="row">
        {textRow([...head, rule, dim(' ')], el)}
        <Button key="page-back" label="overview" hotkey="0" plain dimColor onPress={() => actions.open('overview')} />
        {textRow([dim(' ───')], el)}
      </Box>
    ),
  ];
  if (d.workflow !== null) out.push(textRow(fit(d.workflow, columns), el, 'workflow_failed'));
  const detail = detailOf(model);
  if (detail === null) {
    shown.rows.forEach((row, i) => out.push(textRow(row.length === 0 ? [seg('')] : fit(row, columns), el, i === 0 ? `body_${shown.id}` : undefined)));
    return out;
  }
  out.push(overviewBody(model, el, columns, buttons, [], DETAILS[detail]));
  return out;
}

/** The urgency word an act line's tag opens with (`NEXT · turn 8`), and its colour. */
const URGENCY: Record<string, string> = { NOW: THEME.red, NEXT: THEME.yellow, LATER: ACCENT };

/**
 * The coach's nudge under the charts (POC 7): ` NOW ` in its colour,
 * inverse, the nudge's short copy, `[ c  open in Coach ]` at the right — a
 * press opens the Coach view. None while the coach is quiet.
 */
function nudgeRow(d: Dashboard, palette: Palette, columns: number, el: OverviewElements, actions: OverviewActions | undefined): RenderElement | null {
  if (d.act.nudge === null) return null;
  const { Box, Button, Text } = el;
  const word = d.act.tag.split(' · ')[0] ?? '';
  const color = URGENCY[word];
  const badge: Line = color === undefined ? [] : [seg(` ${word} `, { color, inverse: true, bold: true }), seg(' ')];
  const text = d.act.short.filter((s) => s.text.trim() !== '▸');
  const open = '[ c  open in Coach ]';
  // Inside the charts' one-cell margin on either side.
  const w = Math.max(1, columns - 2);
  const room = Math.max(1, w - lineWidth(badge) - (columns >= ACT_TAIL ? width(open) + 2 : 0));
  const line = fit(text.map((s) => ({ ...s, dim: false, bold: false })), room);
  const gap = Math.max(1, w - lineWidth(badge) - lineWidth(line) - width(open));
  if (columns < ACT_TAIL || actions?.coach === undefined) return textRow([...badge, ...line], el, 'advice_saving');
  const coach = actions.coach;
  return (
    <Box key="advice_saving" flexDirection="row">
      {textRow([...badge, ...line, seg(' '.repeat(gap))], el)}
      <Button key="nudge-coach" label="open in Coach" plain onPress={() => coach()}>
        <Text color={PALETTES[palette].accent} bold>
          {open}
        </Text>
      </Button>
    </Box>
  );
}

/** The bodies behind the page's numbers. */
const PAGE_BODIES: readonly string[] = [...Object.keys(DETAILS), 'limits', 'work'];

/**
 * The Overview: the page (#79), or the body behind one of its numbers. On a
 * `cctop` that sends no page, the overview it drew before: a blank row, the
 * charts, the coach's nudge, the footer. Without the overview verb, Console:
 * the header line, the six cells, the act line, the rule line and the open
 * body's rows. Inline placement draws the strip (renderInline).
 */
export function renderOverview(
  model: Model,
  el: ViewElements,
  columns: number,
  placement: Placement,
  now: number,
  buttons?: { el: OverviewElements; actions: OverviewActions; charts?: OverviewCharts },
): RenderElement {
  const { Box } = el;
  if (placement !== 'dock') return renderInline(model, el, columns, now);
  const d = dashboardOf(model.query.dashboard);
  const body: RenderElement[] = [];
  if (d === null) {
    // Before the binary answers, or on another schema: the engine's own
    // header and one line saying what is missing.
    const head = header(model, now);
    body.push(
      textRow(
        [seg(' cctop  ', { bold: true }), seg(`${head.model} · turn ${head.turn} · ${head.elapsed}  `), ...statusPill(head.status), seg('  '), ...badgesLine(head.badges)],
        el,
        'session_status',
      ),
    );
    const usage = engineUsageLine(model, now);
    if (usage !== null) body.push(textRow(fit(usage, columns), el, 'context_size'));
    const schema = schemaOf(model.query.dashboard);
    const text = schema !== null && schema !== SCHEMA ? schemaMismatch(schema) : model.binary === 'missing' ? NEEDS_BINARY : (failedBeforeAnswer(model, 'dashboard') ?? 'waiting for cctop query dashboard…');
    body.push(textRow([dim(` ${text}`)], el, 'advice_saving'));
    return <Box flexDirection="column">{body}</Box>;
  }
  const bel: OverviewElements = buttons?.el ?? { ...el, Button: el.Box as OverviewElements['Button'] };
  const actions = buttons?.actions;
  const page = isSupported(model, 'overview') ? pageOf(model.query.overview) : null;
  if (page !== null) {
    const shown = d.bodies.find((b) => b.id === model.body);
    // Only the numbers on the page open a body: any other id is the page.
    if (shown === undefined || !PAGE_BODIES.includes(shown.id)) return pageBody(model, d, page, columns, el, buttons);
    return <Box flexDirection="column">{detailBody(model, d, shown, columns, el, buttons)}</Box>;
  }
  if (isSupported(model, 'overview')) {
    // Before its first answer, or a `cctop` without a page: the charts as they were.
    body.push(textRow([seg('')], el, 'session_status'));
    // The workflow strip, verbatim, while a run is live.
    if (d.workflow !== null) body.push(textRow(fit(d.workflow, columns), el, 'workflow_failed'));
    const nudge = nudgeRow(d, model.palette, columns, bel, actions);
    body.push(overviewBody(model, el, columns, buttons, nudge === null ? [] : [nudge]));
    return <Box flexDirection="column">{body}</Box>;
  }
  const open = model.body === 'overview' ? 'context' : model.body;
  body.push(textRow(headerLine(d, columns), el, 'session_status'));
  // The workflow strip, verbatim, above the cells while a run is live (the TUI's row 2).
  if (d.workflow !== null) body.push(textRow(fit(d.workflow, columns), el, 'workflow_failed'));
  body.push(...cellRows(d, open, columns, bel, actions));
  const acts = actRows(d, open, columns, bel, actions);
  const shown = d.bodies.find((b) => b.id === open) ?? d.bodies.find((b) => b.id === 'events') ?? d.bodies[0];
  // A binary without the overview verb draws body 1 as it did before it:
  // the dashboard's own context rows.
  body.push(...acts);
  if (shown !== undefined) {
    body.push(ruleRow(shown, model.keys, columns, bel, actions));
    shown.rows.forEach((row, i) => body.push(textRow(row.length === 0 ? [seg('')] : fit(row, columns), el, i === 0 ? `body_${shown.id}` : undefined)));
  }
  return <Box flexDirection="column">{body}</Box>;
}
