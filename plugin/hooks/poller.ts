// The query poller: pulls the deep metrics from the `cctop` binary with
// `cctop query round --verbs … --session <id>`, one process and one load of
// the session a tick (a binary without `round` is asked one verb after
// another), every 2 s while busy and every 10 s otherwise. A verb the binary
// lacks (per `cctop query --help`, read once) is never called; a failed or
// unparsable answer keeps the verb's previous JSON and is named in the model
// (`queryErrors`) until the verb answers again, and the model turns `stale`
// once no verb has answered for 30 s. It also follows
// the session id (`sync`): `/clear` rotates it under the running pane.
//
// Where Claude Code can hold a process open (`$.process.open`, 2.1.337 and
// later) the open pane runs one `cctop serve` instead (#76, engine.ts): no
// `cctop query` process starts while it serves, the timer only judges stale,
// and the calls below become lines to the engine. When the engine is
// missing, says no hello or exits, the pane polls as before for the rest of
// the open (`feed` in the model says which).
//
// The poller never sees `$` itself: `claude plugin validate` follows `$` only
// into functions declared in pane.tsx, so it receives `PollerEngine`, the
// slice of `$` it uses, built there by a top-level function.
import type { EngineInterface, Timer } from 'claude-code';
import { chartsDecision, chartsMarker, type ChartsMode } from './charts';
import { createEngineLink, drawsCharts, LEASE_TEXT, pollText, wantText, type Children, type DownWhy, type EngineLink, type EngineMessage, type Want } from './engine';
import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, detailOf, isSupported, motionOf, overviewShown, reduce, screenOf, turnRunning, type Action, type Feed, type Model, type QueryData, type QueryVerb } from './model';
import { MOTION_STEPS } from './motion';
import { maxTurnsFor } from './views/overview-charts';

export type PollerEngine = {
  /** `now` resolves a Promise: a host round trip since Claude Code 2.1.271 (issue #3). */
  clock: Pick<EngineInterface['clock'], 'now' | 'every' | 'after'>;
  process: Pick<EngineInterface['process'], 'run'>;
  session: Pick<EngineInterface['session'], 'id'>;
  /**
   * The plain write the marker needs, not `Pick<…['fs'], 'write'>`: since
   * Claude Code 2.1.333 `$.fs.write` is overloaded (a third `StoreCondition`
   * argument answers `StoreSetResult`), and a forwarding arrow in pane.tsx
   * cannot satisfy both overloads.
   */
  fs: { write(path: string, text: string): Promise<void> };
  ui: Pick<EngineInterface['ui'], 'log'>;
  /** `$.env.get("HOME")`: spelled in pane.tsx, the validator reads the name off its source. */
  home: () => Promise<string | undefined>;
  /** The child calls of `$.process` for `cctop serve`; absent, the pane polls. */
  child?: Children;
  /** `CCTOP_PANE_ENGINE=off`: the pane polls. */
  engineOff?: () => boolean;
};

export type Poller = {
  /** Arms the timer for the current cadence and runs a first tick; a no-op while running. */
  start(): void;
  stop(): void;
  /**
   * One round of queries; resolves at once when a round is already in
   * flight. With `verbs`, a round of those alone (the hidden pane's turn-end
   * round): it writes no marker and does not count as the pane's tick.
   */
  tick(verbs?: readonly QueryVerb[]): Promise<void>;
  /** Stops the timer while the pane is not shown; answers in flight still apply, and a `tick(verbs)` still runs. */
  pause(): void;
  /** The pane is shown again: one full round now, the timer re-armed, stale judged from here. A no-op unless paused. */
  resume(): void;
  paused(): boolean;
  /**
   * A round now, for an event that changed what the pane shows (a Stop).
   * While one is in flight, exactly one follow-up round runs after it; a
   * no-op while stopped.
   */
  pollNow(): void;
  /**
   * One verb now, outside the rounds (the overview when its charts come
   * into view or the turns that fit change); a no-op while stopped, before
   * the session is known, without the binary or for a verb it lacks.
   */
  queryNow(verb: QueryVerb, onAnswer?: () => void): Promise<void>;
  /** Re-arms the timer when the cadence changed with the turn state; a no-op while stopped. */
  reschedule(): void;
  running(): boolean;
  /**
   * Reads `$.session.id()` again and follows it: learns the id the first
   * time, and when a known id changed (`/clear` rotates it in place, with no
   * session.start) drops the old session from the model, closes its marker
   * and writes the new one. Resolves to whether a known id changed. Runs
   * whether or not the binary is present or the poller started. `known`
   * is the id when the caller has it (session.load's `next(e)`).
   */
  sync(): Promise<boolean>;
  /** The engine's lease, sent every heartbeat while it serves (it ends itself after a minute without a line). */
  lease(): void;
  /** These verbs in full at the engine's next answer (the pane applied one itself: a snooze's coach). */
  fresh(verbs: readonly QueryVerb[]): void;
};

