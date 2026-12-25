// The pane's state and the pure reducer that advances it. Nothing in here
// touches `$`: the hooks in pane.tsx turn engine events into actions, the
// views draw the model. Kept pure so it is testable from plain data.
import type { RenderElement, SessionUsage } from 'claude-code';
import type { LiveAgent } from './agentmap';
import { chartsDecision, type CellPx, type ChartsInfo, type Drawn, type Palette, type Probe } from './charts';
import { motionChoice, type MotionChoice, type MotionEnv } from './motion';

export type TurnState = 'idle' | 'busy' | 'waiting';
export type View = 'coach' | 'overview' | 'tools' | 'agents' | 'files' | 'events' | 'advisor';
export type Placement = 'dock' | 'inline' | 'widget';

/** The seat a render reports, as the views draw it: `inline` and `widget`
 * as given, any other (`full`, since 2.1.337, or a seat added later) as
 * `dock`, which is what the contract asks of an unknown value. */
export function seatOf(placement: string): Placement {
  return placement === 'inline' || placement === 'widget' ? placement : 'dock';
}
export type Binary = 'unknown' | 'present' | 'missing';
/** Whether the engine is drawing the pane: `hidden` once an open pane got
 * no `ui.render` for a while (the /diff panel holds the dock), `unknown`
 * while closed or before the first render after an open. */
export type Visibility = 'unknown' | 'visible' | 'hidden';

/** The Claude Code version this hooks module's `$` contract was checked
 * against (`plugin/.claude/types/claude-code.d.ts`'s own first line);
 * `scripts/check-plugin-types.sh` catches drift, the header badge shows it. */
export const TESTED_WITH = '2.1.353';

/** The narrowest terminal (whole screen, columns) at which the fullscreen
 * renderer docks a pane beside the transcript; below it the pane is drawn
 * inline above the prompt (docs/claude-code-panels.md §4). */
export const MIN_DOCK_COLUMNS = 110;

/** The `cctop query` verbs the pane polls, in the order one tick runs them. */
export const QUERY_VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools-page', 'tools', 'files-page', 'files', 'agents-page', 'agents', 'advisor-page', 'advice', 'events-page', 'events'] as const;
/** Verbs an older `cctop` lacks with nothing lost but a page: the view draws what it drew before, and says nothing. */
export const OPTIONAL_VERBS: readonly QueryVerb[] = ['tools-page', 'files-page', 'agents-page', 'advisor-page', 'events-page'];
/** The newest events the log behind the Events page starts with, and how many more a press adds. */
export const EVENT_ROWS = 50;
/** Verbs a tick skips while a turn runs: they change at turn boundaries, the ticks between turns read them. */
export const IDLE_ONLY_VERBS: readonly QueryVerb[] = ['advice'];
/** The one round a hidden pane runs when a main turn ends (#73): the coach's toasts and notifications and the placed transcript rows come from these. */
export const HIDDEN_VERBS: readonly QueryVerb[] = ['coach', 'summary'];
/** Verbs read only while the pane shows them: the overview's charts are drawn for body 1 of the Overview alone. */
export const SHOWN_ONLY_VERBS: readonly QueryVerb[] = ['overview'];
export type QueryVerb = (typeof QUERY_VERBS)[number];

/** The bodies behind the Overview page's charts (#79), each with the overview's charts it shows (src/pane_draw.rs `Screen`). */
export const DETAILS = {
  context: ['context'],
  cache: ['cache'],
  cost: ['spend', 'cost_per_turn'],
  tools: ['tool_calls'],
} as const satisfies Record<string, readonly string[]>;
export type Detail = keyof typeof DETAILS;
/** The parsed JSON of the last successful `cctop query <verb>`, per verb. */
export type QueryData = Partial<Record<QueryVerb, unknown>>;
/** What a section draws when its verb is not in this binary's `cctop query --help`. */
export const UNSUPPORTED = 'unsupported by this cctop version';

export type RunningTool = { name: string; startedAt: number };

export type ToolStats = {
  calls: number;
  errors: number;
  durationsMs: number[];
  /** Σ ceil(len(result text) / 4): the TUI's `tokens_to_ctx` heuristic. */
  tokensToCtx: number;
};

export type Turn = {
  /** Turns started this session (0 before the first `turn.start`). */
  number: number;
  /** What the session is doing: `session.state` where Claude Code has it, else read off the main loop's turns. */
  state: TurnState;
  /** A `session.state` was heard: it alone sets `state` from then on. */
  isStateReported: boolean;
  /** The session was not idle when this load first heard of it: a turn it did not see start, until that ends. */
  isJoined: boolean;
  /** When the main loop's current turn started; null between turns, and in a turn this load did not see start. */
  startedAt: number | null;
  /** `durationMs` and `reason` of the last `turn.complete`. */
  lastDurationMs: number | null;
  lastReason: string | null;
  /** The most recently started tool call that has not ended. */
  runningTool: RunningTool | null;
  /** Σ durations of the tool calls that ended in this turn (the running one is added at render). */
  toolMs: number;
};

/** What `$.session.info()` said that cctop uses; `transcriptPath` is absent when the engine keeps none. */
export type SessionFacts = {
  transcriptPath?: string;
  platform?: string;
  isScreenReader?: boolean;
  /** Absent: not known; the d.ts says to treat that, and a name not known, as a rule in force. */
  dataRules?: string[];
};

