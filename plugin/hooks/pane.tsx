// cctop pane: the dashboard drawn inside Claude Code's own TUI through the
// function-hooks API (early access). It registers the /cctop-pane command,
// opens the pane, draws it, and keeps a Model of the session up to date from
// the engine's own events (model.ts) and, when the binary is installed, from
// `cctop query` through the poller (poller.ts). The views (views/*.tsx) draw
// the model; the Overview is the default.
import type { ElementTable, EngineInterface, Register, RenderElement, RenderInput, RenderNode, RenderSurface, SessionMeasureInput, SessionUsage, Timer, ToolCallResult } from 'claude-code';
import {
  EVENT_ROWS,
  BREAKDOWN_DEBOUNCE_MS,
  breakdownDue,
  HIDDEN_STATUS,
  HIDDEN_VERBS,
  initialModel,
  needsRender,
  outcomeText,
  DETAILS,
  detailOf,
  reduce,
  screenOf,
  seatOf,
  turnRunning,
  unsupportedVerbs,
  UNSUPPORTED,
  failedVerbs,
  TESTED_WITH,
  type Action,
  type Binary,
  type Model,
  type Placement,
  type SessionFacts,
  type TurnState,
  type View,
  isSupported,
  motionOf,
} from './model';
import { mapAgents } from './agentmap';
import { spoolText } from './breakdown';
import { DEFAULT_CELL, PROBE_KEY, PROBE_PNG, cellPx, chartsDecision, drawPicture, imagePlan, nativePicture, needsProbe, paletteOf, pictureKey, probeOf, startCharts, svgPictures, type CellPx, type ChartRenderer, type ChartsEnv, type ChartsMode, type Drawn, type Palette, type Picture, type PictureJob, type SvgCache } from './charts';
import { MOTION_AFTER_MS, MOTION_STEP_MS, burstSteps, mayMove, type Blit, type Move, type MotionEnv } from './motion';
import { createPoller, isSafeSessionId, verbArgs, writeMarker, type Poller, type PollerEngine } from './poller';
import type { Children } from './engine';
import { initialNotifyState, nudgeActions, noteFailure, noteResult, resetActions, resetCancels, resetFired, settledRules, type NotifyState } from './notify';
import { coachOf, copiedText, DRAFT_KEPT, MIXED_FILL, openerFor, pressTip, settingsPath, settingsScope, PROJECT_SETTINGS, USER_SETTINGS, type CoachActions, type LightId, type SettingsKind } from './views/coach';
import { missPlacements, nudgePlacement, placedTree, type PlacedRow } from './views/placed';
import { ACT_ID, ACT_ROWS, renderAct, type ActActions } from './views/act';
import { agentRows, type AgentsActions } from './views/agents';
import type { AdvisorActions } from './views/advisor-page';
import type { EventsActions } from './views/events';
import { renderView } from './views/index';
import { barFacts, type OverviewActions, type OverviewCharts } from './views/overview';
import { PALETTES, maxTurnsFor, overviewOf, pictureJobs, type Pictures } from './views/overview-charts';
import { pageJobs, pageOf, pageTurns } from './views/overview-page';
import { coachJobs, coachPageOf } from './views/coach-page';
import type { FilesActions } from './views/files-page';
import type { ToolsActions } from './views/tools-page';
import { renderWidget } from './views/widget';

// Re-exported so the checked-in `$` contract's own version (US-009) has one
// source (`model.ts`, already imported by both this file and the views) and
// this file, which the header badge names, still carries the export.
export { TESTED_WITH };

const PANE_ID = 'cctop';
// The rows of a docked pane's screen that are not its body (Claude Code
// 2.1.354): its `✕` above, the prompt with its rules and hints below.
const ROWS_AROUND = 6;
// Painted under the pane's body: nothing, so the session's own background
// shows through instead of the surface's grey.
const PANE_BACKGROUND = 'transparent';
// The native command is /cctop-pane, not /cctop: the engine reserves /cctop
// for this plugin's own skill (listed as /cctop:cctop) and refuses a
// $.command.register of that name (PRD open question 1, resolved 2026-09-12).
// The skill stays the fallback path for builds without function hooks.
const COMMAND = 'cctop-pane';
const VERSION_TIMEOUT_MS = 3000;
// The least gap between two `$.ui.invalidate("ui.render")` calls: at most
// four a second, the engine folds further (ten a second).
const RENDER_MIN_MS = 250;
// How long an open waits for the engine's first `ui.render` before the pane
// is reported as not shown: the dock mounts and asks for the tree within a
// few frames; nothing arrives at all while the /diff panel holds the dock.
export const OPEN_SETTLE_MS = 800;
// After an invalidate, how long without a render before an open pane counts
// as hidden (the /diff panel took the dock after the open) and the status
// line under the prompt says so.
export const HIDDEN_AFTER_MS = 2000;
// While the pane is open, hidden or not: how often the heartbeat runs. It
// writes the marker (fresh against the 30 s its readers allow), reads
// `$.ui.panes()` (a pane behind another tab, or waiting undrawn, is hidden;
// one shown again resumes) and probes a quiet visible pane.
export const HEARTBEAT_MS = 10_000;
// A visible pane that has asked for no render this long gets one probe
// invalidate, so the hidden watch never runs dry now that unchanged answers
// draw nothing (#73). An unchanged tree sends no byte to the terminal.
export const VISIBILITY_PROBE_MS = 60_000;
// While a main turn is busy and the pane is shown: one render a second, the
// due clock step of #72 (the shown clock moves by the second while busy), so
// the turn's elapsed time moves between rounds and without the binary. It
// reads nothing and builds no model; an unchanged tree sends no byte.
export const CLOCK_TICK_MS = 1000;
// How long after a render that drew the first Image its probe blit waits:
// the tree is mounted at the surface's next frame, after the hook returned.
export const PROBE_AFTER_MS = 200;
// How long the pane's width must hold before the overview's pictures are
// drawn at it (#74): a drag through many widths draws once, at the last.
export const RESIZE_SETTLE_MS = 300;
const INSTALL_HINT = 'needs the cctop binary: brew install tomstagl/tap/cctop';
// The views in view-bar order; the `view` is the /cctop-pane argument.
const VIEWS: { view: View; label: string }[] = [
  { view: 'coach', label: 'Coach' },
  { view: 'overview', label: 'Overview' },
  { view: 'tools', label: 'Tools' },
  { view: 'agents', label: 'Agents' },
  { view: 'files', label: 'Files' },
  { view: 'events', label: 'Events' },
  { view: 'advisor', label: 'Advisor' },
];
const USAGE = `usage: /${COMMAND} [${VIEWS.map((v) => v.view).join('|')}|full|close]`;
// The `$.store` key under which `{ open, view }` survives a reload: an
// interactive session.start reopens the pane on that view.
const STORE_KEY = 'pane';
const MANIFEST = '.claude-plugin/plugin.json';

// Module state: one Model per loaded module (a hot reload starts a fresh
// environment, and `register` resets it). The helpers that take `$` are
// top-level functions: the validator refuses `$` handed to a closure.
let model: Model = initialModel();
// Usage comes from the engine's own events (#73): `session.measure` pushes
// the figures after each main turn and on a moved rate limit, and one
// `$.session.usage()` read follows each main `turn.step` while the pane is
// shown; one read more on open and after `/clear`. Never inside a hook's own
// path before `next(e)`, so the pane costs the turn nothing.
// Whether this session's failed breakdown read or spool write is logged
// already: once per session, and never retried in a loop (the next turn
// simply tries again).
let breakdownFailureLogged = false;
// Whether this session's failed `cellPixels` read is logged already: once.
let cellFailureLogged = false;
// The same for a failed read of Claude Code's theme.
let paletteFailureLogged = false;
// charts.wasm, compiled and instantiated once per session.start (null until
// then, and for good when it would not load: the query's cells are drawn).
let chartRenderer: ChartRenderer | null = null;
// The overview's pictures (US-007), rendered off the render hook: by key, the
// picture and the text it was drawn from (pictureKey), so only a changed chart is
// drawn again. `chartsTimer` is the pending
// refresh, `chartsBusy`/`chartsAgain` one refresh at a time with one more
// after it, `probeTimer` the probe blit waiting for the probe's Image to mount.
let pictures = new Map<string, { key: string; picture: Picture }>();
let chartsTimer: Timer | null = null;
let chartsBusy = false;
let chartsAgain = false;
let probeTimer: Timer | null = null;
// One short run of blits after a change (#80). `pictures` holds the final cells
// all along; `now` (a chart's whole cells, by key) lies over them only while
// the burst lasts, so to end it any way at all is to drop it and ask for one
// redraw. It waits for the render that mounts the new words (noteRender), and
// `timer` or `isBusy` says that it runs.
type Burst = { moves: Move[]; steps: Blit[][]; next: number; now: Map<string, string>; timer: Timer | null; isBusy: boolean; began: number; blits: number };
let burst: Burst | null = null;
// The charts whose blits no tree has replaced yet, each with the cells it was
// moving to: a burst was dropped, its redraw is still to come. Claude Code paints a Raster again only where a tree
// gives it other cells than the tree before (read on 2.1.357), so cells that
// go back to those of the last tree would leave a blit's on screen.
const blitted = new Map<string, string>();
// Hiding the pane dropped a burst whose final cells no tree has brought: the
// pane asks for one when it is shown again.
let isCutHidden = false;
// A new width waiting to hold for RESIZE_SETTLE_MS: while it is armed no
// refresh runs, and every trigger folds into the one after it.
let resizeTimer: Timer | null = null;
// The surface whose width the charts are drawn for, and the draws of others since its last (`isLead`).
let lead: { surface: RenderSurface; rank: number; at: number } | null = null;
let leadMisses = 0;
const LEAD_MISSES = 3;
const LEAD_GONE_MS = 2000;
// The SVG charts of each app (#82).
const svgs = new Map<RenderSurface, SvgCache>();
// Asked for as the whole window (#83), and not opened another way since. Off
// the fullscreen layout Claude Code seats that above the prompt, as tall as
// it goes: then the docked layout is drawn there, not the short form.
let isFullAsked = false;
let lastSeat = '';
// The width the charts were last drawn for; what waits for a resize to settle.
let chartsColumns: number | null = null;
let resizeQuery = false;
let isHeld = false;
const FULL_MIN_ROWS = 20;
// Why `cctop --version` did not run: an app may not let a mod start programs.
let binaryError = '';
// The object behind the charts on screen (the overview's or the coach's) is
// read again with the next refresh: they came into view, or the turns that fit
// the width changed.
let chartsQuery = false;
// The reads of the charts' verb under way (`isChartRead`).
let chartRead: object | null = null;
// A redraw a model change asked for that waits for the refresh of its charts:
// words and charts of one answer go to the screen in one tree (#108).
let renderOwed = false;
// Probe blits sent this session that came back saying nothing of the terminal.
let probeTries = 0;
// Whether the last tree drew the probe's own 1-cell Image (PROBE_KEY).
let probeMounted = false;
const PROBE_TRIES = 5;
// The query poller, built at session.start and run while the pane is open
// and the binary is present.
let poller: Poller | null = null;
// The redraw throttle: when the last invalidate was, the timer holding the
// trailing one back while changes come faster than RENDER_MIN_MS, and
// whether a request is reading the clock right now (changes that land
// meanwhile fold into it).
let invalidatedAt: number | null = null;
let renderTimer: Timer | null = null;
let renderPending = false;
// Visibility watch: the timer that calls the pane hidden when an invalidate
// draws no render, and the resolvers of opens waiting for their first render.
let hiddenTimer: Timer | null = null;
// The open pane's heartbeat (HEARTBEAT_MS).
let heartbeatTimer: Timer | null = null;
// The busy, shown pane's clock step (CLOCK_TICK_MS).
let clockTimer: Timer | null = null;
// The one deferred spool write a skipped breakdown read leaves behind.
let breakdownTimer: Timer | null = null;
let renderWaiters: (() => void)[] = [];
// Whether HIDDEN_STATUS is pinned under the prompt right now.
let statusPinned = false;
// Opt-in native notifications (CCTOP_PANE_NOTIFY=1, read at session.start)
// and what has been sent so far.
let notifyOn = false;
let notifyState: NotifyState = initialNotifyState();
// The send trace (CCTOP_PANE_TRACE=1, read at session.start): one debug-log
// line per picture leaving the pane, and what each key last carried, so a
// tree is charged only for a source its key did not have. Off: nothing kept.
let traceOn = false;
const traceCarried = new Map<string, string>();
// `CCTOP_PANE_ENGINE=off` (read at session.start): the pane polls instead of
// holding one `cctop serve` open (#76).
let engineOff = false;
// One pane-side timer per booked rate-limit reset (key `reset-5h` / `reset-7d`):
// a terminal ignores `at` and raises a notification at once, so the wait is
// ours and the notification is sent only when the reset arrives.
const resetTimers = new Map<string, Timer>();
// Rows placed in the transcript (`$.ui.place`), by id: what each draws from
// when the engine asks. Each id is placed once. `standing` holds what the
// first coach and summary answers after each pane open already had (the
// nudge in the slot, the located misses of a resumed session or of the time
// the pane was closed): history is not replayed into the transcript. The
// flags say which answers have been taken since the last open.
const placedRows = new Map<string, PlacedRow>();
const standing = new Set<string>();
let standingTaken = { coach: false, summary: false };

// Asks for a redraw as of `now` (the clock's answer, or the trailing timer's
// due time) and arms the hidden watch.
function invalidateAt($: EngineInterface, now: number): void {
  invalidatedAt = now;
  $.ui.invalidate('ui.render');
  watchForRender($);
}

// An unthrottled redraw (an open, a view switch). `$.clock.now()` is a host
// round trip since Claude Code 2.1.271 (issue #3), so this resolves once the
// request is made.
function invalidateNow($: EngineInterface): Promise<void> {
  return clockNow($).then((now) => invalidateAt($, now));
}

// Arms (or re-arms) the hidden watch: if the engine asks for no tree within
// HIDDEN_AFTER_MS of this invalidate, the open pane is not being drawn.
function watchForRender($: EngineInterface): void {
  if (!model.open) return;
  hiddenTimer?.cancel();
  hiddenTimer = $.clock.after(HIDDEN_AFTER_MS, () => {
    hiddenTimer = null;
    markHidden($, 'render');
  });
}