export const BUSY_POLL_MS = 2000;
export const IDLE_POLL_MS = 10000;
export const STALE_AFTER_MS = 30000;
export const QUERY_TIMEOUT_MS = 5000;
/** For `query round`: one load of the session and, for the overview, one of its parent. */
export const ROUND_TIMEOUT_MS = 20000;

/** A round takes at most about this share of the wall clock: the interval is at least this many times the last round's duration. */
export const SLOW_FACTOR = 4;
/** The longest interval a slow round stretches the poll to. */
export const MAX_POLL_MS = 60_000;

/**
 * How often to poll: every 2 s while the session is busy, every 10 s idle or
 * waiting on the person, and at least SLOW_FACTOR times the last full round's
 * duration (a slow machine, a large session), up to a minute.
 */
export function pollInterval(model: Model, lastRoundMs?: number | null): number {
  const base = model.turn.state === 'busy' ? BUSY_POLL_MS : IDLE_POLL_MS;
  return Math.min(MAX_POLL_MS, Math.max(base, SLOW_FACTOR * (lastRoundMs ?? 0)));
}

/** When the pane turns stale with no answer: 30 s, or three intervals once a slow round stretched them. */
export function staleAfter(intervalMs: number): number {
  return Math.max(STALE_AFTER_MS, 3 * intervalMs);
}

// The `Commands:` block of `cctop query --help`: one verb per line up to the
// blank line before `Options:`.
function helpCommands(help: string): Set<string> {
  const lines = help.split('\n');
  const start = lines.findIndex((line) => line.trim() === 'Commands:');
  const found = new Set<string>();
  if (start < 0) return found;
  for (const line of lines.slice(start + 1)) {
    if (line.trim() === '') break;
    const verb = /^\s+([a-z][\w-]*)/.exec(line)?.[1];
    if (verb) found.add(verb);
  }
  return found;
}

/** The verbs the binary lists, of those the pane knows. */
export function parseQueryVerbs(help: string): QueryVerb[] {
  const found = helpCommands(help);
  return QUERY_VERBS.filter((verb) => found.has(verb));
}

/** Whether the binary answers several verbs over one load. */
export function hasRound(help: string): boolean {
  return helpCommands(help).has('round');
}

/**
 * Whether `cctop query --help` lists `--columns` (#77) and `--palette` (#78)
 * among its options: the overview then carries its charts drawn at the pane's
 * width in its palette. A binary between the two refuses `--palette`, so it is
 * asked for neither. An older one has `--columns` only under `query coach`,
 * whose help this is not.
 */
export function hasColumns(help: string): boolean {
  const lines = help.split('\n');
  const start = lines.findIndex((line) => line.trim() === 'Options:');
  if (start < 0) return false;
  const found = new Set<string>();
  for (const line of lines.slice(start + 1)) {
    if (line.trim() === '') break;
    const option = /^\s+(?:-\w, )?--([a-z-]+)/.exec(line)?.[1];
    if (option) found.add(option);
  }
  return found.has('columns') && found.has('palette');
}

// The marker's `facts` (cctop's header badges read them), without the
// transcript path: the binary is told that by the poller's argv, not the marker.
// `dataRules` is what the engine says now: each marker write reflects the
// current value, so it is rewritten when it changes (the d.ts: "do not keep it").
function markerFacts(model: Model): Record<string, unknown> | undefined {
  const f = model.sessionFacts ?? {};
  const out: Record<string, unknown> = {};
  if (f.dataRules !== undefined) out.dataRules = f.dataRules;
  if (f.platform !== undefined) out.platform = f.platform;
  if (f.isScreenReader !== undefined) out.isScreenReader = f.isScreenReader;
  if (model.agentLimits !== null) out.agentLimits = model.agentLimits;
  return Object.keys(out).length === 0 ? undefined : out;
}

// Whether an id can name a file under `~/.cctop`: the rule of
// `is_safe_session_id` in src/status.rs, so no id reaches another folder.
export function isSafeSessionId(id: string): boolean {
  return /^[A-Za-z0-9_-]{1,128}$/.test(id);
}