/** What `$.agent.limits()` said: how many agents run at once, how deep they nest, whether they may run in the background. */
export type AgentLimits = { concurrent: number; depth: number; isBackgroundEnabled: boolean };

/**
 * Where the pane's figures come from (#76): one `cctop serve` process, or
 * polling with `cctop query` and why. The marker carries it for `cctop pane status`.
 */
export type Feed = { kind: 'engine' } | { kind: 'poll'; why: 'off' | 'no process.open' | 'no serve' | 'no hello' | 'exited' };

/** What the engine's pictures were drawn for: the pane's body width, for pictures the cell's pixels (#77), the palette, and the page's detail (#79; null: the page). */
export type DrawnFor = { columns: number; cell: CellPx | null; palette: Palette; body: string | null };

export type Model = {
  /** Where the figures come from: the engine, or polling and why. */
  feed: Feed;
  /** Whether the engine's hello said it draws the charts, in either palette (`drawsCharts`; #77, #78). */
  engineDraws: boolean;
  /** The overview's charts as the engine drew them, by picture key; merged from each round's `pictures`. */
  drawn: Readonly<Record<string, Drawn>>;
  /** What `drawn` was drawn for; null before the engine drew. */
  drawnFor: DrawnFor | null;
  /** The pixels a PNG gives one cell, as the last charts pass read them; null before one. */
  cellPx: CellPx | null;
  /** The side of Claude Code's theme: what the charts, their key and the accents are drawn in (#78). */
  palette: Palette;
  /** What the pane knows of picture-or-cells (charts.ts); null until `initCharts` has read the environment. */
  charts: ChartsInfo | null;
  /** What decides whether a changed chart may ease to its new values (motion.ts, #80); null until `initCharts` has read it. */
  motion: MotionEnv | null;
  /** The last `$.session.usage()` answer and when it was read. */
  usage: SessionUsage | null;
  usageAt: number | null;
  /** When the context breakdown was last read for the spool (the debounce's clock); null before one. */
  lastBreakdownAt: number | null;
  /** `$.session.model()`, read once after session.start. */
  modelName: string | null;
  turn: Turn;
  tools: Record<string, ToolStats>;
  compactions: number;
  binary: Binary;
  /** `$.session.id()`, read after session.start and again on every turn and
   * poller tick: `/clear` rotates it in place (a new transcript, the registry
   * entry rewritten) and no session.start says so. */
  sessionId: string | null;
  /** `$.session.info()`, read after session.start and on every turn: the
   * transcript path the poller queries by, and the facts the marker carries.
   * Null before the first read and after `/clear` rotated the id. */
  sessionFacts: SessionFacts | null;
  /** `$.agent.limits()`, read after session.start and on every turn.complete;
   * null before the first read and after `/clear` rotated the id. */
  agentLimits: AgentLimits | null;
  // Precedence between the two sources: the Context and Limits rows come
  // from `usage` (engine-native, live) when it is present, else from
  // `query.summary`; every other figure (tokens & cost breakdown, burn rate,
  // tools, files, agents, advice, events) comes from the query JSON alone.
  query: QueryData;
  /** When the last tick in which a verb answered ended; null before one. */
  queryAt: number | null;
  /** Why each verb's last query failed, until it answers again: the footer
   * names it, and its view says so instead of drawing an empty answer. */
  queryErrors: Partial<Record<QueryVerb, string>>;
  /** The verbs `cctop query --help` lists; null until the poller has read it. */
  verbs: readonly QueryVerb[] | null;
  /** Whether the binary answers several verbs over one load (`cctop query round`). */
  isRoundSupported: boolean;
  /** Whether `cctop query --help` lists `--columns` and `--palette`: the overview then comes with its charts drawn at the pane's width in its palette (#77, #78). */
  isColumnsSupported: boolean;
  view: View;
  open: boolean;
  /** When the pane was last opened (the marker's `openedAt`); null before the first open. */
  openedAt: number | null;
  /** True when the last successful `cctop query` tick is older than 30 s. */
  stale: boolean;
  placement: Placement;
  /** The `version` of plugin.json, read once after session.start; null until then. */
  version: string | null;
  /** The last tree `ui.render` built without throwing: drawn again beneath a render error. */
  lastTree: RenderElement | null;
  /** When session.start ran (the marker's `loadedAt`); null before it. */
  loadedAt: number | null;
  /** What session.start's self-check of the `$` surfaces found: `ok`, or the
   * problems in one line (the marker's `selfCheck`); null before it ran. */
  selfCheck: string | null;
  visibility: Visibility;
  /** Why the pane counts as hidden: no render came after an invalidate (`render`,
   * the /diff panel), or `$.ui.panes()` lists it as not shown or not placed
   * (`panes`); null while it is not hidden. */
  hiddenBy: 'render' | 'panes' | null;
  /** How long the last full poller round took (ms); null before one. */
  lastRoundMs: number | null;
  /** When the engine last asked for the pane's tree; null before the first render. */
  renderedAt: number | null;
  /** `e.props.bodyColumns` of the last render: cells across the body. */
  bodyColumns: number | null;
  /** `e.viewport.columns` of the last render: the whole screen's width; null where unmeasured. */
  viewportColumns: number | null;
  /** The context size at the end of each turn (the last HISTORY_TURNS), for the Context sparkline. */
  contextHistory: number[];
  /** The coach view: which light is open in place (null = the highest light, `none` = every light closed). */
  coachLight: 'context' | 'cache' | 'limits' | 'rework' | 'none' | null;
  /** The coach view: the "Up next" row open in place (its rule id); null = closed. */
  coachNext: string | null;
  /** What the Coach view shows: its page (#88), or all that is behind `Why?`. */
  coachBody: 'page' | 'why';
  /** What the Files view shows: its page (#91), or every file behind it. */
  filesBody: 'page' | 'every';
  /** What the Tools view shows: its page (#89), or the table of every tool behind it. */
  toolsBody: 'page' | 'table';
  /** What the Agents view shows: its page (#90), or the list of every helper, teammate and server behind it. */
  agentsBody: 'page' | 'list';
  /** What the Events view shows: its page (#92), or the log behind it; and how many of the newest events that has. */
  eventsBody: 'page' | 'log';
  eventRows: number;
  /** What the Advisor view shows: its page (#93), or every tip with its evidence behind it. */
  advisorBody: 'page' | 'list';
  /** The text the coach last put in the prompt box (`$.prompt.fill` said it took): the card's "nothing has been sent" line. Cleared by the next turn. */
  coachFilled: string | null;
  /** `id:fired_at_ms` of the nudge last toasted, and the turn it was toasted in (one toast per turn). */
  coachToasted: string | null;
  coachToastTurn: number | null;
  /** The act dialog (`cctop-act`) is open. */
  actOpen: boolean;
  /** The act dialog's selected item (a rule id); null = the first. */
  actSel: string | null;
  /** What the last action in the dialog did, drawn in it (toasts are held while it is open). */
  actNote: string | null;
  /**
   * What the Overview shows: `overview`, the page (#79), or the body behind
   * one of its numbers. On a binary without the overview verb it is
   * Console's open body: `overview` is `context`, `0` events, the way home.
   */
  body: string;
  /** Console's rule line expanded into the key map (`? keys` pressed). */
  keys: boolean;
  /** The overview's picked readout per per-turn chart (chart id → turn), a turn number's press; absent = the latest turn. Cleared by a new turn and by pressing the picked turn again. */
  readouts: Record<string, number>;
  /** The agents view's open workflow run (its id, a `Button` press); null = the page or the list. */
  openRun: string | null;
  /** `$.agent.list()` as last read: what the agent rows' ids are mapped against (agentmap.ts). */
  liveAgents: LiveAgent[];
  /** The agent whose transcript the main view shows (a press, or the render's `view.agentId`); null = the main conversation. */
  viewedAgent: string | null;
};