function stopHiddenTimer(): void {
  hiddenTimer?.cancel();
  hiddenTimer = null;
}

// The pane is open but the engine draws it nowhere: the poller pauses (no
// process nobody sees, #73) and the marker says so. Hidden by a missing
// render (the /diff panel) pins the status line, once per transition; hidden
// by `$.ui.panes()` (a tab behind another, a pane waiting undrawn) pins
// none, the /diff wording being wrong there.
function markHidden($: EngineInterface, by: 'render' | 'panes'): void {
  if (!model.open) return;
  if (endBurst() !== null) isCutHidden = true;
  if (model.visibility === 'hidden') {
    // `$.ui.panes()` saying so outranks a missing render: its "shown" again
    // resumes the pane even if Claude Code asks for no tree on the way back.
    if (by === 'panes' && model.hiddenBy !== 'panes') model = { ...model, hiddenBy: 'panes' };
    // A poller started after the pane was found hidden (the binary answered
    // late) pauses here at the latest, at the next heartbeat.
    poller?.pause();
    return;
  }
  model = { ...reduce(model, { type: 'visibility', visibility: 'hidden' }), hiddenBy: by };
  if (by === 'render') {
    $.ui.status(HIDDEN_STATUS);
    statusPinned = true;
  }
  poller?.pause();
  updateMarker($);
}

// Starts the poller of an open pane; one already found hidden (the open
// came before `cctop --version` answered) starts paused, and its showing
// again resumes it.
function startPoller(): void {
  poller?.start();
  if (model.visibility === 'hidden') poller?.pause();
}

// The pane is shown again: the poller runs one full round at once and its
// timer again, so fresh figures arrive within one round.
function unhide($: EngineInterface): void {
  model = { ...model, hiddenBy: null };
  unpinStatus($);
  poller?.resume();
  followClock($);
  updateMarker($);
  if (isCutHidden) {
    isCutHidden = false;
    requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
  }
}

// Every HEARTBEAT_MS while the pane is open: the marker first (its own
// heartbeat: `cctop split` and `cctop pane status` count one older than
// 30 s as closed, and a hidden pane's paused poller writes none), then
// where `$.ui.panes()` says the pane stands, then the probe of a quiet
// visible pane.
function heartbeat($: EngineInterface): void {
  // The engine's lease: it ends itself after a minute without a line.
  poller?.lease();
  updateMarker($);
  $.ui
    .panes()
    .then((panes) => {
      // Not listed: closed under us, which `ui.close` handles.
      const pane = panes.find((p) => p.id === PANE_ID);
      if (!model.open || pane === undefined) return;
      if (!pane.isShown || !pane.isPlaced) markHidden($, 'panes');
      else if (model.hiddenBy === 'panes') {
        model = reduce(model, { type: 'visibility', visibility: 'visible' });
        unhide($);
      } else if (model.hiddenBy === 'render') {
        // Listed as shown, yet no render came: a host whose panes() does not
        // know the /diff panel. One invalidate asks; a render resumes it.
        return invalidateNow($);
      }
      return probeVisibility($);
    })
    .catch((err: unknown) => $.ui.log(`cctop: ui.panes failed: ${String(err)}`));
}

// One invalidate for a visible pane that asked for none in a minute: its
// render, or the watch running out without one, says whether it is drawn.
async function probeVisibility($: EngineInterface): Promise<void> {
  if (!model.open || model.visibility === 'hidden') return;
  const now = await clockNow($);
  if (invalidatedAt === null || now - invalidatedAt >= VISIBILITY_PROBE_MS) invalidateAt($, now);
}

function startHeartbeat($: EngineInterface): void {
  if (heartbeatTimer !== null) return;
  heartbeatTimer = $.clock.every(HEARTBEAT_MS, () => heartbeat($));
}

function stopHeartbeat(): void {
  heartbeatTimer?.cancel();
  heartbeatTimer = null;
}

function unpinStatus($: EngineInterface): void {
  if (!statusPinned) return;
  $.ui.status(undefined);
  statusPinned = false;
}

// A render arrived: the pane is drawn, here and this wide. Settles every
// open waiting on it and lifts the hidden status if it was pinned.
function noteRender($: EngineInterface, e: RenderInput<'Pane'>, now: number): void {
  // Hidden, or reopened while hidden (the visibility is `unknown` then).
  const wasHidden = model.visibility === 'hidden' || model.hiddenBy !== null;
  const before = model;
  const leads = isLead(e, now);
  if (leads) lastSeat = isTallInline(e) ? 'tall' : e.props.placement;
  model = reduce(model, {
    type: 'render',
    at: now,
    placement: leads ? seatFor(e) : before.placement,
    bodyColumns: leads ? e.props.bodyColumns : (before.bodyColumns ?? e.props.bodyColumns),
    viewportColumns: leads ? (e.viewport?.columns ?? null) : before.viewportColumns,
  });
  // The view in force (a switch from the tasks list shows here too).
  model = reduce(model, { type: 'agents.viewed', id: e.props.view?.agentId ?? null });
  // A new width is a full redraw of the overview: its pictures at the new
  // sizes, and its object again when the turns that fit changed. The first
  // width draws at once; a later one once it has held (#74), so a drag
  // through many widths draws once. Meanwhile the site clips what is drawn.
  if (screenOf(model) !== null && model.bodyColumns !== before.bodyColumns) {
    // The read, like the pictures, a timer away: nothing is spawned from the render hook.
    // A binary that draws the charts at the pane's width (#77) draws its cells again for this one
    // (polled pictures are the wasm's: no process for them). An engine that draws is told the width
    // (the want carries it) and answers with the pictures.
    const draws = (model.feed.kind === 'engine' && model.engineDraws) || (model.isColumnsSupported && modeOf(model) === 'cells');
    if (before.bodyColumns === null || draws || maxTurnsFor(before.bodyColumns) !== maxTurnsFor(e.props.bodyColumns) || pageTurns(before.bodyColumns) !== pageTurns(e.props.bodyColumns)) resizeQuery = true;
    if (before.bodyColumns === null) {
      chartsQuery ||= resizeQuery;
      resizeQuery = false;
      scheduleCharts($);
    }
    else settleResize($);
  }
  stopHiddenTimer();
  unpinStatus($);
  const waiters = renderWaiters;
  renderWaiters = [];
  for (const resolve of waiters) resolve();
  // This tree has the final cells of a burst that hiding cut off.
  isCutHidden = false;
  if (wasHidden) unhide($);
  if (!leads) return;
  blitted.clear();
  startBurst($);
}

// Resolves on the next render of the pane, or after OPEN_SETTLE_MS without
// one (then the pane is marked hidden), so an open can answer with where the
// pane actually went.
function awaitRender($: EngineInterface): Promise<void> {
  return new Promise<void>((resolve) => {
    let settled = false;
    const done = (): void => {
      if (settled) return;
      settled = true;
      timer.cancel();
      resolve();
    };
    const timer = $.clock.after(OPEN_SETTLE_MS, () => {
      markHidden($, 'render');
      done();
    });
    renderWaiters.push(done);
  });
}

// Asks for a redraw at most every RENDER_MIN_MS: a change inside the gap
// arms one trailing call for the end of it, later changes fold into that.
// Runs under every model change, and the gap is measured on the host's
// clock, a round trip: `renderPending` is set before the first await, so the
// changes that land while one request reads the clock fold into it instead
// of each arming a timer. The trailing timer fires at the gap's end by
// construction, so it needs no second reading.
async function requestRender($: EngineInterface): Promise<void> {
  if (renderTimer !== null || renderPending) return;
  renderPending = true;
  try {
    const now = await clockNow($);
    const waited = invalidatedAt === null ? RENDER_MIN_MS : now - invalidatedAt;
    if (waited >= RENDER_MIN_MS) {
      invalidateAt($, now);
      return;
    }
    const due = now + RENDER_MIN_MS - waited;
    renderTimer = $.clock.after(RENDER_MIN_MS - waited, () => {
      renderTimer = null;
      invalidateAt($, due);
    });
  } finally {
    renderPending = false;
  }
}

function stopRenderTimer(): void {
  renderTimer?.cancel();
  renderTimer = null;
}

function replaceModel($: EngineInterface, next: Model): void {
  const before = model;
  model = next;
  // Only a change the pane draws asks for a render (#73): a tick's time, a
  // usage read with the same figures or a toast's key change nothing on screen.
  // One that moves the charts too waits for them (#108): the refresh asks for it.
  const isRefreshing = chartsChanged($, before);
  if ((model.open || model.actOpen) && needsRender(before, model)) {
    if (isRefreshing) renderOwed = true;
    else requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
  }
  // A new turn too, while the pane is open: a fire held back by the
  // one-toast-per-turn rule is toasted then, now that an unchanged answer is
  // not applied again (#73). A closed pane's last answer raises nothing.
  if (model.query.coach !== before.query.coach || (model.open && model.turn.number !== before.turn.number)) coachChanged($);
  if (model.query.coach !== before.query.coach || model.query.summary !== before.query.summary) placeNotes($, model.query.coach !== before.query.coach, model.query.summary !== before.query.summary);
  if (model.queryAt !== before.queryAt) checkFilled($);
  if (model.sessionId !== before.sessionId) {
    endBurst();
    agentsAsked.clear();
    placedRows.clear();
    standing.clear();
    standingTaken = { coach: false, summary: false };
    // The act dialog acts on the old session's nudges: it closes.
    if (model.actOpen) closeAct($).catch((err: unknown) => $.ui.log(`cctop: act dialog close failed: ${String(err)}`));
  }
  // Once per round that answered, changed or not: an agent the engine did
  // not list yet is asked for again on the next poll.
  if (model.queryAt !== before.queryAt) agentsPolled($);
}

// How many reads of `$.agent.list()` each running, unmapped id has caused (a
// session change forgets them). The engine may not list an agent yet when the
// first read lands: the id is asked again on later polls, AGENT_ASK_TRIES in all.
const agentsAsked = new Map<string, number>();
const AGENT_ASK_TRIES = 3;

// An agent that starts mid-turn is not in `liveAgents` (read on turn.start /
// turn.complete / the agents view opening): a running row the live list does
// not map (as the Buttons map it) reads the list again, at most one read per
// poll (at the end of each round that answered) and AGENT_ASK_TRIES per id.
function agentsPolled($: EngineInterface): void {
  const agents = (model.query.agents as { agents?: unknown } | null | undefined)?.agents;
  if (!Array.isArray(agents)) return;
  const mapped = mapAgents(agentRows(agents), model.liveAgents);
  let ask = false;
  for (const a of agents as { id?: unknown; state?: unknown }[]) {
    if (a === null || typeof a !== 'object' || a.state !== 'running' || typeof a.id !== 'string') continue;
    const tries = agentsAsked.get(a.id) ?? 0;
    if (mapped.has(a.id) || tries >= AGENT_ASK_TRIES) continue;
    agentsAsked.set(a.id, tries + 1);
    ask = true;
  }
  if (ask) void readAgents($);
}

// The coach's own reach beyond the pane, kept from the last `cctop query
// coach`: the notification and the one toast the coach raises — a
// NOW-class nudge taking the slot, once per fire and at most once per
// turn. No status line is pinned for the coach (the person's ruling,
// 2026-11-30: it had no benefit).
function coachChanged($: EngineInterface): void {
  const c = coachOf(model.query.coach);
  if (c === null) return;
  notifyNudge($, c);
  const n = c.nudge;
  if (n !== null && n.cls === 'NOW') {
    const key = `${n.id}:${n.firedAt ?? 0}`;
    if (key !== model.coachToasted && model.coachToastTurn !== model.turn.number) {
      $.ui.toast(n.line1);
      model = reduce(model, { type: 'coach.toasted', key, turn: model.turn.number });
    }
  }
}

// What Console's targets do: a cell, the act line or `0 home` opens its
// body in place; the header never moves. A turn number under one of the
// overview's per-turn charts shows that turn's readout.
function overviewActions($: EngineInterface): OverviewActions {
  return {
    open: (id) => apply($, { type: 'overview.body', id }),
    keys: (keys) => apply($, { type: 'overview.keys', keys }),
    readout: (chart, turn) => apply($, { type: 'overview.readout', chart, turn }),
    coach: () => selectView($, 'coach'),
    nudge: coachActions($),
  };
}

// The picture-or-cells mode the overview's pictures are drawn in now.
function modeOf(m: Model): ChartsMode {
  return m.charts === null ? 'cells' : chartsDecision(m.charts).mode;
}

// Whether the verb behind the charts is being read for what is on screen now.
// Polled, an answer that lands meanwhile was asked for the page before: its
// charts are not drawn for this one, and the wasm would draw them for nothing
// (#112). The engine names what it drew for (`drawnFor`), so nothing waits there.
function isChartRead(): boolean {
  return chartRead !== null && model.feed.kind !== 'engine';
}

// What changed for the charts on screen, the overview's or the coach's (#88):
// they just came into view (their verb is read at once, not at the next tick), or their object or what the
// pane knows of picture-or-cells, or the palette, moved while it is shown (the pictures are
// drawn again, off the render hook; a new width is noteRender's).
// Answers whether that drawing comes at once: not after a read of its verb or a resize.
function chartsChanged($: EngineInterface, before: Model): boolean {
  const screen = screenOf(model);
  const opened = screenOf(before) !== screen;
  // Another screen, or none: what moved is no longer on it, and the change redraws.
  if (opened) endBurst();
  if (screen === null) return false;
  const recoloured = model.palette !== before.palette;
  // Polled, the overview's cells come drawn in the palette: read again for another one.
  // So do those of another body (#79), which an engine draws once the want names it.
  const turned = screen === 'overview' && model.body !== before.body;
  if (opened || recoloured || turned) chartsQuery = true;
  if (recoloured || turned) endBurst();
  // The engine's pictures (#77) are a change too, as is the engine starting or stopping to draw.
  const isMoved = opened || recoloured || turned || model.query[screen] !== before.query[screen] || model.charts !== before.charts || model.drawn !== before.drawn || model.engineDraws !== before.engineDraws;
  if (!isMoved) return false;
  scheduleCharts($);
  return !chartsQuery && resizeTimer === null && !isChartRead();
}