// The marker other cctop processes read to learn what the pane is doing in
// this session: `cctop split` refuses a second dashboard while it is open
// (US-009) and `cctop pane status` reports it. Written once the module knows
// its session id (so `loaded: true` alone proves the hooks module runs in
// this session), on open, on every tick, every 10 s by the open pane's own
// heartbeat (pane.tsx; a hidden pane does not poll), and with `open: false`
// on ui.close.
// `$.fs` cannot delete, so a reader treats `open: false` or a `heartbeatAt`
// older than 30 s as "not open".
export async function writeMarker($: PollerEngine, model: Model): Promise<void> {
  if (model.sessionId === null || !isSafeSessionId(model.sessionId)) return;
  const home = await $.home();
  if (home === undefined) return;
  const now = await $.clock.now();
  const marker = {
    version: model.version,
    // The contract the module was built against and what its session.start
    // self-check found, so `cctop pane status` pairs the running module with
    // `claude --version` and relays a cause when a surface moved (issue #4).
    testedWith: TESTED_WITH,
    selfCheck: model.selfCheck,
    sessionId: model.sessionId,
    loaded: true,
    loadedAt: model.loadedAt === null ? null : new Date(model.loadedAt).toISOString(),
    openedAt: model.openedAt === null ? null : new Date(model.openedAt).toISOString(),
    heartbeatAt: new Date(now).toISOString(),
    open: model.open,
    // Where the engine drew it last and whether it still does; `unknown`
    // before the first render after an open (docs/claude-code-panels.md §5.4).
    visibility: model.visibility,
    placement: model.placement,
    bodyColumns: model.bodyColumns,
    viewportColumns: model.viewportColumns,
    facts: markerFacts(model),
    // Pictures or cells, whether charts.wasm loaded (`cctop pane status` prints it), and the palette.
    charts: model.charts === null ? undefined : { ...chartsMarker(model.charts), palette: model.palette },
    // Whether a changed chart eases to its new values, and which switch said so (#80).
    motion: model.charts === null || model.motion === null ? undefined : motionOf(model),
    // One `cctop serve`, or polling and why (#76).
    feed: model.feed,
  };
  await $.fs.write(`${home}/.cctop/pane/${model.sessionId}.json`, JSON.stringify(marker));
}

/**
 * What a verb takes beyond the session: the overview keeps as many turns as
 * the pane's body draws at two cells a turn, the TUI's sizing for the same
 * width (none before the first render: the binary's default), and, from a
 * binary that lists `--columns` and `--palette`, comes with its charts drawn
 * at that width in the theme's palette: the page's, or those of the detail
 * that is open (#79: only a binary that sent a page can have one open). The
 * coach comes that way while its page shows (#88), and then the overview is not asked.
 */
export function verbArgs(verb: QueryVerb, model: Model): string[] {
  if (verb === 'coach' && screenOf(model) === 'coach' && model.isColumnsSupported && isDrawable(model.bodyColumns)) {
    return ['--columns', String(model.bodyColumns), '--palette', model.palette, '--body', 'coach'];
  }
  if (verb !== 'overview' || model.bodyColumns === null) return [];
  const turns = ['--max-turns', String(maxTurnsFor(model.bodyColumns))];
  if (!model.isColumnsSupported || !isDrawable(model.bodyColumns)) return turns;
  const detail = detailOf(model);
  return [...turns, '--columns', String(model.bodyColumns), '--palette', model.palette, ...(detail === null ? [] : ['--body', detail])];
}

/** The binary takes 1 to 1024 columns; any other body is drawn by the wasm. */
const isDrawable = (columns: number | null): columns is number => columns !== null && columns >= 1 && columns <= 1024;

/** The picture-or-cells mode the charts are drawn in now (cells before the decision). */
function chartsModeOf(model: Model): ChartsMode {
  return model.charts === null ? 'cells' : chartsDecision(model.charts).mode;
}

/**
 * The verbs a round asks now: those the binary has, the slow ones only
 * between turns, the overview's only while its charts show, and of `only`
 * when given.
 */
export function wantedVerbs(model: Model, only?: readonly QueryVerb[]): QueryVerb[] {
  const running = turnRunning(model);
  return QUERY_VERBS.filter(
    (verb) =>
      isSupported(model, verb) &&
      // A tick during a turn is the coach's: the slow verbs wait for its end.
      !(running && IDLE_ONLY_VERBS.includes(verb)) &&
      // The overview's charts are read only while body 1 shows them.
      (!SHOWN_ONLY_VERBS.includes(verb) || overviewShown(model)) &&
      (only === undefined || only.includes(verb)),
  );
}