/** How many turn-end context sizes the model keeps for the sparkline. */
export const HISTORY_TURNS = 24;

export type Action =
  | { type: 'session.start'; at: number; selfCheck?: string }
  | { type: 'turn.start'; at: number }
  | { type: 'turn.complete'; at: number; durationMs: number; reason: string }
  /** `session.stop`: the person's Stop; ends a running turn like turn.complete, with no duration. */
  | { type: 'turn.stop'; at: number }
  /** `session.state`: what the session is doing, raised on a change and again after a reload. */
  | { type: 'session.state'; status: TurnState }
  | { type: 'tool.start'; name: string; at: number }
  // `startedAt` is the matching `tool.start`'s `at`: the hook keeps it in its
  // closure, so concurrent calls of the same tool time themselves apart.
  | { type: 'tool.end'; name: string; startedAt: number; at: number; isError: boolean; resultChars: number }
  | { type: 'session.compact' }
  | { type: 'usage'; usage: SessionUsage; at: number }
  | { type: 'breakdown.read'; at: number }
  | { type: 'session.model'; name: string }
  | { type: 'binary'; binary: Binary }
  | { type: 'session.id'; id: string }
  | { type: 'session.info'; facts: SessionFacts }
  | { type: 'agent.limits'; limits: AgentLimits }
  | { type: 'charts.info'; info: ChartsInfo }
  | { type: 'motion.info'; env: MotionEnv }
  // A probe blit's answer; `fix` is `$.ui.blit`'s stable code when it was denied.
  | { type: 'charts.probe'; probe: Probe; fix?: string }
  // `verbs: null`: unknown again, `cctop query --help` is read at the next tick.
  | { type: 'verbs'; verbs: readonly QueryVerb[] | null; isRoundSupported: boolean; isColumnsSupported?: boolean }
  | { type: 'query'; verb: QueryVerb; data: unknown }
  // A verb's query failed (a non-zero exit, unparsable JSON, its entry in a round's `errors`).
  | { type: 'query.failed'; verb: QueryVerb; error: string }
  // One round's answers: `answers` holds the verbs whose answer changed,
  // `answered` every verb that answered (its error, if any, is cleared).
  | { type: 'round'; answers: QueryData; answered: readonly QueryVerb[]; pictures?: Readonly<Record<string, Drawn | null>>; drawnFor?: DrawnFor }
  // The engine's hello: whether it draws the charts.
  | { type: 'engine.hello'; draws: boolean }
  // The cell's pixels the pictures are drawn at, read by a charts pass.
  | { type: 'charts.cell'; cell: CellPx }
  // Claude Code's theme was read or changed.
  | { type: 'charts.palette'; palette: Palette }
  // How long the last full round took: a slow one stretches the poll interval.
  | { type: 'round.timed'; ms: number }
  // One poller tick ended; `ok` when a verb it called answered.
  | { type: 'tick'; at: number; ok: boolean }
  | { type: 'stale'; stale: boolean }
  // Where the figures come from now: the engine, or polling and why.
  | { type: 'feed'; feed: Feed }
  // The engine asked for the pane's tree: it is being drawn, here and this wide.
  | { type: 'render'; at: number; placement: Placement; bodyColumns: number; viewportColumns: number | null }
  | { type: 'visibility'; visibility: Visibility }
  | { type: 'coach.light'; light: 'context' | 'cache' | 'limits' | 'rework' | 'none' | null }
  // An "Up next" row pressed: opens it, or closes it when it is the open one.
  | { type: 'coach.next'; id: string }
  | { type: 'coach.filled'; text: string | null }
  | { type: 'coach.body'; body: 'page' | 'why' }
  | { type: 'files.body'; body: 'page' | 'every' }
  | { type: 'tools.body'; body: 'page' | 'table' }
  | { type: 'agents.body'; body: 'page' | 'list' }
  | { type: 'events.body'; body: 'page' | 'log' }
  | { type: 'advisor.body'; body: 'page' | 'list' }
  | { type: 'events.earlier' }
  | { type: 'coach.toasted'; key: string; turn: number }
  | { type: 'act.open'; id: string | null }
  | { type: 'act.close' }
  | { type: 'act.select'; id: string }
  | { type: 'act.note'; text: string | null }
  | { type: 'overview.body'; id: string }
  | { type: 'overview.keys'; keys: boolean }
  | { type: 'overview.readout'; chart: string; turn: number }
  | { type: 'agents.run'; run: string | null }
  | { type: 'agents.live'; agents: LiveAgent[] }
  | { type: 'agents.viewed'; id: string | null };

