// The Tools view: the page of tools-page.tsx (#89), and behind a press of its
// last line, or from a `cctop` that sends no page, the TUI's process table.
// One row per tool from `cctop query tools` (calls, errors, p50, p95, tokens → context), the running tool
// marked `▶` with its elapsed from the engine's own timing (and drawn from
// the engine's stats when the query does not list it yet), then the five
// calls that put the most into the context (`top_ctx`).
import type { RenderElement } from 'claude-code';
import { failedBeforeAnswer, formatTokens, isSupported, percentile, type Model } from '../model';
import { backRow } from './band';
import type { CoachElements } from './coach';
import { DASH, ageLong, agesOf, at, formatShortMs, mark, measured, stringAt, tokensOf, type Measured } from './format';
import { NEEDS_BINARY, type Color, type ViewElements } from './overview';
import { renderToolsPage, toolsPageOf, type ToolsActions } from './tools-page';
import { MAX_ROWS, bodyWidth, line, panel, row, type Cell, type FrameRow } from './table';

const TOP_CTX = 5;
const W = { count: 4, ms: 7, tokens: 6, tool: 12, turn: 3 };

export type ToolRow = {
  name: string;
  calls: number;
  errors: number;
  p50: string;
  p95: string;
  tokens: string;
  /** The elapsed of the running call, null when the tool is not running. */
  running: string | null;
};

export type TopCtx = { tool: string; input: string; turn: string; tokens: string };

// The TUI's error bands: warn at one or two, crit from three.
function errorColor(n: number): Color | undefined {
  return n === 0 ? undefined : n <= 2 ? 'yellow' : 'red';
}

function msOf(m: Measured | null): string {
  return m === null ? DASH : mark(formatShortMs(m.value), m.approx);
}

/** The table rows: the query's tools in its order, the running one marked; prepended from the engine's stats when the query lacks it. */
export function toolRows(model: Model, now: number): ToolRow[] {
  const listed = at(model.query.tools, 'tools');
  const running = model.turn.runningTool;
  // A tool runs inside a turn: seconds, by the one rule of the pane's ages.
  const ages = agesOf(model);
  const rows: ToolRow[] = [];
  for (const t of Array.isArray(listed) ? listed : []) {
    const name = stringAt(t, 'tool');
    if (name === null) continue;
    rows.push({
      name,
      calls: measured(t, 'calls')?.value ?? 0,
      errors: measured(t, 'errors')?.value ?? 0,
      p50: msOf(measured(t, 'p50')),
      p95: msOf(measured(t, 'p95')),
      tokens: tokensOf(measured(t, 'tokens_to_ctx')),
      running: running !== null && running.name === name ? ageLong(ages, now - running.startedAt) : null,
    });
  }
  if (running !== null && !rows.some((r) => r.name === running.name)) {
    const stats = model.tools[running.name];
    const timed = stats !== undefined && stats.durationsMs.length > 0;
    rows.unshift({
      name: running.name,
      calls: stats?.calls ?? 0,
      errors: stats?.errors ?? 0,
      p50: timed ? formatShortMs(percentile(stats.durationsMs, 0.5)) : DASH,
      p95: timed ? formatShortMs(percentile(stats.durationsMs, 0.95)) : DASH,
      tokens: stats === undefined ? DASH : mark(formatTokens(stats.tokensToCtx), true),
      running: ageLong(ages, now - running.startedAt),
    });
  }
  return rows;
}

/** The five top context consumers as `cctop query tools` ranks them. */
export function topCtx(model: Model): TopCtx[] {
  const listed = at(model.query.tools, 'top_ctx');
  const out: TopCtx[] = [];
  for (const c of Array.isArray(listed) ? listed.slice(0, TOP_CTX) : []) {
    const turn = at(c, 'turn');
    out.push({
      tool: stringAt(c, 'tool') ?? DASH,
      input: stringAt(c, 'input') ?? '',
      turn: typeof turn === 'number' ? `t${turn}` : '',
      tokens: tokensOf(measured(c, 'tokens')),
    });
  }
  return out;
}

const HEADER: Cell[] = [
  { text: 'TOOL', dim: true },
  { text: 'N', width: W.count, right: true, dim: true },
  { text: 'ERR', width: W.count, right: true, dim: true },
  { text: 'p50', width: W.ms, right: true, dim: true },
  { text: 'p95', width: W.ms, right: true, dim: true },
  { text: '→CTX', width: W.tokens, right: true, dim: true },
];