/** `onRotated`: the session has a new id, whoever noticed it first (a turn, a round or the timer). */
export function createPoller($: PollerEngine, getModel: () => Model, setModel: (model: Model) => void, onRotated?: () => void): Poller {
  let active = false;
  // The pane is open but not shown: no timer, no full round.
  let isPaused = false;
  let timer: Timer | null = null;
  let timerMs = 0;
  let inflight: Promise<void> | null = null;
  // Counts the stops: an answer from a query begun before the last stop is dropped.
  let generation = 0;
  // A pollNow arrived while a round ran: one more round follows it.
  let followUp = false;
  // When the poller started; stands in for `queryAt` until the first success.
  let startedAt = 0;
  // Verbs that failed since their last success, so each failure is logged once.
  const failing = new Set<string>();
  // Each query's number, and per verb the newest one applied: a round's
  // query and a `queryNow` of the same verb can overlap (a resize asks the
  // overview again with a new --max-turns), and an older answer landing
  // after a newer one is dropped.
  let asked = 0;
  const applied = new Map<QueryVerb, number>();
  // The text of each verb's last applied answer (#73): an answer whose text
  // is the same is not applied again, so it builds no model and no render.
  // Between two clock steps every answer is byte-identical (#72), so a text
  // that changed holds new data or a due step, and both are drawn.
  const lastText = new Map<QueryVerb, string>();
  // The object each verb's last applied answer left in the model: the text
  // above speaks for the model only while it still holds that object, not
  // one the pane applied itself since (a snooze's coach answer).
  const lastApplied = new Map<QueryVerb, unknown>();

  // Whether `text` is what the model already holds for `verb`.
  const unchanged = (verb: QueryVerb, text: string): boolean => {
    const held = getModel().query[verb];
    return lastText.get(verb) === text && held !== undefined && held === lastApplied.get(verb);
  };

  const dispatch = (action: Action): void => setModel(reduce(getModel(), action));

  const updateStale = async (): Promise<void> => {
    const now = await $.clock.now();
    const model = getModel();
    // From the last answer, or from a later start, rotation or resume: a pane
    // shown again is not stale for the time it was hidden.
    const since = Math.max(model.queryAt ?? startedAt, startedAt);
    dispatch({ type: 'stale', stale: now - since > staleAfter(pollInterval(model, model.lastRoundMs)) });
  };

  // A round's answer was cut off: rounds stay off until `--help` reads
  // differently, a sign of another binary. `help`: as it read first since then.
  let cut: { help: string | null } | null = null;
  let lastHelp: string | null = null;

  const readVerbs = async (): Promise<readonly QueryVerb[] | null> => {
    try {
      const result = await $.process.run(['cctop', 'query', '--help'], { timeoutMs: QUERY_TIMEOUT_MS });
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}`);
      // The same binary: nothing to say, and no redraw.
      const known = getModel().verbs;
      if (known !== null && result.stdout === lastHelp) return known;
      lastHelp = result.stdout;
      const verbs = parseQueryVerbs(result.stdout);
      if (cut !== null && cut.help !== null && cut.help !== result.stdout) cut = null;
      if (cut !== null) cut.help = result.stdout;
      dispatch({ type: 'verbs', verbs, isRoundSupported: cut === null && hasRound(result.stdout), isColumnsSupported: hasColumns(result.stdout) });
      return verbs;
    } catch (err) {
      // Unknown until the next tick: every verb is tried meanwhile.
      $.ui.log(`cctop: query --help failed: ${err instanceof Error ? err.message : String(err)}`);
      return null;
    }
  };

  // The transcript path the engine named, else the id: the path says
  // exactly which transcript to read, the id is looked up in the registry.
  const queryKey = (sessionId: string): string => getModel().sessionFacts?.transcriptPath || sessionId;

  // Logs a failure once until `name` succeeds again; a verb's is also
  // named in the model, which its view and the footer draw.
  const failed = (name: QueryVerb | 'round', err: unknown): void => {
    const error = err instanceof Error ? err.message : String(err);
    if (name !== 'round') dispatch({ type: 'query.failed', verb: name, error });
    if (failing.has(name)) return;
    failing.add(name);
    $.ui.log(`cctop: query ${name} failed: ${error}`);
  };

  // `gen`: the generation the round began in (a round's later queries are
  // judged by its start, not their own).
  const query = async (verb: QueryVerb, sessionId: string, gen = generation, onAnswer?: () => void): Promise<boolean> => {
    asked += 1;
    const seq = asked;
    try {
      // `--surface pane`: a fire the binary promotes for this pane (no
      // dashboard running) is recorded as shown here.
      const argv = ['cctop', 'query', verb, '--session', queryKey(sessionId), '--surface', 'pane', ...verbArgs(verb, getModel())];
      const result = await $.process.run(argv, { timeoutMs: QUERY_TIMEOUT_MS });
      // The session rotated while the binary ran: whatever it answered is
      // the old session's, not the new one's.
      if (getModel().sessionId !== sessionId) return false;
      // The poller stopped (the pane closed) while the binary ran: the
      // answer predates the next start, whose first answers are the
      // pane's baseline, so it is dropped.
      if (generation !== gen) return false;
      if (seq < (applied.get(verb) ?? 0)) return false;
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}: ${result.stderr.trim()}`);
      if (unchanged(verb, result.stdout)) {
        applied.set(verb, seq);
        failing.delete(verb);
        // The same answer: only an error it ends is news.
        if (getModel().queryErrors[verb] !== undefined) dispatch({ type: 'round', answers: {}, answered: [verb] });
        return true;
      }
      const data = JSON.parse(result.stdout) as unknown;
      applied.set(verb, seq);
      lastText.set(verb, result.stdout);
      onAnswer?.();
      dispatch({ type: 'query', verb, data });
      lastApplied.set(verb, getModel().query[verb]);
      failing.delete(verb);
      return true;
    } catch (err) {
      // A spawn that failed for a session, a start or an answer since
      // replaced says nothing of the verb now.
      if (getModel().sessionId === sessionId && generation === gen && seq >= (applied.get(verb) ?? 0)) failed(verb, err);
      return false;
    }
  };

  // A round's answers into the model, from `query round` or the engine:
  // `answered` the verbs that answered, `given` their answers (the engine
  // sends only those that changed since it last sent them), `failedVerbs`
  // those that did not. A verb that failed keeps its previous JSON and
  // leaves the others standing. Resolves to whether a verb answered.
  const applyRound = (
    answeredVerbs: readonly QueryVerb[],
    given: QueryData,
    errors: Partial<Record<QueryVerb, string>>,
    failedVerbs: readonly QueryVerb[],
    seq: number,
  ): boolean => {
    // Not when a newer answer (a `queryNow`) landed meanwhile.
    for (const verb of failedVerbs) if (seq >= (applied.get(verb) ?? 0)) failed(verb, errors[verb] ?? 'no answer');
    const answers: QueryData = {};
    const answered: QueryVerb[] = [];
    let ok = false;
    for (const verb of answeredVerbs) {
      ok = true;
      failing.delete(verb);
      if (seq < (applied.get(verb) ?? 0)) continue;
      applied.set(verb, seq);
      answered.push(verb);
      // Not in `given`: the engine's answer is the one it sent last, the model holds it.
      if (!(verb in given)) continue;
      const text = JSON.stringify(given[verb]);
      if (unchanged(verb, text)) continue;
      lastText.set(verb, text);
      answers[verb] = given[verb];
    }
    // Nothing changed and no error to end: no dispatch at all.
    if (Object.keys(answers).length > 0 || answered.some((verb) => getModel().queryErrors[verb] !== undefined)) dispatch({ type: 'round', answers, answered });
    for (const verb of Object.keys(answers) as QueryVerb[]) lastApplied.set(verb, getModel().query[verb]);
    failing.delete('round');
    return ok;
  };

  // Every verb of a round from one process, so the binary loads the session
  // once; the answers land together. A verb that failed keeps its previous
  // JSON and leaves the others standing. Resolves to whether a verb answered.
  const queryRound = async (verbs: readonly QueryVerb[], sessionId: string): Promise<boolean> => {
    asked += 1;
    const seq = asked;
    const gen = generation;
    try {
      const extra = verbs.flatMap((verb) => verbArgs(verb, getModel()));
      const argv = ['cctop', 'query', 'round', '--verbs', verbs.join(','), '--session', queryKey(sessionId), '--surface', 'pane', ...extra];
      const result = await $.process.run(argv, { timeoutMs: ROUND_TIMEOUT_MS });
      // As for a single verb: the session rotated or the poller stopped meanwhile.
      if (getModel().sessionId !== sessionId || generation !== gen) return false;
      if (result.isStdoutTruncated) {
        // More than the engine hands over from one process: one process a verb from here on.
        cut = { help: lastHelp };
        dispatch({ type: 'verbs', verbs: getModel().verbs, isRoundSupported: false });
        failed('round', 'the answer was cut off, asking each verb on its own');
        return false;
      }
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}: ${result.stderr.trim()}`);
      const round = JSON.parse(result.stdout) as { answers: QueryData; errors: Partial<Record<QueryVerb, string>> };
      return applyRound(
        verbs.filter((verb) => verb in round.answers),
        round.answers,
        round.errors,
        verbs.filter((verb) => !(verb in round.answers)),
        seq,
      );
    } catch (err) {
      // Not for a session that rotated or a poller stopped meanwhile.
      if (getModel().sessionId !== sessionId || generation !== gen) return false;
      failed('round', err);
      // A verb that never answered says so in its view; one that did keeps
      // its figures, and the stale footer covers it after 30 s.
      const error = err instanceof Error ? err.message : String(err);
      for (const verb of verbs) {
        if (getModel().query[verb] === undefined) dispatch({ type: 'query.failed', verb, error });
      }
      // The binary may have been swapped for one without `round` (it exits 2
      // on the word): the next tick reads `--help` again, a cheap call.
      dispatch({ type: 'verbs', verbs: null, isRoundSupported: getModel().isRoundSupported });
      return false;
    }
  };

  // After `/clear` the engine serves a new session id for the same process
  // and, the d.ts says, no session.start; the registry entry is rewritten
  // and every `cctop query --session <old id>` exits 2 with "no session
  // matches". So the id is read again here, at every round and turn. The
  // model is switched before the markers are written, so a failing write
  // costs one round, never the switch.
  const sync = async (): Promise<boolean> => {
    const id = await $.session.id();
    const before = getModel();
    if (before.sessionId === id) {
      // The transcript path came after the engine started with the id.
      if (engineMode() && link?.key() !== queryKey(id)) restartEngine(id);
      return false;
    }
    const rotated = before.sessionId !== null;
    if (rotated) {
      // Each verb's next failure is the new session's own, logged once
      // again; stale is judged from here, the new session having had no
      // success yet.
      failing.clear();
      lastText.clear();
      startedAt = await $.clock.now();
      $.ui.log(`cctop: session ${before.sessionId} rotated to ${id}: following it`);
    }
    dispatch({ type: 'session.id', id });
    // The old id's marker says the pane is not open there (`$.fs` cannot
    // delete): `cctop split` would otherwise refuse for 30 s more, and the
    // new id's marker says the module runs in this session.
    // The engine follows the session: a fresh one for the new id.
    if (engineMode()) restartEngine(id);
    if (rotated) await writeMarker($, { ...before, open: false });
    await writeMarker($, getModel());
    if (rotated) onRotated?.();
    return rotated;
  };

  const round = async (only?: readonly QueryVerb[]): Promise<void> => {
    // A stop (the pane closed) ends the round: no engine, no query after it, no
    // tick, no marker; the next start's first answers are the baseline.
    const gen = generation;
    await sync();
    if (gen !== generation) return;
    const sessionId = getModel().sessionId;
    if (sessionId === null || getModel().binary !== 'present') return;
    // A full round of an open that may have the engine starts it instead:
    // its hello names the verbs.
    if (only === undefined && engineWanted()) {
      if (startEngine(sessionId)) return;
    } else if (only === undefined) noteFeed();
    const isHelpRead = getModel().verbs === null;
    if (isHelpRead) await readVerbs();
    if (gen !== generation) return;
    const model = getModel();
    const wanted = wantedVerbs(model, only);
    // A tick counts when a verb answered: a verb that failed is named on
    // its own, and the pane is stale only once none answers. The round is
    // timed: a slow one stretches the interval.
    const began = await $.clock.now();
    let ok = false;
    if (wanted.length > 0 && model.isRoundSupported) ok = await queryRound(wanted, sessionId);
    else {
      for (const verb of wanted) {
        if (generation !== gen) return;
        if (await query(verb, sessionId, gen)) ok = true;
      }
    }
    if (generation !== gen) return;
    // A subset round is not the pane's tick: no timing, no marker, no stale.
    if (only !== undefined) return;
    const ended = await $.clock.now();
    dispatch({ type: 'round.timed', ms: Math.max(0, ended - began) });
    dispatch({ type: 'tick', at: ended, ok });
    poller.reschedule();
    await updateStale();
    await writeMarker($, getModel());
    // Verb by verb, `--help` is read again for the next round: the binary may
    // have been replaced by one with the round. It loads no session.
    if (!isHelpRead && generation === gen && !getModel().isRoundSupported) await readVerbs();
  };

  // ---- The engine (#76).
  let link: EngineLink | null = null;
  // The engine failed in this open: the pane polls until the next start.
  let engineFailed: DownWhy | null = null;
  // `$.process` has no `open` (before 2.1.337): never tried again.
  let noOpen = false;
  // The want last sent: one is sent only when it changed.
  let lastWant: string | null = null;
  // `queryNow` callers waiting for the engine's next round.
  let roundWaiters: (() => void)[] = [];

  const engineMode = (): boolean => link !== null && link.state() !== 'off';
  const engineOff = (): boolean => $.engineOff?.() ?? false;
  const engineWanted = (): boolean => $.child !== undefined && !noOpen && engineFailed === null && !engineOff();

  const setFeed = (feed: Feed): void => {
    const now = getModel().feed;
    if (now.kind === feed.kind && (now.kind === 'engine' || (feed.kind === 'poll' && now.why === feed.why))) return;
    dispatch({ type: 'feed', feed });
  };
  // Why a round is polled.
  const noteFeed = (): void => {
    if (engineFailed !== null) setFeed({ kind: 'poll', why: engineFailed });
    else if (engineOff()) setFeed({ kind: 'poll', why: 'off' });
    else setFeed({ kind: 'poll', why: 'no process.open' });
  };

  const want = (): Want => {
    const model = getModel();
    // An engine that draws gets the width its charts are drawn at, and the cell for pictures (#77).
    const verbs = wantedVerbs(model);
    // Only the Overview and the Coach page have charts: another view asks for no drawing (a width change there computes nothing).
    const screen = screenOf(model);
    const draws = model.engineDraws && screen !== null && verbs.includes(screen) && isDrawable(model.bodyColumns);
    return {
      verbs,
      maxTurns: model.bodyColumns === null ? null : maxTurnsFor(model.bodyColumns),
      busy: model.turn.state === 'busy',
      shown: !isPaused,
      columns: draws ? model.bodyColumns : null,
      cell: draws && chartsModeOf(model) === 'image' ? model.cellPx : null,
      // In-between cells for the charts that may move (#80).
      frames: draws && motionOf(model).on ? MOTION_STEPS : 0,
      palette: model.palette,
      body: !draws ? null : screen === 'coach' ? 'coach' : detailOf(model),
    };
  };
  // Sends the want when it changed; whether it did.
  const sendWant = (): boolean => {
    if (link === null || !engineMode()) return false;
    const text = wantText(want());
    if (text === lastWant) return false;
    lastWant = text;
    link.send(text);
    return true;
  };

  const wakeWaiters = (): void => {
    const waiters = roundWaiters;
    roundWaiters = [];
    for (const wake of waiters) wake();
  };

  const onMessage = (m: EngineMessage): void => {
    void handle(m).catch((err: unknown) => $.ui.log(`cctop: engine answer failed: ${err instanceof Error ? err.message : String(err)}`));
  };

  const handle = async (m: EngineMessage): Promise<void> => {
    if (!active) return;
    if (m.kind === 'hello') {
      const draws = drawsCharts(m);
      dispatch({ type: 'engine.hello', draws });
      // An engine that draws in either palette is a binary whose `query` takes `--columns` and `--palette`: the poll after it, if any, asks with it.
      dispatch({ type: 'verbs', verbs: QUERY_VERBS.filter((verb) => m.verbs.includes(verb)), isRoundSupported: true, isColumnsSupported: draws });
      sendWant();
      return;
    }
    asked += 1;
    const seq = asked;
    let ok = false;
    if (m.kind === 'round') {
      const failedVerbs = Object.keys(m.errors) as QueryVerb[];
      applyRound(m.answered, m.answers, m.errors, failedVerbs, seq);
      // The charts the engine drew (#77): merged, a timer away from the charts pass.
      if (m.drawnFor !== undefined) dispatch({ type: 'round', answers: {}, answered: [], pictures: m.pictures ?? {}, drawnFor: m.drawnFor });
      // A line from the engine is its tick: a beat says it is still there.
      ok = true;
      if (m.answered.length > 0 || failedVerbs.length > 0) dispatch({ type: 'round.timed', ms: m.ms });
    } else {
      failed('round', m.error);
      const model = getModel();
      for (const verb of wantedVerbs(model)) {
        if (model.query[verb] === undefined) dispatch({ type: 'query.failed', verb, error: m.error });
      }
    }
    wakeWaiters();
    const now = await $.clock.now();
    if (!active) return;
    dispatch({ type: 'tick', at: now, ok });
    poller.reschedule();
    await updateStale();
    await writeMarker($, getModel());
  };

  const onDown = (why: DownWhy, detail: string): void => {
    engineFailed = why;
    lastWant = null;
    wakeWaiters();
    if (!active) return;
    // The debug log: an older cctop is no news for the transcript.
    $.ui.log(`cctop: engine unavailable (${why}: ${detail}), polling`, { to: 'debug' });
    setFeed({ kind: 'poll', why });
    void writeMarker($, getModel()).catch(() => undefined);
    poller.reschedule();
    // A round now: after the one that started the engine, if it still runs.
    poller.pollNow();
  };

  // Starts the engine for this open; false when `$.process` has no `open`.
  const startEngine = (sessionId: string): boolean => {
    const child = $.child;
    if (child === undefined) return false;
    link ??= createEngineLink(child, $.clock, (text) => $.ui.log(text, { to: 'debug' }), { message: onMessage, down: onDown });
    try {
      link.start(queryKey(sessionId));
    } catch {
      noOpen = true;
      setFeed({ kind: 'poll', why: 'no process.open' });
      return false;
    }
    lastWant = null;
    setFeed({ kind: 'engine' });
    sendWant();
    return true;
  };

  // Another session or transcript: a fresh engine, whose first round is the baseline.
  const restartEngine = (id: string): void => {
    lastText.clear();
    lastWant = null;
    wakeWaiters();
    if (!startEngine(id)) noteFeed();
  };

  const poller: Poller = {
    start() {
      if (active) return;
      active = true;
      isPaused = false;
      // The first answers after a start are the open's baseline (placed
      // rows, toasts): applied even when their text is the same.
      lastText.clear();
      poller.reschedule();
      // The first round follows the start time, which `stale` is judged
      // against until the first success; a stop meanwhile ends it there.
      void $.clock
        .now()
        .then((now) => {
          startedAt = now;
          // A start paused at once (the pane was found hidden) runs no
          // round: its resume runs the full one.
          if (!active || isPaused) return undefined;
          // The round of the open before this one is dropped: one follows it.
          if (inflight !== null) followUp = true;
          return poller.tick();
        })
        .catch((err: unknown) => $.ui.log(`cctop: poll failed: ${err instanceof Error ? err.message : String(err)}`));
    },
    stop() {
      active = false;
      isPaused = false;
      generation += 1;
      timer?.cancel();
      timer = null;
      // Closing the pane stops the engine; the next open tries it afresh.
      if (link !== null) void link.stop();
      engineFailed = null;
      lastWant = null;
      wakeWaiters();
    },
    tick(verbs) {
      if (engineMode()) {
        link?.send(pollText(verbs ?? null, false));
        return Promise.resolve();
      }
      if (inflight !== null) return Promise.resolve();
      inflight = round(verbs)
        .catch((err: unknown) => $.ui.log(`cctop: poll failed: ${err instanceof Error ? err.message : String(err)}`))
        .finally(() => {
          inflight = null;
          if (followUp) {
            followUp = false;
            if (active && !isPaused) void poller.tick();
          }
        });
      return inflight;
    },
    async queryNow(verb, onAnswer) {
      const model = getModel();
      if (!active || model.sessionId === null || model.binary !== 'present' || !isSupported(model, verb)) return;
      if (engineMode()) {
        // The engine answers a changed want at once; an unchanged one it already has.
        if (!sendWant()) return;
        await new Promise<void>((resolve) => {
          const timeout = $.clock.after(QUERY_TIMEOUT_MS, () => resolve());
          roundWaiters.push(() => {
            timeout.cancel();
            resolve();
          });
        });
        return;
      }
      // The help first, as a round reads it: it says whether the answer can
      // carry the charts drawn at the pane's width (#77).
      if (model.verbs === null) await readVerbs();
      const now = getModel();
      if (!active || now.sessionId === null || !isSupported(now, verb)) return;
      await query(verb, now.sessionId, generation, onAnswer);
    },
    pollNow() {
      if (!active || isPaused) return;
      if (engineMode()) {
        link?.send(pollText(null, false));
        return;
      }
      if (inflight !== null) followUp = true;
      else void poller.tick();
    },
    pause() {
      if (!active || isPaused) return;
      isPaused = true;
      followUp = false;
      timer?.cancel();
      timer = null;
      // Hidden: the engine computes nothing on its own, it answers polls.
      sendWant();
    },
    resume() {
      if (!active || !isPaused) return;
      isPaused = false;
      poller.reschedule();
      void $.clock
        .now()
        .then((now) => {
          startedAt = now;
          if (engineMode()) {
            // The want with shown true (sent by reschedule) makes the engine
            // answer at once; a session picked while hidden (/resume,
            // /branch under the picker) starts a fresh engine instead.
            sendWant();
            return sync();
          }
          // A round in flight (the turn end's) is followed by a full one.
          poller.pollNow();
        })
        .catch((err: unknown) => $.ui.log(`cctop: poll failed: ${err instanceof Error ? err.message : String(err)}`));
    },
    paused: () => isPaused,
    reschedule() {
      if (!active || isPaused) return;
      // The engine's cadence follows the turn state too.
      sendWant();
      const ms = pollInterval(getModel(), getModel().lastRoundMs);
      if (timer !== null && timerMs === ms) return;
      timer?.cancel();
      timerMs = ms;
      // Stale is judged beside the tick so a hung query still flips it.
      timer = $.clock.every(ms, () => {
        void updateStale().catch((err: unknown) => $.ui.log(`cctop: clock failed: ${err instanceof Error ? err.message : String(err)}`));
        // The engine computes on its own: the timer judges stale and, as a
        // polled round would, follows the session id (`/resume`, `/branch`
        // and `/rewind` between turns).
        if (!engineMode()) void poller.tick();
        else void sync().catch((err: unknown) => $.ui.log(`cctop: session.id failed: ${err instanceof Error ? err.message : String(err)}`));
      });
    },
    running: () => active,
    sync,
    lease() {
      if (engineMode()) link?.send(LEASE_TEXT);
    },
    fresh(verbs) {
      if (engineMode()) link?.send(pollText(verbs, true));
    },
  };
  return poller;
}