/**
 * The engine's pictures after a round's: merged by key (`null` drops one).
 * Drawn for another width, cell, palette or body, they replace what was there: the engine
 * sends every picture again then. Null when nothing moves.
 */
function drawnAfter(model: Model, pictures: Readonly<Record<string, Drawn | null>> | undefined, drawnFor: DrawnFor | undefined): Pick<Model, 'drawn' | 'drawnFor'> | null {
  if (drawnFor === undefined) return null;
  const same = model.drawnFor !== null && model.drawnFor.columns === drawnFor.columns && JSON.stringify(model.drawnFor.cell) === JSON.stringify(drawnFor.cell) && model.drawnFor.palette === drawnFor.palette && model.drawnFor.body === drawnFor.body;
  const entries = Object.entries(pictures ?? {});
  if (same && entries.length === 0) return null;
  const drawn: Record<string, Drawn> = same ? { ...model.drawn } : {};
  for (const [key, d] of entries) {
    if (d === null) delete drawn[key];
    else drawn[key] = d;
  }
  return { drawn, drawnFor: same ? model.drawnFor : drawnFor };
}

/** The least time between two reads of /context's breakdown for the spool. */
export const BREAKDOWN_DEBOUNCE_MS = 15_000;

/** Whether a breakdown read is due at `now`: none yet, or the debounce has passed. */
export function breakdownDue(model: Model, now: number): boolean {
  return model.lastBreakdownAt === null || now - model.lastBreakdownAt >= BREAKDOWN_DEBOUNCE_MS;
}

export function initialModel(): Model {
  return {
    feed: { kind: 'poll', why: 'no process.open' },
    engineDraws: false,
    drawn: {},
    drawnFor: null,
    cellPx: null,
    palette: 'dark',
    charts: null,
    motion: null,
    usage: null,
    usageAt: null,
    lastBreakdownAt: null,
    modelName: null,
    turn: {
      number: 0,
      state: 'idle',
      isStateReported: false,
      isJoined: false,
      startedAt: null,
      lastDurationMs: null,
      lastReason: null,
      runningTool: null,
      toolMs: 0,
    },
    tools: {},
    compactions: 0,
    binary: 'unknown',
    sessionId: null,
    sessionFacts: null,
    agentLimits: null,
    query: {},
    queryAt: null,
    queryErrors: {},
    verbs: null,
    isRoundSupported: false,
    isColumnsSupported: false,
    view: 'overview',
    open: false,
    openedAt: null,
    stale: false,
    placement: 'dock',
    version: null,
    lastTree: null,
    loadedAt: null,
    selfCheck: null,
    visibility: 'unknown',
    hiddenBy: null,
    lastRoundMs: null,
    renderedAt: null,
    bodyColumns: null,
    viewportColumns: null,
    contextHistory: [],
    coachLight: null,
    coachNext: null,
    coachBody: 'page',
    filesBody: 'page',
    toolsBody: 'page',
    agentsBody: 'page',
    eventsBody: 'page',
    advisorBody: 'page',
    eventRows: EVENT_ROWS,
    coachFilled: null,
    coachToasted: null,
    coachToastTurn: null,
    actOpen: false,
    actSel: null,
    actNote: null,
    body: 'overview',
    keys: false,
    readouts: {},
    openRun: null,
    liveAgents: [],
    viewedAgent: null,
  };
}

const EMPTY_TOOL: ToolStats = { calls: 0, errors: 0, durationsMs: [], tokensToCtx: 0 };

/** The Advisor's list closes with its last tip: the next one opens on the page. */
function closedList(model: Model): Model {
  if (model.advisorBody === 'page') return model;
  const answer = model.query['advisor-page'];
  const tips = answer !== null && typeof answer === 'object' ? (answer as { tips?: unknown }).tips : undefined;
  return Array.isArray(tips) && tips.length === 0 ? { ...model, advisorBody: 'page' } : model;
}

