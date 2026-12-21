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
// The poller never sees `$` itself: `claude plugin validate` follows `$` only
// into functions declared in pane.tsx, so it receives `PollerEngine`, the
// slice of `$` it uses, built there by a top-level function.
import type { EngineInterface, Timer } from 'claude-code';
import { chartsMarker } from './charts';
import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, isSupported, overviewShown, reduce, turnRunning, type Action, type Model, type QueryData, type QueryVerb } from './model';
import { maxTurnsFor } from './views/overview-charts';

export type PollerEngine = {
  /** `now` resolves a Promise: a host round trip since Claude Code 2.1.271 (issue #3). */
  clock: Pick<EngineInterface['clock'], 'now' | 'every'>;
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
  queryNow(verb: QueryVerb): Promise<void>;
  /** Re-arms the timer when the cadence changed with the turn state; a no-op while stopped. */
  reschedule(): void;
  running(): boolean;
  /**
   * Reads `$.session.id()` again and follows it: learns the id the first
   * time, and when a known id changed (`/clear` rotates it in place, with no
   * session.start) drops the old session from the model, closes its marker
   * and writes the new one. Resolves to whether a known id changed. Runs
   * whether or not the binary is present or the poller started.
   */
  sync(): Promise<boolean>;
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
  if (model.sessionId === null) return;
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
    // Pictures or cells, and whether charts.wasm loaded (`cctop pane status` prints it).
    charts: model.charts === null ? undefined : chartsMarker(model.charts),
  };
  await $.fs.write(`${home}/.cctop/pane/${model.sessionId}.json`, JSON.stringify(marker));
}

/**
 * What a verb takes beyond the session: the overview keeps as many turns as
 * the pane's body draws at two cells a turn, the TUI's sizing for the same
 * width (none before the first render: the binary's default).
 */
export function verbArgs(verb: QueryVerb, model: Model): string[] {
  if (verb !== 'overview' || model.bodyColumns === null) return [];
  return ['--max-turns', String(maxTurnsFor(model.bodyColumns))];
}

export function createPoller($: PollerEngine, getModel: () => Model, setModel: (model: Model) => void): Poller {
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

  const readVerbs = async (): Promise<readonly QueryVerb[] | null> => {
    try {
      const result = await $.process.run(['cctop', 'query', '--help'], { timeoutMs: QUERY_TIMEOUT_MS });
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}`);
      const verbs = parseQueryVerbs(result.stdout);
      dispatch({ type: 'verbs', verbs, isRoundSupported: hasRound(result.stdout) });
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
  const query = async (verb: QueryVerb, sessionId: string, gen = generation): Promise<boolean> => {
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
        dispatch({ type: 'verbs', verbs: getModel().verbs ?? verbs, isRoundSupported: false });
        failed('round', 'the answer was cut off, asking each verb on its own');
        return false;
      }
      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}: ${result.stderr.trim()}`);
      const round = JSON.parse(result.stdout) as { answers: QueryData; errors: Partial<Record<QueryVerb, string>> };
      const answers: QueryData = {};
      const answered: QueryVerb[] = [];
      let ok = false;
      for (const verb of verbs) {
        if (!(verb in round.answers)) {
          // Not when a newer answer (a `queryNow`) landed meanwhile.
          if (seq >= (applied.get(verb) ?? 0)) failed(verb, round.errors[verb] ?? 'no answer');
          continue;
        }
        ok = true;
        failing.delete(verb);
        if (seq < (applied.get(verb) ?? 0)) continue;
        applied.set(verb, seq);
        answered.push(verb);
        const text = JSON.stringify(round.answers[verb]);
        if (unchanged(verb, text)) continue;
        lastText.set(verb, text);
        answers[verb] = round.answers[verb];
      }
      // Nothing changed and no error to end: no dispatch at all.
      if (Object.keys(answers).length > 0 || answered.some((verb) => getModel().queryErrors[verb] !== undefined)) dispatch({ type: 'round', answers, answered });
      for (const verb of Object.keys(answers) as QueryVerb[]) lastApplied.set(verb, getModel().query[verb]);
      failing.delete('round');
      return ok;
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
    if (before.sessionId === id) return false;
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
    if (rotated) await writeMarker($, { ...before, open: false });
    await writeMarker($, getModel());
    return rotated;
  };

  const round = async (only?: readonly QueryVerb[]): Promise<void> => {
    await sync();
    const sessionId = getModel().sessionId;
    if (sessionId === null || getModel().binary !== 'present') return;
    if (getModel().verbs === null) await readVerbs();
    // A stop (the pane closed) ends the round: no query after it, no tick,
    // no marker; the next start's first answers are the baseline.
    const gen = generation;
    const model = getModel();
    const running = turnRunning(model);
    const wanted = QUERY_VERBS.filter(
      (verb) =>
        isSupported(model, verb) &&
        // A tick during a turn is the coach's: the slow verbs wait for its end.
        !(running && IDLE_ONLY_VERBS.includes(verb)) &&
        // The overview's charts are read only while body 1 shows them.
        (!SHOWN_ONLY_VERBS.includes(verb) || overviewShown(model)) &&
        (only === undefined || only.includes(verb)),
    );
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
          return active && !isPaused ? poller.tick() : undefined;
        })
        .catch((err: unknown) => $.ui.log(`cctop: poll failed: ${err instanceof Error ? err.message : String(err)}`));
    },
    stop() {
      active = false;
      isPaused = false;
      generation += 1;
      timer?.cancel();
      timer = null;
    },
    tick(verbs) {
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
    async queryNow(verb) {
      const model = getModel();
      if (!active || model.sessionId === null || model.binary !== 'present' || !isSupported(model, verb)) return;
      await query(verb, model.sessionId);
    },
    pollNow() {
      if (!active || isPaused) return;
      if (inflight !== null) followUp = true;
      else void poller.tick();
    },
    pause() {
      if (!active || isPaused) return;
      isPaused = true;
      followUp = false;
      timer?.cancel();
      timer = null;
    },
    resume() {
      if (!active || !isPaused) return;
      isPaused = false;
      poller.reschedule();
      void $.clock
        .now()
        .then((now) => {
          startedAt = now;
          // A round in flight (the turn end's) is followed by a full one.
          poller.pollNow();
        })
        .catch((err: unknown) => $.ui.log(`cctop: poll failed: ${err instanceof Error ? err.message : String(err)}`));
    },
    paused: () => isPaused,
    reschedule() {
      if (!active || isPaused) return;
      const ms = pollInterval(getModel(), getModel().lastRoundMs);
      if (timer !== null && timerMs === ms) return;
      timer?.cancel();
      timerMs = ms;
      // Stale is judged beside the tick so a hung query still flips it.
      timer = $.clock.every(ms, () => {
        void updateStale().catch((err: unknown) => $.ui.log(`cctop: clock failed: ${err instanceof Error ? err.message : String(err)}`));
        void poller.tick();
      });
    },
    running: () => active,
    sync,
  };
  return poller;
}