// (Re)arms the resize settle: the refresh waits until the width has held
// RESIZE_SETTLE_MS, and one armed before it is folded into it.
// Back at the width the charts are drawn for, with nothing else waiting, it
// draws nothing: two phones of two widths move it to and fro at every redraw (#82).
function settleResize($: EngineInterface): void {
  endBurst();
  resizeTimer?.cancel();
  if (chartsTimer !== null) isHeld = true;
  chartsTimer?.cancel();
  chartsTimer = null;
  resizeTimer = $.clock.after(RESIZE_SETTLE_MS, () => {
    resizeTimer = null;
    const isBack = model.bodyColumns === chartsColumns && !isHeld && !chartsQuery;
    if (!isBack) chartsQuery ||= resizeQuery;
    resizeQuery = false;
    isHeld = false;
    if (isBack) return;
    scheduleCharts($);
  });
}

// One refresh of the overview's pictures, a timer away: never inside a hook
// (the render hook among them), and the triggers of one moment fold into it.
// When asked, the verb behind the charts is read first, on its own. Held while a
// resize settles: the settle runs it.
function scheduleCharts($: EngineInterface): void {
  if (resizeTimer !== null) isHeld = true;
  if (chartsTimer !== null || resizeTimer !== null) return;
  chartsTimer = $.clock.after(1, () => {
    chartsTimer = null;
    chartsColumns = model.bodyColumns;
    const ask = chartsQuery;
    chartsQuery = false;
    const draw = () => void refreshCharts($).catch((err: unknown) => $.ui.log(`cctop: charts failed: ${String(err)}`));
    // The pictures wait for the read: drawn before it, a new set of turns
    // would be a second pass. An answer that changed nothing draws here too.
    const screen = screenOf(model);
    if (ask && poller && screen !== null) {
      // The newest read alone: one for a page left meanwhile holds nothing up.
      const read = (chartRead = {});
      const done = () => {
        if (chartRead === read) chartRead = null;
      };
      // Its own answer is drawn with its words, in one render.
      void poller.queryNow(screen, done).finally(() => {
        done();
        if (!isChartRead()) draw();
      });
    } else if (!isChartRead()) draw();
  });
}

// The charts of the page on screen at `columns`; `drawn` are the engine's own drawings.
function jobsAt(columns: number, drawn?: ReadonlyMap<string, Drawn>): PictureJob[] {
  const screen = screenOf(model);
  if (screen === 'coach') {
    const coach = coachPageOf(model.query.coach);
    return coach === null ? [] : coachJobs(coach, columns, drawn);
  }
  const o = screen === null ? null : overviewOf(model.query.overview);
  if (o === null) return [];
  // A `cctop` without a page (before 0.12.0) keeps the overview it has, whole.
  const page = pageOf(model.query.overview);
  const detail = detailOf(model);
  if (page !== null && detail === null) return pageJobs(page, columns, drawn);
  return pictureJobs(o, columns, drawn, page === null || detail === null ? undefined : DETAILS[detail]);
}

// Whether this render's surface is the one whose width the charts are asked
// for and drawn at. One session can be in a terminal and in an app at once,
// each as wide as it is; if every render moved that width, the two would redraw
// each other for ever (#82). One that shows charts leads before one in the short
// form, then a terminal before an app. Another takes over once the one that led
// has missed LEAD_MISSES draws and LEAD_GONE_MS: an app resized alone draws often.
function isLead(e: RenderInput<'Pane'>, now: number): boolean {
  const rank = (seatFor(e) === 'dock' ? 2 : 0) + (e.surface === 'terminal' ? 1 : 0);
  if (lead !== null && lead.surface !== e.surface && rank <= lead.rank) {
    leadMisses += 1;
    if (leadMisses <= LEAD_MISSES || now - lead.at < LEAD_GONE_MS) return false;
  }
  lead = { surface: e.surface, rank, at: now };
  leadMisses = 0;
  return true;
}

// Draws the overview's pictures that changed (spec §5.4): one wasm call per
// picture whose spec, size, mode, palette or cell moved since it was last drawn, then
// one redraw that carries them all with the words of the same answer. Never `$.ui.blit`
// for the final cells: the surface mounts a tree at its next frame, after the hook returned,
// so cells swapped in meanwhile are painted over by the older ones of that tree and stay so
// until the next redraw (#108). Where motion is on, that redraw has the old cells of the charts
// that move, blits show the engine's frames, and a second redraw brings the final ones (#80). Pictures no longer drawn are dropped. `imagePlan` keeps the tree
// under what Claude Code takes: the charts past it are cells. Every picture is
// set before the next `await` after the cell's pixels are read, so a render never mixes two plans.
async function refreshCharts($: EngineInterface): Promise<void> {
  if (chartsBusy) {
    chartsAgain = true;
    return;
  }
  chartsBusy = true;
  try {
    // This pass has the last word on every chart. What a burst left on the way is redrawn, whatever else changed.
    const cut = endBurst();
    if (cut !== null) {
      renderOwed = true;
      traceBurst($, cut, 'cut');
    }
    if (screenOf(model) === null) return;
    // The cell's pixels first: every picture of this pass is drawn at them.
    const [cell, isMotion] = await Promise.all([readCellPixels($), motionAllowed($)]);
    // A resize began while the pixels were read: the settle draws, once. So does
    // the read of a page opened meanwhile: this answer is of the one before (#112).
    if (resizeTimer !== null || chartsQuery || isChartRead()) return;
    if (model.cellPx === null || model.cellPx.w !== cell.w || model.cellPx.h !== cell.h) {
      apply($, { type: 'charts.cell', cell });
      // An engine that draws pictures is told the cell (the want carries it).
      poller?.reschedule();
    }
    const screen = screenOf(model);
    const coach = screen === 'coach' ? coachPageOf(model.query.coach) : null;
    const o = overviewOf(model.query.overview);
    const page = pageOf(model.query.overview);
    const detail = detailOf(model);
    const columns = model.bodyColumns;
    const palette = model.palette;
    if (screen === null || columns === null || (screen === 'coach' ? coach === null : o === null)) return;
    // The dashboard's bodies have no charts; the page's stay for the way back.
    if (coach === null && page !== null && detail === null && (model.body === 'limits' || model.body === 'work')) return;
    const body = coach === null ? detail : 'coach';
    // An engine that draws (#77) draws every chart: the pane waits for its
    // pictures at this width, cell, palette and body rather than call the wasm, and keeps
    // what is on screen meanwhile.
    const engineDrawing = model.feed.kind === 'engine' && model.engineDraws && columns >= 1 && columns <= 1024;
    if (engineDrawing) {
      const want = modeOf(model) === 'image' ? cell : null;
      const f = model.drawnFor;
      if (f === null || f.columns !== columns || f.palette !== palette || f.body !== body || (f.cell === null ? want !== null : want === null || f.cell.w !== want.w || f.cell.h !== want.h)) {
        // The engine drew for another mode or palette (charts.info, a probe or the theme moved it): the want says so now, not at the engine's next line.
        poller?.reschedule();
        return;
      }
    }
    const drawn = engineDrawing ? new Map(Object.entries(model.drawn)) : undefined;
    const jobs = jobsAt(columns, drawn);
    const plan = imagePlan(jobs, modeOf(model), cell);
    const keys = new Set(jobs.map((j) => j.key));
    for (const key of [...pictures.keys()]) if (!keys.has(key)) pictures.delete(key);
    let redraw = false;
    const moves: Move[] = [];
    // The query's cells are drawn only until the wasm is there: its arrival is a change too.
    const fallback = chartRenderer === null ? 'query' : 'wasm';
    const began = traceOn ? Date.now() : 0;
    const count = { wasm: 0, native: 0, query: 0 };
    for (const job of jobs) {
      const mode: ChartsMode = plan.has(job.key) ? 'image' : 'cells';
      // `cctop`'s own drawing of this box (#77): no wasm call.
      const native = nativePicture(job, mode, cell, palette);
      const source = native !== null ? 'native' : fallback;
      // A drawing of `cctop`'s is its own key: a new one for the same spec is drawn too.
      const key = `${pictureKey(job, mode, cell, palette)}:${source}` + (native === null ? '' : `:${native.kind === 'image' ? native.png : native.cells}`);
      const before = pictures.get(job.key);
      // The cells a dropped burst was moving to, while its blits are on screen.
      const owed = blitted.get(job.key);
      const isDrawn = before?.key === key;
      if (isDrawn && owed === undefined) continue;
      if (!isDrawn) count[source] += 1;
      const picture = isDrawn ? before.picture : (native ?? drawPicture(chartRenderer, job, mode, cell, palette));
      if (picture === null) {
        pictures.delete(job.key);
        redraw = true;
        continue;
      }
      const was = before?.picture;
      const isSame = was !== undefined && samePicture(was, picture);
      pictures.set(job.key, { key, picture: isSame ? was : picture });
      // A spec that moved below a pixel, or in what is not drawn: the same
      // picture, already where it goes. Nothing is sent.
      if (isSame && owed === undefined) continue;
      redraw = true;
      if (picture.kind !== 'raster' || was?.kind !== 'raster' || was.cols !== picture.cols || was.rows !== picture.rows) continue;
      const frames = isMotion && !isSame && native !== null ? (job.native?.frames ?? []) : [];
      const from = owed ?? was.cells;
      if (frames.length > 0 || (owed !== undefined && from !== picture.cells)) {
        moves.push({ key: job.key, cols: picture.cols, rows: picture.rows, ...(job.spans === undefined ? {} : { spans: job.spans }), from, frames });
      }
    }
    // A chart left in the middle of a burst goes through one tree with the
    // cells it was moving to, whether it moves again or not: they differ from
    // the last tree's where a blit painted, so that one is painted, and the new ones after it.
    const steps = burstSteps(moves);
    const kept = steps === null ? moves.filter((m) => blitted.has(m.key)).map((m) => ({ ...m, frames: [] })) : moves;
    if (kept.length > 0) burst = { moves: kept, steps: steps ?? [], next: 0, now: new Map(kept.map((m) => [m.key, m.from])), timer: null, isBusy: false, began: 0, blits: 0 };
    // Counts and time only, never chart data.
    if (traceOn) $.ui.log(`cctop: charts pass wasm=${count.wasm} native=${count.native} query=${count.query} ${Date.now() - began}ms`, { to: 'debug' });
    if (redraw) renderOwed = true;
  } finally {
    chartsBusy = false;
    if (chartsAgain) {
      chartsAgain = false;
      scheduleCharts($);
    }
    if (renderOwed) {
      renderOwed = false;
      if (model.open || model.actOpen) await requestRender($);
    }
  }
}

// Whether the charts of this pass may move: asked only where motion is on, the
// pane is shown and a chart came with frames for cells it does not show yet.
// Then the person's setting and the window's focus, both of now. A setting
// that cannot be read counts as reduced motion, a focus as focused. The casts
// are for the 2.1.332 types.
async function motionAllowed($: EngineInterface): Promise<boolean> {
  // Only a terminal takes blits.
  if (!motionOf(model).on || lead?.surface !== 'terminal' || !model.open || model.visibility === 'hidden') return false;
  const isNews = Object.values(model.drawn).some((d) => {
    const p = pictures.get(d.key)?.picture;
    return (d.frames ?? []).length > 0 && p?.kind === 'raster' && p.cells !== d.cells;
  });
  if (!isNews) return false;
  const [reduced, focus] = await Promise.all([
    $.settings.read({ key: 'prefersReducedMotion' }).catch(() => true),
    $.state.get({ plugin: "engine", key: "focus" } as never).then((read) => (read as unknown as { value?: unknown } | undefined)?.value, () => 'unknown'),
  ]);
  return mayMove(reduced, focus);
}

// Drops the burst: from here on every render draws the final cells. Answers
// the one it dropped; whoever ends one that began sees to a redraw.
function endBurst(): Burst | null {
  const b = burst;
  b?.timer?.cancel();
  burst = null;
  if (b !== null && b.blits > 0) {
    for (const m of b.moves) {
      const p = pictures.get(m.key)?.picture;
      blitted.set(m.key, p?.kind === 'raster' ? p.cells : (m.frames.at(-1) ?? m.from));
    }
  }
  return b;
}

// After the render that has the new words over the old cells: the first step,
// once the tree is mounted.
function startBurst($: EngineInterface): void {
  if (burst === null || burst.timer !== null || burst.isBusy || burst.next > 0) return;
  burst.began = Date.now();
  burst.timer = $.clock.after(MOTION_AFTER_MS, () => void stepBurst($));
}

// One step: its blits, then the next one's timer. After the last step, and at
// once after a blit that was denied, the redraw that brings the final cells.
// It is asked for only when the blits are answered, so none comes after it.
async function stepBurst($: EngineInterface): Promise<void> {
  const b = burst;
  if (b === null) return;
  b.timer = null;
  const step = b.steps[b.next];
  let isDenied = false;
  if (step !== undefined) {
    b.isBusy = true;
    b.blits += step.length;
    isDenied = await Promise.all(step.map((s) => $.ui.blit({ requestId: PANE_ID, ...s }))).then(
      (answers) => answers.some((a) => a.deny !== undefined),
      () => true,
    );
    b.isBusy = false;
    // Ended meanwhile: whoever did has asked for the redraw.
    if (burst !== b) return;
    // A render from here on draws this step.
    for (const m of b.moves) {
      const cells = m.frames[b.next];
      if (cells !== undefined) b.now.set(m.key, cells);
    }
    b.next += 1;
  }
  if (step !== undefined && !isDenied) {
    b.timer = $.clock.after(MOTION_STEP_MS, () => void stepBurst($));
    return;
  }
  endBurst();
  traceBurst($, b, isDenied ? 'denied' : 'done');
  await requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
}

// One trace line a burst, to the debug log only: counts and time, never cells.
function traceBurst($: EngineInterface, b: Burst, how: 'done' | 'denied' | 'cut'): void {
  if (traceOn && b.steps.length > 0) $.ui.log(`cctop: burst ${b.next} steps ${b.blits} blits ${b.began === 0 ? 0 : Date.now() - b.began}ms ${how}`, { to: 'debug' });
}