export function reduce(model: Model, action: Action): Model {
  switch (action.type) {
    case 'session.start':
      return {
        ...model,
        loadedAt: action.at,
        selfCheck: action.selfCheck ?? null,
        // After a reload in the middle of a turn, `session.state` arrives while
        // session.start is still checking the surfaces: what it said stands.
        turn: model.turn.isStateReported ? model.turn : { ...model.turn, state: 'idle', startedAt: null, runningTool: null },
      };
    case 'session.state':
      if (model.turn.isStateReported && model.turn.state === action.status) return model;
      return {
        ...model,
        turn: {
          ...model.turn,
          state: action.status,
          isStateReported: true,
          // Only the first state heard can be a turn already under way. Busy with
          // no turn.start later on is a command or a background agent.
          isJoined: action.status !== 'idle' && (model.turn.isStateReported ? model.turn.isJoined : model.turn.startedAt === null),
        },
      };
    case 'turn.start':
      return {
        ...model,
        // A new turn is the latest again: a picked readout gives way to it.
        readouts: {},
        // The draft the coach filled was sent or replaced: its line goes.
        coachFilled: null,
        turn: { ...model.turn, number: model.turn.number + 1, state: model.turn.isStateReported ? model.turn.state : 'busy', isJoined: false, startedAt: action.at, toolMs: 0 },
      };
    case 'turn.complete': {
      // The turn's closing context size, from the engine's last usage read.
      const size = model.usage?.context.tokens;
      const contextHistory = size === undefined ? model.contextHistory : [...model.contextHistory, size].slice(-HISTORY_TURNS);
      return {
        ...model,
        contextHistory,
        turn: {
          ...model.turn,
          // A background agent can outlive the turn: the session is busy until it says so itself.
          state: model.turn.isStateReported ? model.turn.state : 'idle',
          isJoined: false,
          startedAt: null,
          lastDurationMs: action.durationMs,
          lastReason: action.reason,
          runningTool: null,
        },
      };
    }
    case 'turn.stop':
      // No turn under way: nothing to end (and no duration to compute).
      if (model.turn.state === 'idle') return model;
      return { ...model, turn: { ...model.turn, state: model.turn.isStateReported ? model.turn.state : 'idle', isJoined: false, startedAt: null, runningTool: null } };
    case 'tool.start':
      return { ...model, turn: { ...model.turn, runningTool: { name: action.name, startedAt: action.at } } };
    case 'tool.end': {
      const prev = model.tools[action.name] ?? EMPTY_TOOL;
      const durationMs = Math.max(0, action.at - action.startedAt);
      const stats: ToolStats = {
        calls: prev.calls + 1,
        errors: prev.errors + (action.isError ? 1 : 0),
        durationsMs: [...prev.durationsMs, durationMs],
        tokensToCtx: prev.tokensToCtx + Math.ceil(action.resultChars / 4),
      };
      const running = model.turn.runningTool;
      const stillRunning =
        running !== null && !(running.name === action.name && running.startedAt === action.startedAt);
      return {
        ...model,
        tools: { ...model.tools, [action.name]: stats },
        turn: { ...model.turn, runningTool: stillRunning ? running : null, toolMs: model.turn.toolMs + durationMs },
      };
    }
    case 'session.compact':
      return { ...model, compactions: model.compactions + 1 };
    case 'usage':
      // The same figures again: only when they were read moves.
      if (model.usage !== null && sameFigures(model.usage, action.usage)) return { ...model, usageAt: action.at };
      return { ...model, usage: action.usage, usageAt: action.at };
    case 'breakdown.read':
      return { ...model, lastBreakdownAt: action.at };
    case 'session.model':
      return { ...model, modelName: action.name };
    case 'binary':
      return { ...model, binary: action.binary };
    case 'session.info':
      return JSON.stringify(model.sessionFacts) === JSON.stringify(action.facts) ? model : { ...model, sessionFacts: action.facts };
    case 'agent.limits':
      return JSON.stringify(model.agentLimits) === JSON.stringify(action.limits) ? model : { ...model, agentLimits: action.limits };
    case 'charts.info':
      return { ...model, charts: action.info };
    case 'motion.info':
      return { ...model, motion: action.env };
    case 'charts.probe': {
      if (model.charts === null || model.charts.probe === action.probe) return model;
      const { fix: _old, ...rest } = model.charts;
      return { ...model, charts: { ...rest, probe: action.probe, ...(action.fix !== undefined ? { fix: action.fix } : {}) } };
    }
    case 'session.id':
      if (model.sessionId === action.id) return model;
      if (model.sessionId === null) return { ...model, sessionId: action.id };
      // A different id for a known session: `/clear` rotated it, and every
      // figure the pane held describes a session that is over. The engine's
      // own bookkeeping and the query JSON start again (a turn running now
      // is the new session's first); the pane's own state, the binary and
      // its verbs are the process's and stay.
      return {
        ...model,
        sessionId: action.id,
        // The old transcript's path and rules: the next read is the new session's.
        sessionFacts: null,
        agentLimits: null,
        body: 'overview',
        usage: null,
        usageAt: null,
        lastBreakdownAt: null,
        turn: { ...model.turn, number: model.turn.startedAt === null ? 0 : 1, lastDurationMs: null, lastReason: null },
        tools: {},
        compactions: 0,
        query: {},
        queryAt: null,
        queryErrors: {},
        drawn: {},
        drawnFor: null,
        stale: false,
        contextHistory: [],
        coachToasted: null,
        coachToastTurn: null,
        coachNext: null,
        coachBody: 'page',
        filesBody: 'page',
        toolsBody: 'page',
        agentsBody: 'page',
        eventsBody: 'page',
        advisorBody: 'page',
        eventRows: EVENT_ROWS,
        coachFilled: null,
        actSel: null,
        actNote: null,
        readouts: {},
        openRun: null,
        liveAgents: [],
        viewedAgent: null,
      };
    case 'verbs':
      return { ...model, verbs: action.verbs, isRoundSupported: action.isRoundSupported, isColumnsSupported: action.isColumnsSupported ?? model.isColumnsSupported };
    case 'query':
      return closedList({ ...model, query: { ...model.query, [action.verb]: action.data }, queryErrors: without(model.queryErrors, [action.verb]) });
    case 'round': {
      const changed = Object.keys(action.answers) as QueryVerb[];
      const queryErrors = without(model.queryErrors, [...changed, ...action.answered]);
      const pictures = drawnAfter(model, action.pictures, action.drawnFor);
      // Nothing new and no error to clear: the same model, so nothing is drawn again.
      if (changed.length === 0 && queryErrors === model.queryErrors && pictures === null) return model;
      return closedList({ ...model, query: changed.length === 0 ? model.query : { ...model.query, ...action.answers }, queryErrors, ...(pictures ?? {}) });
    }
    case 'engine.hello':
      return model.engineDraws === action.draws ? model : { ...model, engineDraws: action.draws };
    case 'charts.cell':
      return model.cellPx !== null && model.cellPx.w === action.cell.w && model.cellPx.h === action.cell.h ? model : { ...model, cellPx: action.cell };
    case 'charts.palette':
      return model.palette === action.palette ? model : { ...model, palette: action.palette };
    case 'query.failed':
      return model.queryErrors[action.verb] === action.error ? model : { ...model, queryErrors: { ...model.queryErrors, [action.verb]: action.error } };
    case 'round.timed':
      return model.lastRoundMs === action.ms ? model : { ...model, lastRoundMs: action.ms };
    case 'tick':
      return action.ok ? { ...model, queryAt: action.at } : model;
    case 'stale':
      return model.stale === action.stale ? model : { ...model, stale: action.stale };
    case 'feed':
      // Another feed: the engine's pictures are its own, and go with it.
      return JSON.stringify(model.feed) === JSON.stringify(action.feed) ? model : { ...model, feed: action.feed, engineDraws: false, drawn: {}, drawnFor: null };
    case 'render':
      return {
        ...model,
        renderedAt: action.at,
        placement: action.placement,
        bodyColumns: action.bodyColumns,
        viewportColumns: action.viewportColumns,
        visibility: 'visible',
      };
    case 'visibility':
      return model.visibility === action.visibility ? model : { ...model, visibility: action.visibility };
    case 'coach.light':
      return model.coachLight === action.light ? model : { ...model, coachLight: action.light };
    case 'coach.next':
      return { ...model, coachNext: model.coachNext === action.id ? null : action.id };
    case 'coach.body':
      return model.coachBody === action.body ? model : { ...model, coachBody: action.body };
    case 'files.body':
      return model.filesBody === action.body ? model : { ...model, filesBody: action.body };
    case 'tools.body':
      return model.toolsBody === action.body ? model : { ...model, toolsBody: action.body };
    case 'agents.body':
      return model.agentsBody === action.body ? model : { ...model, agentsBody: action.body };
    // The log starts with the newest ones each time.
    case 'events.body':
      return model.eventsBody === action.body ? model : { ...model, eventsBody: action.body, eventRows: EVENT_ROWS };
    case 'advisor.body':
      return model.advisorBody === action.body ? model : { ...model, advisorBody: action.body };
    case 'events.earlier':
      return { ...model, eventRows: model.eventRows + EVENT_ROWS };
    case 'coach.filled':
      return model.coachFilled === action.text ? model : { ...model, coachFilled: action.text };
    case 'act.open':
      return { ...model, actOpen: true, actSel: action.id ?? model.actSel, actNote: null };
    case 'act.close':
      return model.actOpen ? { ...model, actOpen: false, actNote: null } : model;
    case 'act.select':
      return model.actSel === action.id ? model : { ...model, actSel: action.id, actNote: null };
    case 'act.note':
      return model.actNote === action.text ? model : { ...model, actNote: action.text };
    case 'coach.toasted':
      return { ...model, coachToasted: action.key, coachToastTurn: action.turn };
    case 'overview.body':
      return model.body === action.id ? model : { ...model, body: action.id };
    case 'overview.keys':
      return model.keys === action.keys ? model : { ...model, keys: action.keys };
    case 'overview.readout': {
      // A second press on the picked turn lets the latest show again.
      const { [action.chart]: picked, ...rest } = model.readouts;
      return picked === action.turn ? { ...model, readouts: rest } : { ...model, readouts: { ...rest, [action.chart]: action.turn } };
    }
    case 'agents.run':
      return model.openRun === action.run ? model : { ...model, openRun: action.run };
    case 'agents.live':
      return JSON.stringify(model.liveAgents) === JSON.stringify(action.agents) ? model : { ...model, liveAgents: action.agents };
    case 'agents.viewed':
      return model.viewedAgent === action.id ? model : { ...model, viewedAgent: action.id };
  }
}