function toolCells(r: ToolRow): Cell[] {
  return [
    { text: r.running === null ? r.name : `${r.name} ▶${r.running}`, color: r.running === null ? undefined : 'cyan' },
    { text: String(r.calls), width: W.count, right: true, key: 'tool_calls' },
    { text: String(r.errors), width: W.count, right: true, color: errorColor(r.errors), key: 'tool_errors' },
    { text: r.p50, width: W.ms, right: true, key: 'tool_p50' },
    { text: r.p95, width: W.ms, right: true, key: 'tool_p95' },
    { text: r.tokens, width: W.tokens, right: true, key: 'tokens_to_ctx' },
  ];
}

function topCells(c: TopCtx): Cell[] {
  return [
    { text: c.tool, width: W.tool },
    { text: c.input, dim: true },
    { text: c.turn, width: W.turn, right: true, dim: true },
    { text: c.tokens, width: W.tokens, right: true, key: 'top_ctx' },
  ];
}

/** `skill shell: review ×3` per skill whose commands ran; empty until one did. */
export function skillShellRows(model: Model): string[] {
  const listed = at(model.query.tools, 'skill_shell');
  const out: string[] = [];
  for (const s of Array.isArray(listed) ? listed : []) {
    const skill = stringAt(s, 'skill');
    const n = at(s, 'count');
    if (skill !== null && typeof n === 'number') out.push(`skill shell: ${skill} ×${n}`);
  }
  return out;
}

/** `257 calls` for the frame's summary: the session total, else the listed tools' sum. */
function callsSummary(model: Model): string | undefined {
  const total = measured(model.query.summary, 'tool_calls');
  if (total !== null) return `${total.value} calls`;
  const listed = at(model.query.tools, 'tools');
  if (!Array.isArray(listed) || listed.length === 0) return undefined;
  return `${listed.reduce((n: number, t) => n + (measured(t, 'calls')?.value ?? 0), 0)} calls`;
}

/** What the pane hands the view: the elements with a Button, what a press does, and the rows it has where it knows. */
export type ToolsRoom = { el: CoachElements; actions: ToolsActions; height?: number };

export function renderTools(model: Model, el: ViewElements, columns: number, now: number, room?: ToolsRoom): RenderElement {
  const p = { hotkey: '5', title: 'Tools', summary: callsSummary(model) };
  if (model.binary === 'missing') return panel(p, [line(NEEDS_BINARY, { key: 'tool_calls' })], columns, el);
  // A failed `tools` says so in the table. The answer of a `cctop` that has since been replaced by an older one is no page of it.
  const failed = failedBeforeAnswer(model, 'tools');
  const page = failed === null && isSupported(model, 'tools-page') ? toolsPageOf(model.query['tools-page']) : null;
  if (page !== null && model.toolsBody === 'page') {
    return renderToolsPage(page, columns, {
      el: room?.el ?? el,
      palette: model.palette,
      filled: model.coachFilled,
      isMono: model.charts?.env.noColor === true,
      ...(room === undefined ? {} : { actions: room.actions, ...(room.height === undefined ? {} : { height: room.height }) }),
    });
  }
  const inner = bodyWidth(columns);
  // The header, the `top ctx` title and its rows come out of the cap first.
  const tools = toolRows(model, now).slice(0, MAX_ROWS - 2 - TOP_CTX);
  const top = topCtx(model);
  const rows: FrameRow[] = [row(HEADER, inner)];
  // The running tool is the engine's, not the query's: a failed query still says so.
  if (failed !== null) rows.push(line(failed));
  else if (tools.length === 0) rows.push(line('no tool calls yet'));
  for (const r of tools) rows.push(row(toolCells(r), inner, 'tool_calls'));
  for (const s of skillShellRows(model)) rows.push(line(s));
  if (top.length > 0) rows.push(line('top ctx'));
  for (const c of top) rows.push(row(topCells(c), inner, 'top_ctx'));
  const table = panel(p, rows, columns, el);
  if (page === null || room === undefined) return table;
  const { Box } = el;
  return (
    <Box flexDirection="column">
      {backRow('every tool', 'tools', columns, el, 'rule_tools', { Button: room.el.Button, id: 'tools-back', onPress: room.actions.page })}
      {table}
    </Box>
  );
}