// The pixels a PNG gives one cell, from the engine's `cellPixels` (the size
// of a cell as the terminal said it; none in tmux, nor before 2.1.353, which
// has no such value). The cast is for the 2.1.332 types. A failed read is
// 16 × 32, logged once per session.
async function readCellPixels($: EngineInterface): Promise<CellPx> {
  try {
    const read = (await $.state.get({ plugin: "engine", key: "cellPixels" } as never)) as unknown as { value?: unknown } | undefined;
    const v = read?.value as { width?: unknown; height?: unknown } | null | undefined;
    if (v === null || typeof v !== 'object' || typeof v.width !== 'number' || typeof v.height !== 'number') return DEFAULT_CELL;
    return cellPx({ width: v.width, height: v.height });
  } catch (err) {
    if (!cellFailureLogged) {
      cellFailureLogged = true;
      $.ui.log(`cctop: cellPixels unreadable, pictures at 16 × 32 px a cell: ${String(err)}`);
    }
    return DEFAULT_CELL;
  }
}

// Whether two pictures are the same on screen: kind, box and bytes.
function samePicture(a: Picture, b: Picture): boolean {
  if (a.cols !== b.cols || a.rows !== b.rows) return false;
  if (a.kind === 'image') return b.kind === 'image' && a.png === b.png;
  return b.kind === 'raster' && a.cells === b.cells;
}

function stopChartTimers(): void {
  endBurst();
  chartsTimer?.cancel();
  chartsTimer = null;
  resizeTimer?.cancel();
  resizeTimer = null;
  probeTimer?.cancel();
  probeTimer = null;
}

// The pictures a render draws: the final ones, or while a chart moves the step that is on screen.
const picturesForRender = {
  get: (key: string): Picture | undefined => {
    const picture = pictures.get(key)?.picture;
    const cells = burst?.now.get(key);
    return cells === undefined || picture?.kind !== 'raster' ? picture : { ...picture, cells };
  },
};

// Whether the pane still asks the terminal (inside tmux only, #74): its
// 1-cell probe Image is drawn at the bottom of the docked pane while the
// overview shows pictures, until the answer is in or PROBE_TRIES ran out.
function probeShown(): boolean {
  return model.charts !== null && needsProbe(model.charts) && probeTries < PROBE_TRIES && screenOf(model) !== null;
}

// After a render that drew the probe's Image: the probe blit (§5.3) of the
// same tiny source once it is mounted, a moment after the tree. A chart is
// never sent twice for it.
function probeAfterRender($: EngineInterface): void {
  if (probeTimer !== null || !probeMounted || !probeShown()) return;
  probeTimer = $.clock.after(PROBE_AFTER_MS, () => {
    probeTimer = null;
    if (!probeMounted || !probeShown()) return;
    void probeCharts($, PANE_ID, PROBE_KEY, PROBE_PNG);
  });
}

// The Files page's presses: its prompt goes to the box as the coach's do.
function filesActions($: EngineInterface): FilesActions {
  return {
    fill: (text) => fillPrompt($, text),
    every: () => apply($, { type: 'files.body', body: 'every' }),
    page: () => apply($, { type: 'files.body', body: 'page' }),
  };
}

// The Tools page's: both its prompts go to the box the same way.
function toolsActions($: EngineInterface): ToolsActions {
  return {
    fill: (text) => fillPrompt($, text),
    table: () => apply($, { type: 'tools.body', body: 'table' }),
    page: () => apply($, { type: 'tools.body', body: 'page' }),
  };
}

// The Events page's, and those of the log behind it.
function eventsActions($: EngineInterface): EventsActions {
  return {
    fill: (text) => fillPrompt($, text),
    show: (body) => apply($, { type: 'events.body', body }),
    earlier: () => apply($, { type: 'events.earlier' }),
  };
}

// What the Advisor view's Buttons do: the tip's own press and its snooze are
// the coach's; `show` is view state.
function advisorActions($: EngineInterface): AdvisorActions {
  const coach = coachActions($);
  return {
    press: (b) => pressTip(b, coach),
    snooze: coach.snooze,
    show: (body) => apply($, { type: 'advisor.body', body }),
  };
}

// What the agents view's Buttons do: a run's row opens its detail, `back` where
// it was opened (view state); an agent's row puts its transcript in the main
// view. The page's prompt goes to the box as the coach's do.
function agentsActions($: EngineInterface): Omit<AgentsActions, 'el' | 'height'> {
  return {
    open: (run) => apply($, { type: 'agents.run', run }),
    jump: (agentId) => viewAgent($, agentId),
    fill: (text) => fillPrompt($, text),
    show: (body) => apply($, { type: 'agents.body', body }),
  };
}