/**
 * Every key of the Model, labelled: `drawn` when a view, the footer or the
 * view bar reads it (a change needs a render), `books` when only the
 * module's own bookkeeping does (the marker, timers, the debounce). A new
 * key does not compile until it is labelled here; when unsure, `drawn`.
 */
export const MODEL_KEYS: Readonly<Record<keyof Model, 'drawn' | 'books'>> = {
  feed: 'books',
  engineDraws: 'books',
  drawn: 'books',
  drawnFor: 'books',
  cellPx: 'books',
  palette: 'drawn',
  charts: 'drawn',
  motion: 'books',
  usage: 'drawn',
  usageAt: 'books',
  lastBreakdownAt: 'books',
  modelName: 'drawn',
  turn: 'drawn',
  tools: 'drawn',
  compactions: 'drawn',
  binary: 'drawn',
  sessionId: 'drawn',
  sessionFacts: 'drawn',
  agentLimits: 'drawn',
  query: 'drawn',
  queryAt: 'books',
  queryErrors: 'drawn',
  verbs: 'drawn',
  isRoundSupported: 'drawn',
  isColumnsSupported: 'books',
  view: 'drawn',
  open: 'drawn',
  openedAt: 'books',
  stale: 'drawn',
  placement: 'drawn',
  version: 'drawn',
  lastTree: 'books',
  loadedAt: 'books',
  selfCheck: 'books',
  visibility: 'books',
  hiddenBy: 'books',
  lastRoundMs: 'books',
  renderedAt: 'books',
  bodyColumns: 'drawn',
  viewportColumns: 'drawn',
  contextHistory: 'drawn',
  coachLight: 'drawn',
  coachNext: 'drawn',
  coachBody: 'drawn',
  filesBody: 'drawn',
  toolsBody: 'drawn',
  agentsBody: 'drawn',
  eventsBody: 'drawn',
  advisorBody: 'drawn',
  eventRows: 'drawn',
  coachFilled: 'drawn',
  coachToasted: 'books',
  coachToastTurn: 'books',
  actOpen: 'drawn',
  actSel: 'drawn',
  actNote: 'drawn',
  body: 'drawn',
  keys: 'drawn',
  readouts: 'drawn',
  openRun: 'drawn',
  liveAgents: 'drawn',
  viewedAgent: 'drawn',
};

const DRAWN_KEYS = (Object.keys(MODEL_KEYS) as (keyof Model)[]).filter((key) => MODEL_KEYS[key] === 'drawn');

/** Whether going from `before` to `after` changed anything the pane draws: a drawn key holding another value. */
export function needsRender(before: Model, after: Model): boolean {
  if (before === after) return false;
  return DRAWN_KEYS.some((key) => before[key] !== after[key]);
}

// The same JSON value, whatever order the keys of its objects come in: a
// measure and a read of the same moment list them differently.
function sameFigures(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const ka = Object.keys(a);
  const kb = Object.keys(b);
  if (ka.length !== kb.length) return false;
  const ra = a as Record<string, unknown>;
  const rb = b as Record<string, unknown>;
  return ka.every((k) => Object.prototype.hasOwnProperty.call(rb, k) && sameFigures(ra[k], rb[k]));
}

/** Whether a turn of the main loop is under way: one this load saw start, or one it joined in the middle. */
export function turnRunning(model: Model): boolean {
  const { state, startedAt, isJoined } = model.turn;
  return state !== 'idle' && (startedAt !== null || isJoined);
}

/** The status line pinned under the prompt while an open pane is not drawn. */
export const HIDDEN_STATUS = 'cctop pane hidden behind the /diff panel: run /diff to show it';

// What the person is told after an open (the command's reply, the skill's
// one-liner): where the engine put the pane and, when it is not beside the
// transcript, the one thing that gets it there. The engine tells the module
// about the renderer and the width through the first render's props; it
// says nothing when the /diff panel holds the dock, so that case is read
// off a missing render (docs/claude-code-panels.md §5.4).
export function outcomeText(model: Model, viewLabel?: string): string {
  const subject = viewLabel === undefined ? 'cctop pane' : `cctop pane on ${viewLabel}`;
  if (model.visibility !== 'visible') {
    return `${subject} is open but not shown: the /diff panel holds the side dock. Run /diff to hide it and cctop takes its place (needs /tui fullscreen and 110+ columns).`;
  }
  if (model.placement === 'dock') {
    const width = model.bodyColumns === null ? '' : ` (${model.bodyColumns} columns)`;
    return `${subject} docked beside the transcript${width}: click a view in its bar to switch (or ctrl+x tab, then tab and enter), ctrl+x x closes it.`;
  }
  const columns = model.viewportColumns;
  if (columns !== null && columns < MIN_DOCK_COLUMNS) {
    return `${subject} drawn above the prompt: the terminal is ${columns} columns wide, ${MIN_DOCK_COLUMNS} or more dock it beside the transcript.`;
  }
  return `${subject} drawn above the prompt: /tui fullscreen docks it beside the transcript.`;
}

/** Whether a changed chart may move here, and why (motion.ts); not before both decisions are in. */
export function motionOf(model: Model): MotionChoice {
  if (model.charts === null || model.motion === null) return { on: false, why: 'unmeasured' };
  return motionChoice(model.motion, chartsDecision(model.charts).mode);
}