// `$.ui.view`: an agent's transcript in Claude Code's main view, or `{}` back
// to the main conversation. Called only from a Button's onPress (the d.ts:
// only while the call answers the person's own input). A `{ deny }` says why
// the view did not move: one toast with the reason.
function viewAgent($: EngineInterface, agentId: string | null): void {
  $.ui
    .view(agentId === null ? {} : { agentId })
    .then((shown) => {
      if (shown.deny !== undefined) {
        $.ui.toast(`cctop: ${shown.deny}`);
        return;
      }
      apply($, { type: 'agents.viewed', id: agentId });
      invalidateNow($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
    })
    .catch((err: unknown) => $.ui.log(`cctop: ui.view failed: ${String(err)}`));
}

// `$.agent.list()`: the engine's ids the agent rows are mapped to (agentmap.ts).
// Read on turn.start, turn.complete and when the agents view opens; a read
// that lands after `/clear` is dropped.
function readAgents($: EngineInterface): Promise<void> {
  const sessionId = model.sessionId;
  return $.agent
    .list()
    .then((list) => {
      if (model.sessionId !== sessionId) return;
      apply($, {
        type: 'agents.live',
        agents: list.map((a) => ({ id: a.id, type: a.type, description: a.description })),
      });
    })
    .catch((err: unknown) => $.ui.log(`cctop: agent.list failed: ${String(err)}`));
}

// `CCTOP_PANE_NOTIFY=1` turns the notifications on; anything else leaves
// them off. Read once per session.start.
function readNotifyEnv($: EngineInterface): Promise<void> {
  return $.env
    .get("CCTOP_PANE_NOTIFY")
    .then((value) => {
      notifyOn = value === '1';
    })
    .catch((err: unknown) => $.ui.log(`cctop: env read failed: ${String(err)}`));
}

// `CCTOP_PANE_ENGINE=off` keeps the pane on polling; read once per session.start.
function readEngineEnv($: EngineInterface): Promise<void> {
  return $.env
    .get("CCTOP_PANE_ENGINE")
    .then((value) => {
      engineOff = value === 'off';
    })
    .catch((err: unknown) => $.ui.log(`cctop: env read failed: ${String(err)}`));
}

// `CCTOP_PANE_TRACE=1` turns the send trace on; read once per session.start.
function readTraceEnv($: EngineInterface): Promise<void> {
  return $.env
    .get("CCTOP_PANE_TRACE")
    .then((value) => {
      traceOn = value === '1';
      traceCarried.clear();
    })
    .catch((err: unknown) => $.ui.log(`cctop: env read failed: ${String(err)}`));
}

// The first 8 hex digits of the SHA-256 of `text` (the base64 as it leaves
// the plugin). A built-in; it runs only while tracing.
async function sha8(text: string): Promise<string> {
  const subtle = (globalThis as unknown as { crypto: { subtle: { digest(a: string, d: Uint8Array): Promise<ArrayBuffer> } } }).crypto.subtle;
  const bytes = new (globalThis as unknown as { TextEncoder: new () => { encode(s: string): Uint8Array } }).TextEncoder().encode(text);
  const digest = new Uint8Array(await subtle.digest('SHA-256', bytes));
  let hex = '';
  for (const b of digest.subarray(0, 4)) hex += b.toString(16).padStart(2, '0');
  return hex;
}

// One trace line for a picture leaving the pane (#74), to the debug log only:
// `cctop: send blit|tree <key> <bytes>B <sha8> <epoch ms>`. A no-op while off.
// The hash runs off the caller (a render hook among them).
function traceSend($: EngineInterface, how: 'blit' | 'tree', key: string, data: string): void {
  if (!traceOn) return;
  traceCarried.set(key, data);
  const at = Date.now();
  void sha8(data).then(
    (hash) => $.ui.log(`cctop: send ${how} ${key} ${data.length}B ${hash} ${at}`, { to: 'debug' }),
    (err: unknown) => $.ui.log(`cctop: send trace unavailable: ${String(err)}`, { to: 'debug' }),
  );
}

// Every `Image` of a returned tree whose source its key did not carry yet.
function traceTree($: EngineInterface, tree: RenderNode): void {
  if (!traceOn || typeof tree === 'string') return;
  const node = tree as { type?: unknown; props?: { key?: unknown; source?: { png?: unknown } }; children?: RenderNode[] };
  if (node.type === 'Image' && typeof node.props?.key === 'string' && typeof node.props.source?.png === 'string') {
    if (traceCarried.get(node.props.key) !== node.props.source.png) traceSend($, 'tree', node.props.key, node.props.source.png);
  }
  for (const child of node.children ?? []) traceTree($, child);
}

// What the terminal says of itself, one literal `$.env.get` each (the
// validator reads the names off the source). Unset and empty are absent.
async function readChartsEnv($: EngineInterface, config: string | undefined): Promise<ChartsEnv> {
  const set = (v: string | undefined): string | undefined => (typeof v === 'string' && v !== '' ? v : undefined);
  const [override, termProgram, term, kitty, tmux, zellij, screen, noColor] = await Promise.all([
    $.env.get("CCTOP_PANE_CHARTS"),
    $.env.get("TERM_PROGRAM"),
    $.env.get("TERM"),
    $.env.get("KITTY_WINDOW_ID"),
    $.env.get("TMUX"),
    $.env.get("ZELLIJ"),
    $.env.get("STY"),
    $.env.get("NO_COLOR"),
  ]);
  const env: ChartsEnv = {
    kitty: set(kitty) !== undefined,
    tmux: set(tmux) !== undefined,
    zellij: set(zellij) !== undefined,
    screen: set(screen) !== undefined,
  };
  if (set(noColor) !== undefined) env.noColor = true;
  if (set(override) !== undefined) env.override = set(override);
  if (config !== undefined) env.config = config;
  if (set(termProgram) !== undefined) env.termProgram = set(termProgram);
  if (set(term) !== undefined) env.term = set(term);
  return env;
}

// What decides about motion (#80): the terminal's own words, read beside
// what `readChartsEnv` already knows.
async function readMotionEnv($: EngineInterface, charts: ChartsEnv, config: string | undefined): Promise<MotionEnv> {
  const [override, termVersion, lcTerminal] = await Promise.all([$.env.get("CCTOP_PANE_MOTION"), $.env.get("TERM_PROGRAM_VERSION"), $.env.get("LC_TERMINAL")]);
  const { termProgram, tmux, zellij, screen, noColor } = charts;
  return {
    ...(override ? { override } : {}),
    ...(config !== undefined ? { config } : {}),
    ...(termProgram !== undefined ? { termProgram } : {}),
    ...(termVersion ? { termVersion } : {}),
    ...(lcTerminal ? { lcTerminal } : {}),
    tmux: tmux === true,
    zellij: zellij === true,
    screen: screen === true,
    ...(noColor === true ? { noColor } : {}),
  };
}

// `[pane]` from `cctop query config`: `charts` and `motion`, each undefined
// when the binary is missing, older than it, or answers something else.
function readPaneConfig($: EngineInterface): Promise<{ charts?: string; motion?: string }> {
  return $.process
    .run(['cctop', 'query', 'config'], { timeoutMs: VERSION_TIMEOUT_MS })
    .then((result) => {
      if (result.exitCode !== 0) return {};
      const { charts, motion } = (JSON.parse(result.stdout) as { pane?: { charts?: unknown; motion?: unknown } }).pane ?? {};
      return { ...(typeof charts === 'string' ? { charts } : {}), ...(typeof motion === 'string' ? { motion } : {}) };
    })
    .catch(() => ({}));
}

// US-006: compile charts.wasm once (a literal path, here, for the validator),
// read the terminal's environment and the config, decide picture or cells,
// and tell the marker. A wasm that will not load is logged once and leaves
// the cells the query carries. Never awaited by a hook; `detected` settles
// when detectBinary has put its answer in the model.
async function initCharts($: EngineInterface, detected: Promise<void>): Promise<void> {
  const runtime = await startCharts(
    () => $.wasm.compile('./charts.wasm'),
    (text) => $.ui.log(text),
  );
  chartRenderer = runtime.renderer;
  // The config is the binary's to say: only asked once it is known to be there.
  await detected;
  const config = model.binary === 'present' ? await readPaneConfig($) : {};
  const env = await readChartsEnv($, config.charts);
  apply($, { type: 'motion.info', env: await readMotionEnv($, env, config.motion) });
  apply($, { type: 'charts.info', info: { env, probe: 'unknown', wasm: runtime.wasm } });
  // The want asks for frames where charts may move.
  if (motionOf(model).on) poller?.reschedule();
  updateMarker($);
}

// Claude Code's theme, as `/config` lists it: light or dark (#78). Read at
// session.start and at each open (another session may have changed it), never
// awaited by a hook. Unreadable: what was known stays, dark at first, logged
// once per session.
async function readPalette($: EngineInterface): Promise<void> {
  try {
    const row = (await $.config.list()).find((r) => r.key === 'theme');
    setPalette($, paletteOf(row?.value));
  } catch (err) {
    if (paletteFailureLogged) return;
    paletteFailureLogged = true;
    $.ui.log(`cctop: theme unreadable, charts drawn for a ${model.palette} one: ${String(err)}`, { to: 'debug' });
  }
}

// The charts, their key and the accents in the other palette: the engine is
// told (the want carries it), or the overview is read again (overviewChanged).
function setPalette($: EngineInterface, palette: Palette): void {
  if (model.palette === palette) return;
  apply($, { type: 'charts.palette', palette });
  updateMarker($);
  poller?.reschedule();
}

// How the pane draws charts now: `Image` or `Raster`.
export function chartsMode(): ChartsMode {
  return modeOf(model);
}

// The wasm renderer, or null when it would not load.
export function chartsRenderer(): ChartRenderer | null {
  return chartRenderer;
}

// The probe blit (§5.3): inside tmux, once the probe's own 1-cell `Image` is
// mounted, its tiny source is blitted once. A `deny` naming the alt means the terminal
// draws the alt, so the session is cells; `fix` (tmux's passthrough) goes to
// the marker. A deny that says nothing of the terminal (not mounted yet, no
// surface) leaves it unknown: a later render tries again, PROBE_TRIES times.
export async function probeCharts($: EngineInterface, requestId: string, key: string, png: string): Promise<void> {
  if (model.charts === null || model.charts.probe !== 'unknown') return;
  try {
    probeTries += 1;
    traceSend($, 'blit', key, png);
    const answer = await $.ui.blit({ requestId, key, source: { png } });
    const probe = probeOf(answer);
    if (probe === 'unknown') return;
    apply($, { type: 'charts.probe', probe, ...(answer.fix !== undefined ? { fix: answer.fix } : {}) });
    updateMarker($);
    invalidateNow($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
  } catch (err) {
    $.ui.log(`cctop: chart probe failed: ${String(err)}`);
  }
}

// After a `disabled` / `no-channel` answer nothing more is asked: no call,
// and the reset timers already booked are dropped.
function sendNotify($: EngineInterface, text: string, key: string, options: { at?: number; untilBack?: boolean } = {}): void {
  if (notifyState.disabled) return;
  $.ui
    .notify(text, { title: 'cctop', key, ...options })
    .then((result) => {
      const line = noteResult(notifyState, key, result);
      if (line !== null) $.ui.log(line);
      if (notifyState.disabled) clearResetTimers();
    })
    .catch((err: unknown) => {
      const line = noteFailure(notifyState, key, err);
      if (line !== null) $.ui.log(line);
    });
}

// A NOW nudge notifies once per fire; one that was snoozed or acted on is
// taken back.
function notifyNudge($: EngineInterface, c: NonNullable<ReturnType<typeof coachOf>>): void {
  if (!notifyOn) return;
  // Without a fire time there is no fire identity to notify once per: none.
  const n = c.nudge !== null && c.nudge.firedAt !== null ? c.nudge : null;
  const fire = n === null ? null : String(n.firedAt);
  const todo = nudgeActions(
    notifyState,
    n === null || fire === null ? null : { ruleId: n.id, fireId: fire, urgency: n.cls === 'NOW' || n.cls === 'NEXT' ? n.cls : 'LATER', headline: n.line1 },
    settledRules(model.query.coach, notifyState, n === null || fire === null ? null : { ruleId: n.id, fireId: fire }),
  );
  for (const key of todo.cancel) $.ui.cancelNotify(key).catch((err: unknown) => $.ui.log(`cctop: cancelNotify failed: ${String(err)}`));
  for (const item of todo.notify) sendNotify($, item.text, item.key);
}

// A window at 90 % or more books its reset: a timer here for the wait to its
// resets_at, and the notification (`untilBack`, no `at`) sent when it fires.
// A new resets_at replaces the timer; a window that fell below the threshold
// cancels it (and the key, in case a host queued one).
function notifyResets($: EngineInterface, usage: SessionUsage, now: number): void {
  if (!notifyOn) return;
  const windows: { key: 'reset-5h' | 'reset-7d'; usedPct: number; resetsAtMs: number }[] = [];
  for (const l of usage.rateLimits) {
    const key = l.kind === 'five_hour' ? 'reset-5h' : l.kind === 'seven_day' ? 'reset-7d' : null;
    const resetsAtMs = l.resetsAt === undefined ? NaN : Date.parse(l.resetsAt);
    if (key !== null && Number.isFinite(resetsAtMs)) windows.push({ key, usedPct: l.percentUsed, resetsAtMs });
  }
  for (const key of resetCancels(notifyState, windows)) {
    clearResetTimer(key);
    $.ui.cancelNotify(key).catch((err: unknown) => $.ui.log(`cctop: cancelNotify failed: ${String(err)}`));
  }
  for (const item of resetActions(notifyState, windows, now)) bookReset($, item.text, item.key, Math.max(1, item.at - now));
}

function bookReset($: EngineInterface, text: string, key: string, waitMs: number): void {
  clearResetTimer(key);
  resetTimers.set(
    key,
    $.clock.after(waitMs, () => {
      resetTimers.delete(key);
      if (resetFired(notifyState, key)) sendNotify($, text, key, { untilBack: true });
    }),
  );
}

function clearResetTimer(key: string): void {
  resetTimers.get(key)?.cancel();
  resetTimers.delete(key);
}

function clearResetTimers(): void {
  for (const t of resetTimers.values()) t.cancel();
  resetTimers.clear();
}

// The person's Stop: the running turn ends now rather than at the next poll,
// and a round runs at once (turn.complete may not follow an interrupt).
function noteStop($: EngineInterface): void {
  apply($, { type: 'turn.stop', at: Date.now() });
  followState($);
  poller?.pollNow();
}

// `session.state`: the one source for busy, waiting and idle where Claude
// Code has it. A prompt that waits on the person is read at once, since the
// cadence drops to the idle one, and so is the end of a busy this load did
// not see start (the first open's own command): its rounds left out the
// advice. At idle, a note held back by a turn this load did not see start
// is placed.
function noteState($: EngineInterface, status: TurnState): void {
  // Joined holds until the first idle, through a prompt that waited.
  const joined = model.turn.isJoined && model.turn.state !== 'idle';
  apply($, { type: 'session.state', status });
  followState($);
  if (status === 'waiting' || (status === 'idle' && joined)) poller?.pollNow();
  if (status === 'idle') {
    placeNotes($, false, false);
    turnEndedHidden();
  }
}

// A main turn ended while the pane is hidden (its poller paused): one round
// of the coach and the summary, so toasts, notifications and placed rows
// still come at the turn's end. Nothing while idle, and nothing closed.
function turnEndedHidden(): void {
  if (model.open && model.visibility === 'hidden' && poller?.paused() === true) void poller.tick(HIDDEN_VERBS);
}

// The poll cadence and the clock step, as the turn state now asks.
function followState($: EngineInterface): void {
  poller?.reschedule();
  followClock($);
}

// A busy main turn in a shown pane: the clock steps by the second.
function clockTicks(): boolean {
  return model.open && model.visibility !== 'hidden' && model.turn.state === 'busy' && turnRunning(model);
}

// Starts or stops the clock step as clockTicks() now says.
function followClock($: EngineInterface): void {
  if (!clockTicks()) {
    stopClockTimer();
    return;
  }
  if (clockTimer === null) clockTimer = $.clock.every(CLOCK_TICK_MS, () => clockTick($));
}

function clockTick($: EngineInterface): void {
  if (!clockTicks()) {
    stopClockTimer();
    return;
  }
  requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
}

function stopClockTimer(): void {
  clockTimer?.cancel();
  clockTimer = null;
}

// What the coach view's Buttons do. None of it acts on the session: `fill`
// drafts in an empty prompt box (never submits, never replaces a draft; the
// card then says nothing was sent), `copy` puts a rule or a setting on the
// clipboard and says which settings file it belongs in, `openSettings`
// opens that file in the person's editor (cctop never writes it), `snooze`
// and `gotIt` ask the binary (queued for the TUI while it runs) and take its
// answer; `agents`, `light` and `next` are view state.
function coachActions($: EngineInterface): CoachActions {
  return {
    fill: (text) => fillPrompt($, text),
    copy: (text, kind) => copySetting($, text, kind),
    openSettings: (kind) => openSettings($, kind),
    snooze: (rule) => snoozeRule($, rule, '--snooze'),
    gotIt: (rule) => snoozeRule($, rule, '--snooze-session'),
    // A card placed in the transcript is pressable while the pane is closed:
    // then the press opens it on the agents view.
    agents: () => {
      if (model.open) selectView($, 'agents');
      else openPane($, 'agents').catch((err: unknown) => $.ui.log(`cctop: open failed: ${String(err)}`));
    },
    light: (light: LightId | 'none') => apply($, { type: 'coach.light', light }),
    next: (id) => apply($, { type: 'coach.next', id }),
    body: (body) => apply($, { type: 'coach.body', body }),
    act: (id) => openAct($, id),
  };
}

// Notes where they happened (US-010): a NOW nudge (`nudge-<fire time>`) and
// a located cache miss that came after the first summary (`miss-<turn>`) are
// placed at the transcript's end once each, and only between turns, so they
// land at the turn end. Display only: nothing is written to the transcript.
function placeNotes($: EngineInterface, coachMoved: boolean, summaryMoved: boolean): void {
  const nudge = nudgePlacement(coachOf(model.query.coach));
  const misses = missPlacements(model.query.summary);
  // What was already there when each answer first arrived (since the load
  // or the last open) is taken as history, mid-turn or not. Only an answer
  // that just arrived counts: the other verb's may be from before a close.
  if (coachMoved && model.query.coach !== undefined && !standingTaken.coach) {
    standingTaken.coach = true;
    if (nudge !== null) standing.add(nudge.id);
  }
  if (summaryMoved && model.query.summary !== undefined && !standingTaken.summary) {
    standingTaken.summary = true;
    for (const m of misses) standing.add(m.id);
  }
  if (!turnRunning(model)) {
    for (const { id, row } of [...(nudge === null ? [] : [nudge]), ...misses]) {
      if (placedRows.has(id) || standing.has(id)) continue;
      placedRows.set(id, row);
      $.ui.place({ id }).catch((err: unknown) => $.ui.log(`cctop: place ${id} failed: ${String(err)}`));
    }
  }
  // A card whose nudge left the slot is redrawn as its settled line, pane open or not
  // (only a coach change can settle one; an open pane already redraws on every change).
  if (coachMoved && !model.open && [...placedRows.values()].some((r) => r.kind === 'nudge')) {
    requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
  }
}

// What the act dialog's buttons do: the coach card's own (one implementation
// for both). Two differences: a fill, or a switch to the agents view, hands
// the keyboard back first (the dialog holds it; a fill is refused under a
// dialog), and the outcome is drawn in the dialog (`notice`), since toasts
// are held while it is open.
function actActions($: EngineInterface): ActActions {
  const card = coachActions($);
  const then = (run: () => void): void => {
    closeAct($).then(run, run);
  };
  return {
    ...card,
    fill: (text) => then(() => card.fill(text)),
    agents: () => then(() => card.agents()),
    select: (id) => apply($, { type: 'act.select', id }),
    jump: (agentId) => then(() => viewAgent($, agentId)),
  };
}

// `a` or a press on the nudge: the dialog opens (an open id is retitled)
// with the keyboard, Esc to close it, and every other plugin's toasts held.
// Called from a press, so it is placed at any width; a refusal is a toast.
function openAct($: EngineInterface, id?: string): void {
  apply($, { type: 'act.open', id: id ?? null });
  $.ui
    .open({ id: ACT_ID, title: 'cctop · act', focus: true, closeOnEscape: true, holdToasts: true, rows: ACT_ROWS })
    .then((opened) => {
      if (opened.isPlaced === false) {
        apply($, { type: 'act.close' });
        $.ui.toast(`cctop: the act dialog was not shown (${opened.reason ?? 'no room'})`);
      }
    })
    .catch((err: unknown) => {
      apply($, { type: 'act.close' });
      $.ui.log(`cctop: act dialog failed: ${String(err)}`);
    });
}

function closeAct($: EngineInterface): Promise<void> {
  if (!model.actOpen) return Promise.resolve();
  return $.ui.close({ id: ACT_ID }).then(() => {
    apply($, { type: 'act.close' });
  });
}

// A toast; while the dialog is open the words are drawn in it instead (toasts
// are held while it is open and would reappear after it closes).
function notice($: EngineInterface, text: string): void {
  if (model.actOpen) apply($, { type: 'act.note', text });
  else $.ui.toast(text);
}

// A fill never replaces what the person is typing: the box is read first,
// and only an empty one is filled. The fill appends (`$.prompt.fill`
// replaces by default), which on an empty box is the same text, and keeps a
// draft typed between the read and the fill. A draft, or a box cctop cannot
// read, keeps the draft and says so; a box already holding this very text is
// left as it is and counts as filled.
function fillPrompt($: EngineInterface, text: string): void {
  readPromptBox($)
    .then((box) => {
      if (box === text) {
        apply($, { type: 'coach.filled', text });
        return;
      }
      if (box !== '') {
        notice($, DRAFT_KEPT);
        return;
      }
      // `append`, so a draft typed after the read is never replaced; read
      // once more, and a box holding more than the fill is the person's
      // text with ours after it: no "it's in your prompt box, press Enter".
      return $.prompt
        .fill({ text, mode: 'append' })
        .then(({ isFilled }) => (isFilled ? readPromptBox($) : undefined))
        .then((after) => {
          if (after === undefined) {
            notice($, 'cctop: the prompt box is busy — the action was not filled');
            return;
          }
          if (after !== null && after !== text) {
            notice($, MIXED_FILL);
            return;
          }
          apply($, { type: 'coach.filled', text });
        });
    })
    .catch((err: unknown) => $.ui.log(`cctop: prompt.fill failed: ${String(err)}`));
}

// The prompt box's draft; null when it cannot be read (a host without
// `$.prompt.read`, or a read that failed), which a fill treats as a draft.
function readPromptBox($: EngineInterface): Promise<string | null> {
  // Called inside the chain: a host without the noun throws there, not here.
  return Promise.resolve()
    .then(() => $.prompt.read())
    .then(
      (box) => (typeof box?.text === 'string' ? box.text : null),
      () => null,
    );
}

// While the card says a fill is in the box, each poll looks at the box once:
// emptied (sent, cleared, deleted), the line goes before the next turn does.
function checkFilled($: EngineInterface): void {
  if (model.coachFilled === null) return;
  const filled = model.coachFilled;
  readPromptBox($)
    .then((box) => {
      if (box === '' && model.coachFilled === filled) apply($, { type: 'coach.filled', text: null });
    })
    .catch((err: unknown) => $.ui.log(`cctop: prompt.read failed: ${String(err)}`));
}

// The settings file an action concerns, read when pressed (`/cd` moves the
// root): the project's `.claude/settings.local.json` for an allow rule, the
// person's `~/.claude/settings.json` for a setting; null when HOME is unset
// (no shell expands `~`, so there is nothing to hand `open`).
async function settingsFile($: EngineInterface, kind: SettingsKind): Promise<string | null> {
  if (settingsScope(kind) === 'project') return settingsPath('project', await $.session.root(), '');
  const home = await $.env.get('HOME');
  return typeof home === 'string' && home !== '' ? settingsPath('user', '', home) : null;
}

// The copy first: a settings path that cannot be looked up (no session
// root, no HOME) still gets the notice, naming the file the way a person
// finds it by hand.
function copySetting($: EngineInterface, text: string, kind: SettingsKind): void {
  $.ui
    .copy({ text })
    .then(async (copied) => {
      if (!copied.isCopied) {
        notice($, `cctop: nothing was copied (${copied.reason})`);
        return;
      }
      const path = await settingsFile($, kind).catch(() => null);
      const byHand = settingsScope(kind) === 'project' ? PROJECT_SETTINGS : USER_SETTINGS;
      notice($, copiedText(text, kind, path ?? byHand));
    })
    .catch((err: unknown) => $.ui.log(`cctop: copy failed: ${String(err)}`));
}

// `open` on macOS, `xdg-open` on Linux: the person's editor shows the file,
// and what they change there is theirs. A file that is not there yet is not
// created: the toast says so.
function openSettings($: EngineInterface, kind: SettingsKind): void {
  settingsFile($, kind)
    .then(async (path) => {
      if (path === null) {
        notice($, `cctop: HOME is not set: open ${USER_SETTINGS} in your editor`);
        return;
      }
      const opener = openerFor(model.sessionFacts?.platform);
      if (opener === null) {
        notice($, `cctop: open ${path} in your editor`);
        return;
      }
      const result = await $.process.run([opener, path], { timeoutMs: 5000 });
      notice(
        $,
        result.exitCode === 0
          ? `cctop: opened ${path} in your editor. cctop never edits it`
          : `cctop: could not open ${path} (is it there?): open it in your editor`,
      );
    })
    .catch((err: unknown) => $.ui.log(`cctop: opening settings.json failed: ${String(err)}`));
}

function snoozeRule($: EngineInterface, rule: string, flag: '--snooze' | '--snooze-session'): void {
  const id = model.sessionId;
  if (id === null) return;
  $.process
    .run(['cctop', 'query', 'coach', flag, rule, '--session', id, '--surface', 'pane', ...verbArgs('coach', model)], { timeoutMs: 5000 })
    .then((result) => {
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}`);
      // The session rotated (`/clear`) while the binary ran: the answer is
      // the old session's coach, not the new one's.
      if (model.sessionId !== id) return;
      const answer = JSON.parse(result.stdout) as { snooze?: unknown };
      if (typeof answer.snooze === 'string') notice($, `cctop: ${answer.snooze}`);
      apply($, { type: 'query', verb: 'coach', data: answer });
      // The engine last sent the coach before the snooze: the next comes in full.
      const has = isSupported(model, 'advisor-page');
      poller?.fresh(has ? ['coach', 'advisor-page'] : ['coach']);
      // The Advisor page names the tip too: without an engine it is asked for here.
      if (has) void poller?.queryNow('advisor-page');
    })
    .catch((err: unknown) => $.ui.log(`cctop: snooze failed: ${String(err)}`));
}

function apply($: EngineInterface, action: Action): void {
  replaceModel($, reduce(model, action));
}

// Every clock reading of the module: the host's when it resolves a number,
// else the environment's own `Date.now()`. A contract change in the clock
// (2.1.271 made it resolve a Promise; issue #3) then costs the session its
// engine timestamps, not every hook: the self-check names it once.
function clockNow($: EngineInterface): Promise<number> {
  return $.clock.now().then(
    (at) => (typeof at === 'number' && Number.isFinite(at) ? at : Date.now()),
    () => Date.now(),
  );
}

// What session.start found of the `$` surfaces the module cannot do without:
// the clock resolves a number, HOME is set (the marker's path), the session
// has an id. Never throws; `now` is the clock's answer or the fallback.
type SelfCheck = { now: number; problems: string[] };

const describe = (value: unknown): string => (value === null ? 'null' : typeof value);
const message = (err: unknown): string => (err instanceof Error ? err.message : String(err));

async function selfCheck($: EngineInterface): Promise<SelfCheck> {
  const problems: string[] = [];
  let now = Date.now();
  try {
    const at = await $.clock.now();
    if (typeof at === 'number' && Number.isFinite(at)) now = at;
    else problems.push(`$.clock.now() resolved ${describe(at)}, not a number`);
  } catch (err) {
    problems.push(`$.clock.now() failed: ${message(err)}`);
  }
  try {
    const home = await $.env.get('HOME');
    if (typeof home !== 'string' || home === '') problems.push('$.env.get("HOME") is unset: no marker can be written');
  } catch (err) {
    problems.push(`$.env.get("HOME") failed: ${message(err)}`);
  }
  try {
    const id = await $.session.id();
    if (typeof id !== 'string' || id === '') problems.push(`$.session.id() answered ${describe(id)}, not a string`);
  } catch (err) {
    problems.push(`$.session.id() failed: ${message(err)}`);
  }
  return { now, problems };
}

// The one line the debug log gets at session.start: the module, the
// contract it was built against and what the self-check found, so a
// contract change reads as a cause (`cctop pane status` relays the marker's
// `selfCheck`), not as a failure per hook.
export function selfCheckLine(version: string | null, check: SelfCheck): string {
  const who = `cctop: plugin ${version ?? '?'} (hooks contract ${TESTED_WITH}) loaded`;
  if (check.problems.length === 0) return `${who}; self-check ok`;
  return (
    `${who}; self-check failed: ${check.problems.join('; ')} — ` +
    `the Claude Code running this is newer than ${TESTED_WITH} and changed the contract, or the environment is unusual; ` +
    'update the plugin (claude plugin marketplace update cctop && claude plugin update cctop@cctop) or report it with `claude --version`'
  );
}

// After session.start's `next(e)`: the manifest first, so the line and the
// marker name the version (a `-p` run used to write `version: null` — the
// read lost the race), then the line, then the marker through noteSession.
function announce($: EngineInterface, check: SelfCheck): Promise<void> {
  return readVersion($).then(() => {
    $.ui.log(selfCheckLine(model.version, check));
    return noteSession($);
  });
}

// The child calls of Claude Code 2.1.337 and later, which 2.1.332's types
// lack. The validator lets `$.process` be neither read nor tested as a value,
// so each call is cast where it is made; where `open` is missing the first
// call throws a TypeError, and the poller polls (#76).
type NewerProcess = { open: Children['open']; send: Children['send']; read: Children['read']; close: Children['close'] };

function childrenOf($: EngineInterface): Children {
  return {
    open: (request) => ($.process as unknown as NewerProcess).open(request),
    send: (args) => ($.process as unknown as NewerProcess).send(args),
    read: (args) => ($.process as unknown as NewerProcess).read(args),
    close: (args) => ($.process as unknown as NewerProcess).close(args),
  };
}

// The slice of `$` the poller runs on: the validator follows `$` only into
// functions declared in this file, so the calls are spelled here.
function pollerEngine($: EngineInterface): PollerEngine {
  return {
    child: childrenOf($),
    engineOff: () => engineOff,
    clock: { now: () => clockNow($), every: (ms, fn) => $.clock.every(ms, fn), after: (ms, fn) => $.clock.after(ms, fn) },
    process: { run: (argv, init) => $.process.run(argv, init) },
    session: { id: () => $.session.id() },
    fs: { write: (path, text) => $.fs.write(path, text) },
    ui: { log: (text, options) => $.ui.log(text, options) },
    home: () => $.env.get('HOME'),
  };
}

function makePoller($: EngineInterface): Poller {
  return createPoller(
    pollerEngine($),
    () => model,
    (next) => replaceModel($, next),
    () => rotated($),
  );
}

// Whether the `cctop` binary answers `--version`: `present` on exit 0,
// `missing` when it cannot start, exits non-zero or takes over 3 s. Runs
// after session.start's `next(e)` and is never awaited by a hook; settles
// once the answer is in the model, so the restore can follow it.
function detectBinary($: EngineInterface): Promise<void> {
  return $.process
    .run(['cctop', '--version'], { timeoutMs: VERSION_TIMEOUT_MS })
    .then(
      (result): Binary => {
        binaryError = result.exitCode === 0 ? '' : `exit ${result.exitCode}`;
        return result.exitCode === 0 ? 'present' : 'missing';
      },
      (err: unknown): Binary => {
        binaryError = (err instanceof Error ? err.message : String(err)).split('\n')[0] ?? '';
        return 'missing';
      },
    )
    .then((binary) => {
      apply($, { type: 'binary', binary });
      if (binary === 'present' && model.open) startPoller();
    })
    .catch((err: unknown) => $.ui.log(`cctop: binary detection failed: ${String(err)}`));
}

// The plugin's version for the marker file, from plugin.json under
// `$.plugin.root`; stays null when the manifest cannot be read.
function readVersion($: EngineInterface): Promise<void> {
  return $.fs
    .read(`${$.plugin.root}/${MANIFEST}`)
    .then((text) => {
      const version = (JSON.parse(text) as { version?: unknown }).version;
      if (typeof version === 'string') model = { ...model, version };
    })
    .catch((err: unknown) => $.ui.log(`cctop: plugin.json unreadable: ${String(err)}`));
}

// Reopens the pane a reload closed: `$.store` holds `{ open: true, view }`
// from the last persistPane. Only where a person is at the prompt, and only
// after the binary check, so the poller starts with the pane.
function restorePane($: EngineInterface, isInteractive: boolean): Promise<void> {
  if (!isInteractive) return Promise.resolve();
  return $.store
    .get(STORE_KEY)
    .then((saved) => {
      if (model.open || saved === null || typeof saved !== 'object') return;
      const { open, view } = saved as { open?: unknown; view?: unknown };
      if (open !== true) return;
      const known = VIEWS.find((v) => v.view === view);
      // A restore has nobody to answer; the outcome reaches the person
      // through the status line (hidden) or the pane itself.
      return openPane($, known?.view ?? 'overview').then(() => undefined);
    })
    .catch((err: unknown) => $.ui.log(`cctop: restore failed: ${String(err)}`));
}

function updateMarker($: EngineInterface): void {
  writeMarker(pollerEngine($), model).catch((err: unknown) => $.ui.log(`cctop: marker write failed: ${String(err)}`));
}

// Learns the session id after session.start; the poller's sync writes the
// marker with `open: false`, so from then on `cctop pane status` can tell
// that the hooks module runs in this session, before any pane was opened.
function noteSession($: EngineInterface): Promise<void> {
  return (poller?.sync() ?? Promise.resolve(false))
    .then(() => readSessionInfo($))
    .then(() => readAgentLimits($))
    .catch((err: unknown) => $.ui.log(`cctop: session.id failed: ${String(err)}`));
}

// `$.session.info()`: the transcript path the poller queries by and the
// data rules, platform and screen reader mode the marker carries. Read at
// session.start and on every turn (`dataRules` and `isScreenReader` can
// change: the d.ts says to read them at each use). A read that lands after
// `/clear` rotated the id is dropped: its path is the old transcript's. A
// change is written to the marker at once, so the header badge need not
// wait for a tick.
function readSessionInfo($: EngineInterface): Promise<void> {
  const sessionId = model.sessionId;
  return $.session
    .info()
    .then((info) => {
      if (model.sessionId !== sessionId) return;
      const facts: SessionFacts = {};
      if (typeof info.transcriptPath === 'string' && info.transcriptPath !== '') facts.transcriptPath = info.transcriptPath;
      if (info.platform !== undefined) facts.platform = info.platform;
      if (info.isScreenReader !== undefined) facts.isScreenReader = info.isScreenReader;
      if (info.dataRules !== undefined) facts.dataRules = [...info.dataRules];
      // Unchanged: no redraw, no marker write (every turn reads it again).
      if (JSON.stringify(model.sessionFacts) === JSON.stringify(facts)) return;
      apply($, { type: 'session.info', facts });
      updateMarker($);
    })
    .catch((err: unknown) => $.ui.log(`cctop: session.info failed: ${String(err)}`));
}

// `$.agent.limits()`: how many agents may run at once and how deep they
// nest, for the agents view's header. Read at session.start and at each
// turn.complete (the d.ts: read at each call), written to the marker when
// it changed. A read that lands after `/clear` is dropped.
function readAgentLimits($: EngineInterface): Promise<void> {
  const sessionId = model.sessionId;
  return $.agent
    .limits()
    .then((l) => {
      if (model.sessionId !== sessionId) return;
      const limits = { concurrent: l.concurrent, depth: l.depth, isBackgroundEnabled: l.isBackgroundEnabled };
      if (JSON.stringify(model.agentLimits) === JSON.stringify(limits)) return;
      apply($, { type: 'agent.limits', limits });
      updateMarker($);
    })
    .catch((err: unknown) => $.ui.log(`cctop: agent.limits failed: ${String(err)}`));
}

// `/clear` gives the session a new id and fires no session.start (the d.ts:
// "Not `/clear`"), so every turn reads the id again. When it changed, the
// model has just dropped the old session (model.ts) and, while the pane is
// open, the new one is read at once instead of at the next timer. Never
// awaited by the hook: the turn owes the pane nothing.
function followSession($: EngineInterface): void {
  poller
    ?.sync()
    .then((rotated) => (rotated ? undefined : readSessionInfo($)))
    .catch((err: unknown) => $.ui.log(`cctop: session.id failed: ${String(err)}`));
}

// The session has a new id: a turn, a round or the timer saw it first.
function rotated($: EngineInterface): void {
  // A new session is a new spool: its first failure is worth one line too.
  breakdownFailureLogged = false;
  // The old session's bookings: the next usage read books afresh.
  clearResetTimers();
  notifyState.scheduledReset.clear();
  // Before the first query of a rotated session: its transcript path
  // and the limits the model dropped with the old session.
  readSessionInfo($)
    // The engine reads the new transcript by its path, now known.
    .then(() => poller?.sync())
    .then(() => readAgentLimits($))
    .then(() => {
      if (!model.open) return;
      readUsage($);
      // Hidden: the hidden pane's round only; its showing runs the full one.
      void poller?.tick(poller.paused() ? HIDDEN_VERBS : undefined);
    })
    .catch((err: unknown) => $.ui.log(`cctop: session.id failed: ${String(err)}`));
}

function readUsage($: EngineInterface): void {
  Promise.all([$.session.usage(), clockNow($)])
    .then(([usage, at]) => {
      apply($, { type: 'usage', usage, at });
      notifyResets($, usage, at);
    })
    .catch((err: unknown) => $.ui.log(`cctop: session.usage failed: ${String(err)}`));
}

// Reads /context's breakdown (`summary`: an estimate, no token-count
// request, never `full`) and writes the spool cctop reads. Called after a
// turn.complete or session.compact has run `next(e)`, at most once per
// BREAKDOWN_DEBOUNCE_MS, and only with a session bound. A call inside the
// debounce leaves one deferred write for its end, so the last turn or
// compaction always reaches the spool. A session rotated during the reads
// writes nothing: the answer describes the new session, the path the old.
async function writeBreakdown($: EngineInterface): Promise<void> {
  const sessionId = model.sessionId;
  if (sessionId === null || !isSafeSessionId(sessionId)) return;
  const at = await clockNow($);
  if (!breakdownDue(model, at)) {
    if (breakdownTimer === null && model.lastBreakdownAt !== null) {
      breakdownTimer = $.clock.after(Math.max(1, model.lastBreakdownAt + BREAKDOWN_DEBOUNCE_MS - at), () => {
        breakdownTimer = null;
        void writeBreakdown($);
      });
    }
    return;
  }
  // Bookkeeping only (the debounce's clock): nothing on screen changes, so no redraw.
  model = reduce(model, { type: 'breakdown.read', at });
  try {
    const usage = await $.session.usage({ breakdown: 'summary' });
    if (model.sessionId !== sessionId) return;
    const text = spoolText(usage, at);
    if (text === null) return;
    const home = await $.env.get('HOME');
    if (typeof home !== 'string' || home === '') return;
    if (model.sessionId !== sessionId) return;
    await $.fs.write(`${home}/.cctop/context/${sessionId}.json`, text);
  } catch (err) {
    if (breakdownFailureLogged) return;
    breakdownFailureLogged = true;
    $.ui.log(`cctop: context breakdown spool failed: ${String(err)}`);
  }
}

// The model's name for the header, read once after session.start's `next(e)`.
function readModelName($: EngineInterface): void {
  $.session
    .model()
    .then((name) => apply($, { type: 'session.model', name }))
    .catch((err: unknown) => $.ui.log(`cctop: session.model failed: ${String(err)}`));
}

// A main step's response is in: the figures moved (context, cost, the
// cache), and one read brings them while the pane is shown. The step itself
// is never read: it can carry the model's words.
function noteStep($: EngineInterface): void {
  if (model.open && model.visibility !== 'hidden') readUsage($);
}

// `session.measure`: the figures `$.session.usage()` would answer, pushed
// after each main turn and on a moved rate limit; free, so taken whether the
// pane is open or not. Applied onto the last reading, each figure the event
// carries replacing its own (`startedAt` stays; `promptCache`, which 2.1.332
// does not send, is taken when present), so a read and a measure of the same
// moment are equal and the same figures change nothing drawn.
function noteMeasure($: EngineInterface, e: SessionMeasureInput): void {
  const usage: SessionUsage = {
    ...(model.usage ?? { startedAt: 0 }),
    context: { ...e.context },
    rateLimits: e.rateLimits.map((l) => ({ ...l })),
  };
  if (e.cost !== undefined) usage.cost = { ...e.cost };
  const cache = (e as { promptCache?: object }).promptCache;
  if (cache !== undefined) (usage as { promptCache?: object }).promptCache = { ...cache };
  clockNow($)
    .then((at) => {
      apply($, { type: 'usage', usage, at });
      // Notifications belong to the open pane (plugin/README.md): a measure
      // taken while it is closed books no reset and cancels none.
      if (model.open) notifyResets($, usage, at);
    })
    .catch((err: unknown) => $.ui.log(`cctop: session.measure failed: ${String(err)}`));
}

// Remembers `{ open, view }` so the next session.start can reopen the pane
// on the same view.
function persistPane($: EngineInterface): void {
  $.store
    .set(STORE_KEY, { open: model.open, view: model.view })
    .catch((err: unknown) => $.ui.log(`cctop: store.set failed: ${String(err)}`));
}

// The seat a render is drawn for.
function seatFor(e: RenderInput<'Pane'>): Placement {
  const seat = seatOf(e.props.placement);
  return seat === 'inline' && isTallInline(e) ? 'dock' : seat;
}

// The tallest seat above the prompt: more than the third an ordinary one has,
// to which Esc brings it back.
function isTallInline(e: RenderInput<'Pane'>): boolean {
  const rows = e.props.scroll.bodyRows;
  return isFullAsked && e.props.placement === 'inline' && rows >= FULL_MIN_ROWS && rows > (e.viewport?.rows ?? 0) * 0.4;
}

// Opens the pane (an open id is merely retitled) on `view` when given. Never
// asks for `focus`: the keyboard stays the person's. The timers and the
// poller run only while the pane is open, so they start here. Resolves to
// the sentence for the person once the engine's first render (or its
// absence, OPEN_SETTLE_MS later) says where the pane went.
async function openPane($: EngineInterface, view?: View, isFull = false): Promise<string> {
  void readPalette($);
  isFullAsked = isFull;
  // Who drew it before it was closed may be gone.
  if (!model.open) lead = null;
  // The whole window until Escape, which gives the pane back its dock.
  // The casts are for the 2.1.332 types, which have no `full`; one that refuses it opens the pane.
  const pane = { id: PANE_ID, title: 'cctop', backgroundColor: PANE_BACKGROUND };
  if (isFull) await $.ui.open({ ...pane, placement: 'full' } as typeof pane).catch(() => $.ui.open(pane));
  else await $.ui.open(pane);
  const opened = model.open;
  const label = view === undefined ? undefined : VIEWS.find((v) => v.view === view)?.label;
  const openedAt = opened ? model.openedAt : await clockNow($);
  const before = model;
  model = {
    ...model,
    open: true,
    view: view ?? model.view,
    // Opened, or asked for by name, the Overview, the Coach, the Files, the Tools, the Agents, the Events and the Advisor are their page, never what is behind it.
    ...(!opened || view === 'overview' ? { body: 'overview' } : {}),
    ...(!opened || view === 'coach' ? { coachBody: 'page' as const } : {}),
    ...(!opened || view === 'files' ? { filesBody: 'page' as const } : {}),
    ...(!opened || view === 'tools' ? { toolsBody: 'page' as const } : {}),
    ...(!opened || view === 'agents' ? { agentsBody: 'page' as const, openRun: null } : {}),
    ...(!opened || view === 'events' ? { eventsBody: 'page' as const, eventRows: EVENT_ROWS } : {}),
    ...(!opened || view === 'advisor' ? { advisorBody: 'page' as const } : {}),
    openedAt,
    visibility: opened && model.visibility === 'visible' ? 'visible' : 'unknown',
  };
  chartsChanged($, before);
  persistPane($);
  if (model.view === 'agents') void readAgents($);
  if (!opened) {
    // Whatever happened while the pane was closed is history: the first
    // coach and summary answers after this open are the placed rows'
    // baseline again, so a miss located meanwhile is not placed here.
    standingTaken = { coach: false, summary: false };
    // The id first, so a `/clear` since the last look does not wipe the
    // usage read next.
    await poller?.sync();
    // Closed while the id was read: nothing starts on a closed pane.
    if (!model.open) return 'cctop pane closed';
    if (model.binary === 'present') startPoller();
    startHeartbeat($);
    followClock($);
    readUsage($);
    updateMarker($);
  }
  const rendered = awaitRender($);
  await invalidateNow($);
  await rendered;
  updateMarker($);
  if (isFull && lastSeat === 'full' && model.visibility === 'visible') return `cctop pane fills the window (${model.bodyColumns} columns): Esc puts it back beside the transcript.`;
  if (lastSeat === 'tall' && model.visibility === 'visible') return 'cctop pane drawn above the prompt, as tall as it goes: Esc makes it small again, /tui fullscreen gives it the whole window.';
  return outcomeText(model, label);
}

// What every close does, whoever closes: the timers and the poller stop,
// the choice is remembered, the marker says `open: false`. Runs from the
// ui.close hook (any origin) and after the command's own $.ui.close, so it
// is a no-op the second time round.
function paneClosed($: EngineInterface): void {
  if (!model.open) return;
  model = { ...model, open: false, visibility: 'unknown', hiddenBy: null, lastRoundMs: null };
  poller?.stop();
  stopHeartbeat();
  stopClockTimer();
  const isRenderDue = renderOwed || renderTimer !== null;
  renderOwed = false;
  isCutHidden = false;
  stopRenderTimer();
  stopHiddenTimer();
  stopChartTimers();
  // The redraw that waited for its charts or its turn is cancelled: the act dialog, still open, asks again.
  if (isRenderDue && model.actOpen) {
    requestRender($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
  }
  unpinStatus($);
  persistPane($);
  updateMarker($);
}

async function closePane($: EngineInterface): Promise<void> {
  await $.ui.close({ id: PANE_ID });
  paneClosed($);
}

// The bar's `Full window`: the person's own press, which the engine asks for.
function openFull($: EngineInterface): void {
  openPane($, undefined, true).catch((err: unknown) => $.ui.log(`cctop: full window failed: ${String(err)}`));
}

// A view-bar press: the view changes, the choice is remembered, the pane
// redraws. Every view opens on its page, also from what is behind it.
function selectView($: EngineInterface, view: View): void {
  const before = model;
  model = { ...model, view, ...(view === 'overview' ? { body: 'overview' } : {}), ...(view === 'coach' ? { coachBody: 'page' as const } : {}), ...(view === 'files' ? { filesBody: 'page' as const } : {}), ...(view === 'tools' ? { toolsBody: 'page' as const } : {}), ...(view === 'agents' ? { agentsBody: 'page' as const, openRun: null } : {}), ...(view === 'events' ? { eventsBody: 'page' as const, eventRows: EVENT_ROWS } : {}), ...(view === 'advisor' ? { advisorBody: 'page' as const } : {}) };
  chartsChanged($, before);
  if (view === 'agents') void readAgents($);
  persistPane($);
  invalidateNow($).catch((err: unknown) => $.ui.log(`cctop: redraw failed: ${String(err)}`));
}

// The pane's tree for one render. Inline (the classic renderer's few rows
// above the prompt): the header and the Context and Limits lines only, no
// view bar. Docked: the view bar, the view, then the state of the binary and
// its query verbs beneath it. `now` is the render hook's one clock reading,
// for the elapsed times and countdowns.
function buildPane($: EngineInterface, e: RenderInput<'Pane'>, now: number): RenderElement {
  const el = $.ui.resolve(e);
  const { Box, Text } = el;
  const columns = e.props.bodyColumns;
  const seat = seatFor(e);
  if (seat === 'widget') return renderWidget(model, el);
  if (seat !== 'dock') {
    return (
      <Box flexDirection="column">
        {renderView(model, el, columns, 'inline', now)}
        {model.binary === 'missing' && <Text wrap="truncate">{INSTALL_HINT}</Text>}
      </Box>
    );
  }
  const isTerminal = e.surface === 'terminal';
  const charts: OverviewCharts = e.surface === 'terminal' ? { el: $.ui.resolve(e), pictures: picturesForRender } : { el: $.ui.resolve(e), pictures: appPictures(e.surface, columns) };
  const { Image } = charts.el;
  if (isTerminal) probeMounted = probeShown();
  const bar = viewBar($, el, columns, (e.props.placement as string) === 'full' || isTallInline(e));
  const screenRows = e.viewport?.rows;
  const height = screenRows === undefined ? undefined : (isTallInline(e) ? e.props.scroll.bodyRows : screenRows - ROWS_AROUND) - bar.rows;
  return (
    <Box flexDirection="column" {...(isTerminal ? {} : { mono: true })}>
      {bar.el}
      {renderView(model, el, columns, 'dock', now, { el, coach: coachActions($), overview: overviewActions($), agents: agentsActions($), files: filesActions($), tools: toolsActions($), events: eventsActions($), advisor: advisorActions($), charts, ...(height === undefined ? {} : { height }) })}
      {model.binary === 'missing' && !isTerminal && binaryError !== '' && <Text wrap="wrap">{`cctop did not start here: ${binaryError}`}</Text>}
      {model.binary === 'missing' && <Text wrap="truncate">{INSTALL_HINT}</Text>}
      {model.stale && <Text wrap="truncate">cctop query stale</Text>}
      {failedVerbs(model).map(({ verb, error }) => (
        <Text key={`failed-${verb}`} wrap="truncate">
          {verb}: query failed · {error}
        </Text>
      ))}
      {unsupportedVerbs(model).map((verb) => (
        <Text key={verb} wrap="truncate">
          {verb}: {UNSUPPORTED}
        </Text>
      ))}
      {isTerminal && Image !== undefined && probeMounted && (
        <Box>
          <Image key={PROBE_KEY} source={{ png: PROBE_PNG }} columns={1} rows={1} alt=" " />
        </Box>
      )}
    </Box>
  );
}

// An app's charts at its own width (#82): drawn in the render, since an SVG is
// text the wasm writes in a moment, and kept per app until they change.
function appPictures(surface: RenderSurface, columns: number): Pictures {
  const cache: SvgCache = svgs.get(surface) ?? new Map();
  svgs.set(surface, cache);
  return svgPictures(chartRenderer, jobsAt(columns), model.palette, cache);
}

// The act dialog's tree: the items and the selected one's detail, drawn by
// the dialog's own width. It is not the pane: nothing of the pane's render
// bookkeeping (visibility, the width the status line follows) is touched.
function buildAct($: EngineInterface, e: RenderInput<'Pane'>): RenderElement {
  return renderAct(model, $.ui.resolve(e), e.props.bodyColumns, actActions($), e.props.isFocused);
}

// The view bar, the pane's first row: `cctop  Overview  Tools  …`. The
// current view is an inverse Text; the others are plain Buttons (a click,
// or Enter after `ctrl+x tab` and `tab`, switches). No hotkeys but `f`, for a pane that has the keys: the docked
// pane never reads them (docs/claude-code-panels.md §5.5), and the band
// above the prompt that used to carry them cost the transcript a row, so
// the bar lives here alone. Tabs that do not fit on one line continue on
// the next, so the bar never overflows a narrow pane.
function viewBar(
  $: EngineInterface,
  el: Pick<ElementTable<'terminal'>, 'Box' | 'Text' | 'Button'>,
  columns: number,
  isFull: boolean,
): { el: RenderElement; rows: number } {
  const { Box, Text, Button } = el;
  const lines: RenderElement[][] = [
    [
      <Text wrap="truncate" color={PALETTES[model.palette].accent} bold>
        {BAR_LEAD}
      </Text>,
    ],
  ];
  let used = BAR_LEAD.length;
  let prevActive = false;
  for (const { view, label } of VIEWS) {
    const active = view === model.view;
    // Two cells between tabs; the active tab's inverse padding is one of them.
    let gap = prevActive || active ? 1 : 2;
    // The label plus two: the active tab's padding, or the `[ ]` a surface
    // may draw around a Button (the harness does; the engine's plain form
    // is the bare label), so the row never overflows on either.
    const width = label.length + 2;
    if (used + gap + width > columns) {
      lines.push([]);
      used = 0;
      gap = 0;
    }
    const line = lines.at(-1);
    if (!line) break;
    if (gap > 0) line.push(<Text wrap="truncate">{' '.repeat(gap)}</Text>);
    line.push(
      active ? (
        <Text key={view} wrap="truncate" inverse>
          {` ${label} `}
        </Text>
      ) : (
        <Button key={view} label={label} plain onPress={() => selectView($, view)} />
      ),
    );
    used += gap + width;
    prevActive = active;
  }
  // The whole window, and the way back from it. `f` presses it while the pane has the keys.
  const line = lines.at(-1);
  const wide = isFull ? FULL_BACK : FULL_LABEL;
  if (line !== undefined && used + 3 + wide.length + 2 <= columns) {
    line.push(<Text wrap="truncate">{'   '}</Text>, isFull ? <Text dimColor>{wide}</Text> : <Button key="full" label={wide} plain dimColor hotkey="f" onPress={() => openFull($)} />);
    used += 3 + wide.length + (isFull ? 0 : 3);
  }
  // While an agent's transcript is in the main view: the way back.
  if (model.viewedAgent !== null) {
    const line = lines.at(-1);
    const back = 'back to main';
    if (line !== undefined) {
      if (used + 2 + back.length + 2 > columns) {
        lines.push([]);
        used = 0;
      }
      lines.at(-1)?.push(
        <Text wrap="truncate">{used === 0 ? '' : '  '}</Text>,
        <Button key="back-to-main" label={back} plain onPress={() => viewAgent($, null)} />,
      );
      used += (used === 0 ? 0 : 2) + back.length + 2;
    }
  }
  // The session's facts right-aligned after the tabs, when they fit
  // (POC 7): `Opus 5.5 · turn 14 · 41m`.
  const facts = barFacts(model);
  if (facts !== '' && used + 2 + facts.length <= columns) {
    lines.at(-1)?.push(
      <Text wrap="truncate">{' '.repeat(columns - used - facts.length)}</Text>,
      <Text wrap="truncate" dimColor>
        {facts}
      </Text>,
    );
  }
  const bar = (
    <Box flexDirection="column">
      {lines.map((line, i) => (
        <Box key={`view-bar-${i}`} flexDirection="row">
          {line}
        </Box>
      ))}
    </Box>
  );
  return { el: bar, rows: lines.length };
}
const FULL_LABEL = 'Full';
const FULL_BACK = 'Esc: back';
// The label before the first tab: whose bar this is.
const BAR_LEAD = 'cctop';

export const register: Register = (on) => {
  model = initialModel();
  stopHeartbeat();
  stopClockTimer();
  stopRenderTimer();
  stopHiddenTimer();
  breakdownTimer?.cancel();
  breakdownTimer = null;
  renderWaiters = [];
  statusPinned = false;
  notifyOn = false;
  notifyState = initialNotifyState();
  traceOn = false;
  engineOff = false;
  traceCarried.clear();
  clearResetTimers();
  agentsAsked.clear();
  invalidatedAt = null;
  renderPending = false;
  poller?.stop();
  poller = null;
  chartRenderer = null;
  placedRows.clear();
  standing.clear();
  standingTaken = { coach: false, summary: false };
  pictures = new Map();
  renderOwed = false;
  chartsBusy = false;
  chartsAgain = false;
  stopChartTimers();
  isCutHidden = false;
  blitted.clear();
  probeTries = 0;
  probeMounted = false;
  lead = null;
  leadMisses = 0;
  isFullAsked = false;
  lastSeat = '';
  chartsColumns = null;
  resizeQuery = false;
  isHeld = false;
  svgs.clear();
  binaryError = '';
  cellFailureLogged = false;
  paletteFailureLogged = false;
  chartsQuery = false;
  chartRead = null;

  // The command is declared once the session is ready; session.start is
  // awaited before the first prompt, so the command is listed from turn one.
  // Every hook below reads the clock through the host (one round trip, the
  // cost of the hook's own dispatch again) before its `next(e)`: the
  // timestamps are the engine's, so the pane and the marker agree with it.
  // session.start checks the surfaces first and says once what it found.
  on('session.start', async ($, e, next) => {
    const check = await selfCheck($);
    breakdownFailureLogged = false;
    cellFailureLogged = false;
    paletteFailureLogged = false;
    await readNotifyEnv($);
    await readTraceEnv($);
    await readEngineEnv($);
    apply($, { type: 'session.start', at: check.now, selfCheck: check.problems.length === 0 ? 'ok' : check.problems.join('; ') });
    poller = makePoller($);
    await $.command.register({
      name: COMMAND,
      description: 'Open the cctop dashboard pane',
      argumentHint: '[view|full|close]',
      immediate: true,
    });
    const result = await next(e);
    void announce($, check);
    readModelName($);
    const detected = detectBinary($);
    void initCharts($, detected).catch((err: unknown) => $.ui.log(`cctop: charts init failed: ${String(err)}`));
    void readPalette($);
    void detected.then(() => restorePane($, e.isInteractive));
    return result;
  }).catch(($, e, next) => {
    $.ui.log(`cctop: session.start failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // `/theme` and `/config`: the charts follow at once. Right after `next(e)`
  // `$.config.list()` still answers the theme before, so the result counts.
  on('config.set', { key: 'theme' }, async ($, e, next) => {
    const result = await next(e);
    if (result.deny === undefined) setPalette($, paletteOf(result.value));
    return result;
  }).catch(($, e, next) => {
    $.ui.log(`cctop: config.set failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // While the pane is closed the turn and tool hooks keep the books and
  // follow the session id, nothing else: no timer, no poll, no usage read.
  // turn.start and turn.complete are raised for subagents and teammates too
  // (`e.agentId`): those move the agent list alone, never the main turn's books.
  on('turn.start', async ($, e, next) => {
    if (e.agentId !== undefined) {
      void readAgents($);
      return next(e);
    }
    apply($, { type: 'turn.start', at: await clockNow($) });
    void readAgents($);
    followState($);
    followSession($);
    return next(e);
  }).catch(($, e, next) => {
    $.ui.log(`cctop: turn.start failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  on('turn.complete', async ($, e, next) => {
    if (e.agentId !== undefined) {
      const answer = await next(e);
      void readAgents($);
      return answer;
    }
    apply($, { type: 'turn.complete', at: await clockNow($), durationMs: e.durationMs, reason: e.reason });
    placeNotes($, false, false);
    followState($);
    // Where Claude Code has `session.state`, its idle is the turn's end.
    if (!model.turn.isStateReported) turnEndedHidden();
    // The turn's figures come by `session.measure`, raised after it.
    const result = await next(e);
    void writeBreakdown($);
    void readAgentLimits($);
    void readAgents($);
    return result;
  }).catch(($, e, next) => {
    $.ui.log(`cctop: turn.complete failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // Observe only: the Stop is noted before any await (the d.ts: it is raised
  // before the abort and nothing waits on it), and `next(e)` is returned as is.
  on('session.stop', ($, e, next) => {
    noteStop($);
    return next(e);
  });

  // Busy, waiting or idle from the engine. 2.1.332 has no `session.state`, and
  // a hook that names an unknown event stops the whole module from loading: so
  // the glob. The matcher keeps every other `session.*` event (each transcript
  // row, each `$.session` read of any plugin) from being sent here; the cast is
  // for the 2.1.332 types, which know no `status`.
  on('session.*', { status: ['busy', 'waiting', 'idle'] } as never, ($, e, next) => {
    if ((next.event as string) === 'session.state') noteState($, (e as { status: TurnState }).status);
    return next(e);
  }).catch(($, e, next) => {
    $.ui.log(`cctop: session.state failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // The engine's measurement: the usage figures pushed, observed and passed on.
  on('session.measure', ($, e, next) => {
    noteMeasure($, e);
    return next(e);
  }).catch(($, e, next) => {
    $.ui.log(`cctop: session.measure failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // Each model request of a turn: the stream passes through untouched and
  // unread (it carries the model's words); once a main step's response is
  // in, its figures are read. A subagent's step reads nothing.
  on('turn.step', async function* ($, e, next) {
    const result = yield* next(e);
    if (e.agentId === undefined) noteStep($);
    return result;
  }).catch(async function* ($, e, next) {
    $.ui.log(`cctop: turn.step failed: ${next.error.message ?? next.error.kind}`);
    // Nothing beneath has run: pass it on. Otherwise its result stands.
    if (!next.called) return yield* next(e);
  });

  on('session.compact', async ($, e, next) => {
    apply($, { type: 'session.compact' });
    const result = await next(e);
    void writeBreakdown($);
    return result;
  }).catch(($, e, next) => {
    $.ui.log(`cctop: session.compact failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // Times every tool call around `next(e)`: a timestamp before, the result's
  // `isError` and text length after. The result itself passes through
  // untouched; a call that throws beneath us is recorded as an error.
  on('tool.call', async ($, e, next) => {
    const startedAt = await clockNow($);
    apply($, { type: 'tool.start', name: e.tool, at: startedAt });
    let result: ToolCallResult | undefined;
    try {
      result = await next(e);
      return result;
    } finally {
      apply($, {
        type: 'tool.end',
        name: e.tool,
        startedAt,
        at: await clockNow($),
        isError: result === undefined || result.isError === true,
        resultChars: result?.text?.length ?? 0,
      });
    }
  }).catch(($, e, next) => {
    $.ui.log(`cctop: tool.call failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // `/cctop-pane` toggles the pane, `/cctop-pane <view>` opens it on that
  // view, `/cctop-pane close` closes it; anything else prints the usage. An
  // open answers with where the pane went (outcomeText), never a bare
  // "opened": the person must be able to tell a docked pane from one the
  // /diff panel is hiding.
  on('command.run', { command: COMMAND }, async ($, e) => {
    const arg = e.args.trim();
    if (arg === 'close') {
      await closePane($);
      return { text: 'cctop pane closed' };
    }
    if (arg === '') {
      if (model.open) {
        await closePane($);
        return { text: 'cctop pane closed' };
      }
      return { text: await openPane($) };
    }
    const full = /^full(?:\s+(\S+))?$/.exec(arg);
    if (full !== null) {
      const wanted = VIEWS.find((v) => v.view === full[1]);
      return full[1] !== undefined && wanted === undefined ? { text: USAGE } : { text: await openPane($, wanted?.view, true) };
    }
    const view = VIEWS.find((v) => v.view === arg);
    if (view === undefined) return { text: USAGE };
    return { text: await openPane($, view.view) };
  }).catch(($, _e, next) => {
    $.ui.log(`cctop: /${COMMAND} failed: ${next.error.message ?? next.error.kind}`);
    return { text: 'cctop pane could not be opened' };
  });

  // On a build with function hooks, `/cctop` (the skill, US-001) still
  // resolves first; this replaces its prompt so the model does the same
  // thing the native command does — open the pane — instead of running
  // `cctop split`, and says nothing back into the transcript.
  on('skill.prompt', { skill: 'cctop' }, async ($) => {
    const outcome = await openPane($);
    return {
      text: `The cctop pane was just opened by the plugin; its state is: "${outcome}" Reply with exactly that sentence and nothing else. Do not run any tool.`,
    };
  }).catch(($, e, next) => {
    $.ui.log(`cctop: skill.prompt failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // The dialog's close, by Esc or by a Button: the state follows.
  on('ui.close', { id: ACT_ID }, ($, e, next) => {
    return next(e).then((result) => {
      apply($, { type: 'act.close' });
      return result;
    });
  }).catch(($, e, next) => {
    $.ui.log(`cctop: ui.close failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // Every close of the pane, the person's and an unload's as much as the
  // command's, ends the timers and the poller; a close of another pane is
  // not ours.
  on('ui.close', { id: PANE_ID }, ($, e, next) => {
    return next(e).then((result) => {
      paneClosed($);
      return result;
    });
  }).catch(($, e, next) => {
    $.ui.log(`cctop: ui.close failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // A row this plugin placed in the transcript: drawn from what was kept
  // when it was placed; another plugin's row is not ours.
  on('ui.render', { component: 'Placed' }, ($, e, next) => {
    const row = e.props.plugin === $.plugin.name ? placedRows.get(e.props.id) : undefined;
    if (row === undefined || e.surface !== 'terminal') return next(e);
    return placedTree(row, coachOf(model.query.coach), e.viewport?.columns ?? 80, $.ui.resolve(e), coachActions($));
  }).catch(($, e, next) => {
    $.ui.log(`cctop: render failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });

  // A view that throws must not take the pane down: the error is drawn in
  // one line above the last tree that built, kept in the model for that.
  // The clock is read once per render, before the tree: the frame's time.
  on('ui.render', { component: 'Pane' }, async ($, e, next) => {
    if (e.requestId === ACT_ID) return buildAct($, e);
    if (e.requestId !== PANE_ID) return next(e);
    const now = await clockNow($);
    noteRender($, e, now);
    const { Box, Text } = $.ui.resolve(e);
    try {
      const tree = buildPane($, e, now);
      // Another surface may not have the elements of this one.
      if (e.surface === lead?.surface) model = { ...model, lastTree: tree };
      probeAfterRender($);
      traceTree($, tree);
      return tree;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      $.ui.log(`cctop: render error: ${message}`);
      return (
        <Box flexDirection="column">
          <Text color="red" wrap="truncate">
            cctop render error: {message}
          </Text>
          {e.surface === lead?.surface ? model.lastTree : null}
        </Box>
      );
    }
  }).catch(($, e, next) => {
    $.ui.log(`cctop: render failed: ${next.error.message ?? next.error.kind}`);
    return next(e);
  });
};