/** Whether the pane shows the overview's charts: Console's body 1, docked. */
export function overviewShown(model: Model): boolean {
  // The Overview view is the charts (POC 7): whatever body Console last had open.
  return model.open && model.view === 'overview' && model.placement === 'dock';
}

/**
 * Whose charts the pane shows: the Overview's, the Coach page's (#88; only a
 * `cctop` that sends a page has one), or nobody's.
 */
export function screenOf(model: Model): 'overview' | 'coach' | null {
  if (overviewShown(model)) return 'overview';
  const page = (model.query.coach as { page?: unknown } | null | undefined)?.page;
  const isShown = model.open && model.view === 'coach' && model.placement === 'dock' && model.coachBody === 'page';
  return isShown && typeof page === 'object' && page !== null ? 'coach' : null;
}

/** The detail the Overview has open, or null: the page, or a body without charts. */
export function detailOf(model: Model): Detail | null {
  return Object.prototype.hasOwnProperty.call(DETAILS, model.body) ? (model.body as Detail) : null;
}

/** Whether `verb` may be polled: unknown until `--help` or the engine's hello is read, then as listed. An optional one waits for that: a binary without it would answer with an error. */
export function isSupported(model: Model, verb: QueryVerb): boolean {
  return model.verbs === null ? !OPTIONAL_VERBS.includes(verb) : model.verbs.includes(verb);
}

// `errors` without `verbs`: the same object when none of them is in it.
function without(errors: Partial<Record<QueryVerb, string>>, verbs: readonly QueryVerb[]): Partial<Record<QueryVerb, string>> {
  if (!verbs.some((verb) => verb in errors)) return errors;
  const out = { ...errors };
  for (const verb of verbs) delete out[verb];
  return out;
}

/** The verbs whose last query failed and that are still asked for, in poll order, each with the first line of its error. */
export function failedVerbs(model: Model): { verb: QueryVerb; error: string }[] {
  return QUERY_VERBS.flatMap((verb) => {
    const error = model.queryErrors[verb];
    // A verb read only while its view shows is not asked for elsewhere: its
    // failure is not this view's.
    const asked = !SHOWN_ONLY_VERBS.includes(verb) || overviewShown(model);
    return error === undefined || !asked ? [] : [{ verb, error: error.split('\n')[0] ?? '' }];
  });
}

/**
 * What a view draws in place of `verb`'s answer when its query failed before
 * it ever answered (an earlier answer is kept and drawn); null otherwise.
 */
export function failedBeforeAnswer(model: Model, verb: QueryVerb): string | null {
  return model.query[verb] === undefined && model.queryErrors[verb] !== undefined ? `cctop query ${verb} failed` : null;
}

/** The verbs this binary lacks, for the sections that read `UNSUPPORTED`: not those nobody misses. */
export function unsupportedVerbs(model: Model): QueryVerb[] {
  return model.verbs === null ? [] : QUERY_VERBS.filter((verb) => !isSupported(model, verb) && !OPTIONAL_VERBS.includes(verb));
}

/** The p-th percentile (0..1, nearest rank) of `values`; 0 when empty. */
export function percentile(values: readonly number[], p: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.min(sorted.length - 1, Math.max(0, Math.ceil(p * sorted.length) - 1));
  return sorted[rank] ?? 0;
}

/** `2h 30m`, `45m`, `30s`; `now` once the instant has passed. */
export function formatCountdown(ms: number): string {
  if (ms <= 0) return 'now';
  const s = Math.round(ms / 1000);
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m`;
  return `${s}s`;
}

export function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(n);
}

/** One line of the Overview built from the engine's own figures. */
export type UsageRow = {
  /** The metric id as docs/metrics.md names it (`context_size`, `limit_5h`). */
  key: string;
  label: string;
  value: string;
};

const LIMIT_KEYS: Record<string, { key: string; label: string }> = {
  five_hour: { key: 'limit_5h', label: '5h' },
  seven_day: { key: 'limit_7d', label: '7d' },
};

// The engine-native rows: Context as `tokens / window (percent %)`, one row
// per rate-limit window with its countdown, and the cost with two decimals.
// A figure the engine left out is drawn as `?`, never as 0. `countdown`
// prints the time to a reset (the views pass the pane's own age rule).
export function usageRows(usage: SessionUsage, now: number, countdown: (ms: number) => string = formatCountdown): UsageRow[] {
  const rows: UsageRow[] = [];
  const { tokens, window } = usage.context;
  const percent =
    usage.context.percent ?? (tokens !== undefined && window > 0 ? Math.round((tokens / window) * 100) : undefined);
  const size = tokens === undefined ? '?' : formatTokens(tokens);
  const pct = percent === undefined ? '?' : String(percent);
  rows.push({ key: 'context_size', label: 'Context', value: `${size} / ${formatTokens(window)} (${pct} %)` });
  for (const limit of usage.rateLimits) {
    const named = LIMIT_KEYS[limit.kind] ?? { key: `limit_${limit.kind}`, label: limit.kind };
    let value = `${Math.round(limit.percentUsed)} %`;
    if (limit.resetsAt !== undefined) {
      const resetsAt = Date.parse(limit.resetsAt);
      if (!Number.isNaN(resetsAt)) value += `, resets in ${countdown(resetsAt - now)}`;
    }
    rows.push({ key: named.key, label: named.label, value });
  }
  if (usage.cost !== undefined) rows.push({ key: 'cost', label: 'Cost', value: `$${usage.cost.usd.toFixed(2)}` });
  return rows;
}
