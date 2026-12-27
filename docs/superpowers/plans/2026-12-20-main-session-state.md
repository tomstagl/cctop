# Busy and Idle Follow the Main Session: Implementation Plan (issue #69)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A subagent no longer moves the pane's state, turn number, turn clock or poll interval. Busy, waiting and idle come from Claude Code's `session.state` where it exists, also after a reload in the middle of a turn.

**Architecture:** The hooks `turn.start` and `turn.complete` return early for an event with `e.agentId`. A new hook on the glob `session.*`, narrowed by a matcher, hears `session.state`. From the first one on, that event alone sets `turn.state`. Until then (and always on 2.1.332) the main loop's turn events set it, as today. The turn's number, clock and duration always come from the main loop's turn events.

**Tech Stack:** TypeScript function hooks, `node --test`. No Rust change, no new dependency.

**Spec:** issue #69 (rules for every ticket: #66).

## Global Constraints

- Branch `fluid-0.12.0`, base a8ea941. Local commits only: no push, no PR.
- The plugin loads on Claude Code 2.1.332. `npm run typecheck` compiles against that contract too.
- Never start Claude Code with a login or a model call. The harness (`scripts/pane_e2e.py`) is the way to run it.
- No local paths, session ids or email in commits. Subjects: `Pane: … (#69)`.
- No version change here: plugin 0.14.0 and `TESTED_WITH` stay.

## What was measured for this plan

The code below was tried in a scratch copy: the new tests pass, both contracts type-check, and the existing pane tests still pass. **Not run:** `claude plugin validate --strict` (part of `make check-contract`) on the new hook.

In the real pane, with the harness, no login and no model call:

| Finding | 2.1.353 | 2.1.332 |
|---|---|---|
| A module with the glob `session.*` and the matcher on `status` loads | yes | yes |
| `session.state` is raised | yes | never |
| `!sleep 20` in the prompt box makes the session `busy`, without a model call or `turn.start` at its beginning | yes | no event |
| A changed `pane.tsx` is reloaded by itself while the session is busy, and the state is raised again | yes, 1 ms after the new `session.start` hook began | reloads, no event |
| An open dialog (`/config`) is `waiting` | yes | no event |

Two of these decide the design:

1. **After a reload, `session.state` arrives while our `session.start` hook is still awaiting its self-check.** That hook then applies `session.start`, which today resets the turn to idle. It must not overwrite what `session.state` said.
2. **A bare glob hears far more than five events:** every transcript row (`session.append`) and every `$.session.…` read of any plugin, each one a message to the plugin's thread. A matcher on `status` leaves only `session.state`. This ticket must not add cost to the idle pane.

## Decisions

1. **`session.state` is authoritative once heard.** Claude Code says `busy` while a turn *or a background agent* runs. So a background agent that outlives the turn keeps the pane at BUSY with the 2 s interval and no turn clock. The ticket asks for this source. On 2.1.332 the pane shows IDLE there.
2. **"A turn is running" becomes its own question, `turnRunning(model)`.** Two places ask it instead of `state`:
   - rows placed in the transcript (`placeNotes`) wait for the main turn's end, not for the last background agent, and not while a permission prompt waits;
   - `advice` is skipped only during a turn, so it does not go stale while a background agent works.
3. **`waiting` polls every 10 s, as idle does,** because a prompt can wait for hours. One round runs at once when waiting begins, so the pane is not up to 10 s late with the permission prompt. The usage timer stops too.
4. **The turn clock stays unknown (`—`) after a reload.** Nothing says when the turn began.
5. **A subagent's events still refresh the agent list** (`readAgents`): the agent rows are mapped to it.
6. **`tool.call` is left alone.** Subagents raise it too, so the Tools view's running tool can be a subagent's. That is not in this ticket.

## Review Focus

1. The reload race of finding 1, also with `waiting`.
2. `session.state` `idle` that arrives before or after the main `turn.complete`: both orders end at idle with the last duration kept.
3. A main turn that ends while a background agent runs: notes are placed, polling stays at 2 s.
4. `/clear` while only a background agent runs: the new session starts at turn 0.
5. The hook on 2.1.332: no event name that version does not know is spelled as a hook name.
6. Both subagent paths return `next(e)`'s own result unchanged.

## Files

| File | Change |
|---|---|
| `plugin/hooks/pane.tsx` | early return for `e.agentId`; the `session.*` hook; `noteState`, `followState` |
| `plugin/hooks/model.ts` | `Turn.isStateReported`, action `session.state`, `turnRunning` |
| `plugin/hooks/poller.ts` | `advice` waits for the turn, not for idle |
| `plugin/hooks/views/overview.tsx` | no turn clock at idle |
| `tests/pane/harness.ts`, `harness.test.tsx` | `next.event`; event names a Claude Code does not know |
| `tests/pane/turn-state.test.ts` (new), `placed.test.ts`, `reducer.test.ts` | the behaviour |
| `docs/verification/pane.md`, `plugin/README.md` | live check 60; the 0.14.0 row |

**Interfaces**

```ts
// model.ts
export type Turn = { /* as today */ isStateReported: boolean };
type Action = /* as today */ | { type: 'session.state'; status: TurnState };
export function turnRunning(model: Model): boolean;
// pane.tsx, top-level functions (the validator follows `$` only into those)
function noteState($: EngineInterface, status: TurnState): void;
function followState($: EngineInterface): void;
// tests/pane/harness.ts
fakeOn($, { surface?: FakeSurface; unknown?: string[] });
```

---

### Task 1: The fake engine knows `next.event` and unknown event names

- [ ] **Step 1: Failing test** in `tests/pane/harness.test.tsx`

```ts
test('fakeOn: a glob hook reads next.event, and a hook on an event name this Claude Code lacks is refused', async () => {
  const { on, dispatch } = fakeOn(fakeEngine(), { unknown: ['session.state'] });
  const heard: string[] = [];
  on('session.*', ($, e, next) => {
    heard.push(next.event);
    return next(e);
  });
  await dispatch('session.compact', {});
  assert.deepEqual(heard, ['session.compact']);
  assert.throws(() => on('session.state', ($, e, next) => next(e)));
});
```

Run:

```
npx tsc -p tsconfig.test.json && node --test .test-build/tests/pane/harness.test.js
```

Expected: the compile fails on `unknown`.

- [ ] **Step 2: Implement**

```diff
+++ b/tests/pane/harness.ts
@@ -617,6 +617,7 @@ function unsupported(name: string): () => never {
 
 // The `next` a dispatched hook receives; `inner` runs the rest of the chain.
-function makeNext(inner: (e: unknown) => Promise<unknown>, caught?: { error: HookFailure; called: boolean }) {
+function makeNext(event: string, inner: (e: unknown) => Promise<unknown>, caught?: { error: HookFailure; called: boolean }) {
   return Object.assign(inner, {
+    event,
     to: unsupported('to'),
     signal: new AbortController().signal,
@@ -643,5 +644,5 @@ export type FakeSurface = {
 };
 
-export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurface } = {}) {
+export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurface; unknown?: string[] } = {}) {
   const registrations: Registration[] = [];
   const surface = opts.surface;
@@ -658,4 +659,6 @@ export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurfa
   }
   const on = ((event: string, a: unknown, b?: unknown) => {
+    // A name this Claude Code does not know refuses the whole module.
+    if (opts.unknown?.includes(event)) throw new Error(`fakeOn: no event named ${event}`);
     const reg: Registration =
       typeof a === 'function'
@@ -690,5 +693,5 @@ export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurfa
       };
       try {
-        const out = await reg.handler($, input, makeNext(inner));
+        const out = await reg.handler($, input, makeNext(event, inner));
         // Claude Code refuses the whole tree; the hook's `.catch` answers, as for a throw.
         if (event === 'ui.render' && imageBytes(out as RenderNode | undefined) > IMAGE_SOURCE_LIMIT) {
@@ -705,5 +708,5 @@ export function fakeOn($: FakeEngine = fakeEngine(), opts: { surface?: FakeSurfa
         // Replay-safe: a `next(e)` the hook already made is answered again.
         const replay = (e2: unknown) => settled ?? inner(e2);
-        return await reg.catchHandler($, input, makeNext(replay, { error, called }));
+        return await reg.catchHandler($, input, makeNext(event, replay, { error, called }));
       }
     };
```

- [ ] **Step 3:** The test passes, `npm test` is green. Commit this plan with it: `Tests: the fake engine names the event, and refuses one it does not know (#69)`.

### Task 2: Subagents leave the main turn alone

- [ ] **Step 1: Failing test.** Create `tests/pane/turn-state.test.ts` from the full file in the appendix: the imports, `boot`, and the first test. Run it with `reported` `false` only: `for (const reported of [false])`.

Run `npx tsc -p tsconfig.test.json && node --test .test-build/tests/pane/turn-state.test.js`. Expected: FAIL, `neither the number nor the clock`, actual `● BUSY · turn 2 · 0:01`.

- [ ] **Step 2: Implement** in `pane.tsx`: the two `if (e.agentId !== undefined)` blocks of the diff in Task 3, with the comment above `turn.start`. Nothing else yet.

- [ ] **Step 3:** The test passes, `npm run typecheck && npm test` is green. Commit: `Pane: a subagent's turn no longer moves the main one (#69)`.

### Task 3: Busy, waiting and idle from `session.state`

- [ ] **Step 1: Failing tests.** Add the rest of the appendix to `turn-state.test.ts` (with `[false, true]` in the first test), and these two to `tests/pane/placed.test.ts`:

```ts
test('with session.state: a note lands at the main turn\'s end though a background agent keeps the session busy', async () => {
  const { $, dispatch, set, poll } = await boot({ ...idle, nudge: null }, summaryWith([]));
  await dispatch('session.state', { status: 'busy' }, () => ({ status: 'busy' }));
  await dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  set('summary', summaryWith([miss(7)]));
  await poll();
  await dispatch('session.state', { status: 'waiting', waitingFor: 'permission prompt' }, () => ({ status: 'waiting' }));
  await poll();
  assert.deepEqual($.ui.places, [], 'not during the turn, nor while it waits on the person');
  await dispatch('turn.complete', { answer: 'ok', durationMs: 1, isAborted: false, turnId: 'a1', reason: 'answer', agentId: 'agent-1' }, () => ({ text: 'ok' }));
  assert.deepEqual($.ui.places, [], 'a subagent\'s end is not the turn\'s');
  await dispatch('turn.complete', { answer: 'ok', durationMs: 1, isAborted: false, turnId: 't1', reason: 'answer' }, () => ({ text: 'ok' }));
  assert.deepEqual($.ui.places, ['miss-7']);
});

test('a note that arrives in a turn this load did not see start waits until the session is idle', async () => {
  const { $, dispatch, set, poll } = await boot({ ...idle, nudge: null }, summaryWith([]));
  await dispatch('session.state', { status: 'busy' }, () => ({ status: 'busy' }));
  set('summary', summaryWith([miss(7)]));
  await poll();
  assert.deepEqual($.ui.places, []);
  await dispatch('session.state', { status: 'idle' }, () => ({ status: 'idle' }));
  assert.deepEqual($.ui.places, ['miss-7']);
});
```

and these two to `tests/pane/reducer.test.ts`:

```ts
test('/clear while only a background agent runs: the new session starts at turn 0; in a turn, at 1', () => {
  const ended = run([
    { type: 'session.id', id: 's1' },
    { type: 'session.state', status: 'busy' },
    { type: 'turn.start', at: T0 },
    { type: 'turn.complete', at: T0 + 1000, durationMs: 1000, reason: 'answer' },
  ]);
  assert.equal(ended.turn.state, 'busy');
  assert.equal(reduce(ended, { type: 'session.id', id: 's2' }).turn.number, 0);
  const inTurn = reduce(ended, { type: 'turn.start', at: T0 + 2000 });
  assert.equal(reduce(inTurn, { type: 'session.id', id: 's2' }).turn.number, 1);
});

test('session.state idle before or after turn.complete: idle, the last duration kept, and no new model for a state heard twice', () => {
  const busy = run([{ type: 'session.state', status: 'busy' }, { type: 'turn.start', at: T0 }]);
  const complete = { type: 'turn.complete', at: T0 + 1000, durationMs: 1000, reason: 'answer' } as const;
  const idle = { type: 'session.state', status: 'idle' } as const;
  const after = run([complete, idle], busy);
  assert.deepEqual(run([idle, complete], busy).turn, after.turn);
  assert.equal(after.turn.state, 'idle');
  assert.equal(after.turn.lastDurationMs, 1000);
  assert.equal(reduce(after, idle), after);
});
```

Expected failures:

| Test | Fails with |
|---|---|
| a reload in the middle of a turn | `○ IDLE · turn 0` |
| a reload while a prompt waits | `○ IDLE · turn 0` |
| a permission prompt in a turn | no round at once |
| a background agent that outlives the turn | `○ IDLE · turn 1` |
| a Stop ends the turn and its clock | `○ IDLE · turn 1` instead of BUSY |
| the glob hears `session.state` alone | no such registration |
| a note that arrives in a turn this load did not see start | placed at once |
| both reducer tests | do not compile: no action `session.state` |

`a Claude Code without session.state` and the first `placed` test pass already: they guard the change. Step 3 shows that each can fail.

- [ ] **Step 2: Implement**

`plugin/hooks/model.ts`

```diff
+++ b/plugin/hooks/model.ts
@@ -34,5 +34,5 @@ export const MIN_DOCK_COLUMNS = 110;
 /** The `cctop query` verbs the pane polls, in the order one tick runs them. */
 export const QUERY_VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'] as const;
-/** Verbs a busy tick (every 2 s) skips: they change at turn boundaries, the idle tick reads them. */
+/** Verbs a tick skips while a turn runs: they change at turn boundaries, the ticks between turns read them. */
 export const IDLE_ONLY_VERBS: readonly QueryVerb[] = ['advice'];
 /** Verbs read only while the pane shows them: the overview's charts are drawn for body 1 of the Overview alone. */
@@ -57,6 +57,9 @@ export type Turn = {
   /** Turns started this session (0 before the first `turn.start`). */
   number: number;
+  /** What the session is doing: `session.state` where Claude Code has it, else read off the main loop's turns. */
   state: TurnState;
-  /** When the current turn started; null while idle. */
+  /** A `session.state` was heard: it alone sets `state` from then on. */
+  isStateReported: boolean;
+  /** When the main loop's current turn started; null between turns, and in a turn this load did not see start. */
   startedAt: number | null;
   /** `durationMs` and `reason` of the last `turn.complete`. */
@@ -178,4 +181,6 @@ export type Action =
   /** `session.stop`: the person's Stop; ends a running turn like turn.complete, with no duration. */
   | { type: 'turn.stop'; at: number }
+  /** `session.state`: what the session is doing, raised on a change and again after a reload. */
+  | { type: 'session.state'; status: TurnState }
   | { type: 'tool.start'; name: string; at: number }
   // `startedAt` is the matching `tool.start`'s `at`: the hook keeps it in its
@@ -235,4 +240,5 @@ export function initialModel(): Model {
       number: 0,
       state: 'idle',
+      isStateReported: false,
       startedAt: null,
       lastDurationMs: null,
@@ -290,6 +296,11 @@ export function reduce(model: Model, action: Action): Model {
         loadedAt: action.at,
         selfCheck: action.selfCheck ?? null,
-        turn: { ...model.turn, state: 'idle', startedAt: null, runningTool: null },
+        // After a reload in the middle of a turn, `session.state` arrives while
+        // session.start is still checking the surfaces: what it said stands.
+        turn: model.turn.isStateReported ? model.turn : { ...model.turn, state: 'idle', startedAt: null, runningTool: null },
       };
+    case 'session.state':
+      if (model.turn.isStateReported && model.turn.state === action.status) return model;
+      return { ...model, turn: { ...model.turn, state: action.status, isStateReported: true } };
     case 'turn.start':
       return {
@@ -299,5 +310,5 @@ export function reduce(model: Model, action: Action): Model {
         // The draft the coach filled was sent or replaced: its line goes.
         coachFilled: null,
-        turn: { ...model.turn, number: model.turn.number + 1, state: 'busy', startedAt: action.at, toolMs: 0 },
+        turn: { ...model.turn, number: model.turn.number + 1, state: model.turn.isStateReported ? model.turn.state : 'busy', startedAt: action.at, toolMs: 0 },
       };
     case 'turn.complete': {
@@ -310,5 +321,6 @@ export function reduce(model: Model, action: Action): Model {
         turn: {
           ...model.turn,
-          state: 'idle',
+          // A background agent can outlive the turn: the session is busy until it says so itself.
+          state: model.turn.isStateReported ? model.turn.state : 'idle',
           startedAt: null,
           lastDurationMs: action.durationMs,
@@ -320,6 +332,6 @@ export function reduce(model: Model, action: Action): Model {
     case 'turn.stop':
       // No turn under way: nothing to end (and no duration to compute).
-      if (model.turn.state !== 'busy') return model;
-      return { ...model, turn: { ...model.turn, state: 'idle', startedAt: null, runningTool: null } };
+      if (model.turn.state === 'idle') return model;
+      return { ...model, turn: { ...model.turn, state: model.turn.isStateReported ? model.turn.state : 'idle', startedAt: null, runningTool: null } };
     case 'tool.start':
       return { ...model, turn: { ...model.turn, runningTool: { name: action.name, startedAt: action.at } } };
@@ -380,5 +392,5 @@ export function reduce(model: Model, action: Action): Model {
         usageAt: null,
         lastBreakdownAt: null,
-        turn: { ...model.turn, number: model.turn.state === 'idle' ? 0 : 1, lastDurationMs: null, lastReason: null },
+        turn: { ...model.turn, number: model.turn.startedAt === null ? 0 : 1, lastDurationMs: null, lastReason: null },
         tools: {},
         compactions: 0,
@@ -451,4 +463,10 @@ export function reduce(model: Model, action: Action): Model {
 }
 
+/** Whether a turn of the main loop is under way: one this load saw start, or whatever the session was doing when it loaded, until it is idle. */
+export function turnRunning(model: Model): boolean {
+  const { state, startedAt, number } = model.turn;
+  return state !== 'idle' && (startedAt !== null || number === 0);
+}
+
 /** The status line pinned under the prompt while an open pane is not drawn. */
 export const HIDDEN_STATUS = 'cctop pane hidden behind the /diff panel: run /diff to show it';
```

`plugin/hooks/pane.tsx` (the two `agentId` blocks are Task 2's)

```diff
+++ b/plugin/hooks/pane.tsx
@@ -15,4 +15,5 @@ import {
   reduce,
   seatOf,
+  turnRunning,
   unsupportedVerbs,
   UNSUPPORTED,
@@ -22,4 +23,5 @@ import {
   type Model,
   type SessionFacts,
+  type TurnState,
   type View,
 } from './model';
@@ -702,9 +704,26 @@ function clearResetTimers(): void {
 function noteStop($: EngineInterface): void {
   apply($, { type: 'turn.stop', at: Date.now() });
-  stopUsageTimer();
-  poller?.reschedule();
+  followState($);
   poller?.pollNow();
 }
 
+// `session.state`: the one source for busy, waiting and idle where Claude
+// Code has it. A prompt that waits on the person is read at once, since the
+// cadence drops to the idle one; at idle, a note held back by a turn this
+// load did not see start is placed.
+function noteState($: EngineInterface, status: TurnState): void {
+  apply($, { type: 'session.state', status });
+  followState($);
+  if (status === 'waiting') poller?.pollNow();
+  if (status === 'idle') placeNotes($, false, false);
+}
+
+// The usage timer and the poll cadence, as the turn state now asks.
+function followState($: EngineInterface): void {
+  if (model.open && model.turn.state === 'busy') startUsageTimer($);
+  else stopUsageTimer();
+  poller?.reschedule();
+}
+
 // What the coach view's Buttons do. None of it acts on the session: `fill`
 // drafts in an empty prompt box (never submits, never replaces a draft; the
@@ -751,5 +770,5 @@ function placeNotes($: EngineInterface, coachMoved: boolean, summaryMoved: boole
     for (const m of misses) standing.add(m.id);
   }
-  if (model.turn.state !== 'busy') {
+  if (!turnRunning(model)) {
     for (const { id, row } of [...(nudge === null ? [] : [nudge]), ...misses]) {
       if (placedRows.has(id) || standing.has(id)) continue;
@@ -1522,9 +1541,14 @@ export const register: Register = (on) => {
   // While the pane is closed the turn and tool hooks keep the books and
   // follow the session id, nothing else: no timer, no poll, no usage read.
+  // turn.start and turn.complete are raised for subagents and teammates too
+  // (`e.agentId`): those move the agent list alone, never the main turn's books.
   on('turn.start', async ($, e, next) => {
+    if (e.agentId !== undefined) {
+      void readAgents($);
+      return next(e);
+    }
     apply($, { type: 'turn.start', at: await clockNow($) });
     void readAgents($);
-    if (model.open) startUsageTimer($);
-    poller?.reschedule();
+    followState($);
     followSession($);
     return next(e);
@@ -1535,8 +1559,12 @@ export const register: Register = (on) => {
 
   on('turn.complete', async ($, e, next) => {
+    if (e.agentId !== undefined) {
+      const answer = await next(e);
+      void readAgents($);
+      return answer;
+    }
     apply($, { type: 'turn.complete', at: await clockNow($), durationMs: e.durationMs, reason: e.reason });
     placeNotes($, false, false);
-    stopUsageTimer();
-    poller?.reschedule();
+    followState($);
     const result = await next(e);
     if (model.open) readUsage($);
@@ -1557,4 +1585,17 @@ export const register: Register = (on) => {
   });
 
+  // Busy, waiting or idle from the engine. 2.1.332 has no `session.state`, and
+  // a hook that names an unknown event stops the whole module from loading: so
+  // the glob. The matcher keeps every other `session.*` event (each transcript
+  // row, each `$.session` read of any plugin) from being sent here; the cast is
+  // for the 2.1.332 types, which know no `status`.
+  on('session.*', { status: ['busy', 'waiting', 'idle'] } as never, ($, e, next) => {
+    if ((next.event as string) === 'session.state') noteState($, (e as { status: TurnState }).status);
+    return next(e);
+  }).catch(($, e, next) => {
+    $.ui.log(`cctop: session.state failed: ${next.error.message ?? next.error.kind}`);
+    return next(e);
+  });
+
   on('session.compact', async ($, e, next) => {
     apply($, { type: 'session.compact' });
```

`plugin/hooks/poller.ts`

```diff
+++ b/plugin/hooks/poller.ts
@@ -1,5 +1,5 @@
 // The query poller: pulls the deep metrics from the `cctop` binary with
 // `cctop query <verb> --session <id>`, one verb after another through a single
-// in-flight promise, every 2 s while a turn runs and every 10 s idle. A verb
+// in-flight promise, every 2 s while busy and every 10 s otherwise. A verb
 // the binary lacks (per `cctop query --help`, read once) is never called; a
 // failed or unparsable call keeps the verb's previous JSON, and the model
@@ -12,5 +12,5 @@
 import type { EngineInterface, Timer } from 'claude-code';
 import { chartsMarker } from './charts';
-import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, isSupported, overviewShown, reduce, type Action, type Model, type QueryVerb } from './model';
+import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, isSupported, overviewShown, reduce, turnRunning, type Action, type Model, type QueryVerb } from './model';
 import { maxTurnsFor } from './views/overview-charts';
 
@@ -68,5 +68,5 @@ export const STALE_AFTER_MS = 30000;
 export const QUERY_TIMEOUT_MS = 5000;
 
-/** How often to poll: every 2 s while a turn runs, every 10 s otherwise. */
+/** How often to poll: every 2 s while the session is busy, every 10 s idle or waiting on the person. */
 export function pollInterval(model: Model): number {
   return model.turn.state === 'busy' ? BUSY_POLL_MS : IDLE_POLL_MS;
@@ -267,10 +267,10 @@ export function createPoller($: PollerEngine, getModel: () => Model, setModel: (
     let ok = true;
     let called = 0;
-    const busy = getModel().turn.state === 'busy';
+    const running = turnRunning(getModel());
     for (const verb of QUERY_VERBS) {
       if (generation !== gen) return;
       if (!isSupported(getModel(), verb)) continue;
-      // The busy tick is the coach's: the slow verbs wait for the idle one.
-      if (busy && IDLE_ONLY_VERBS.includes(verb)) continue;
+      // A tick during a turn is the coach's: the slow verbs wait for its end.
+      if (running && IDLE_ONLY_VERBS.includes(verb)) continue;
       // The overview's charts are read only while body 1 shows them.
       if (SHOWN_ONLY_VERBS.includes(verb) && !overviewShown(getModel())) continue;
```

`plugin/hooks/views/overview.tsx`

```diff
+++ b/plugin/hooks/views/overview.tsx
@@ -55,5 +55,5 @@ const STATUS_PILL: Record<TurnState, string> = { busy: 'BUSY', idle: 'IDLE', wai
 
 function turnElapsedMs(model: Model, now: number): number | null {
-  return model.turn.startedAt === null ? null : Math.max(0, now - model.turn.startedAt);
+  return model.turn.startedAt === null || model.turn.state === 'idle' ? null : Math.max(0, now - model.turn.startedAt);
 }
```

- [ ] **Step 3: Show that the guards work.** Make each change, see the named test fail, undo it:

| Change | Test that must fail |
|---|---|
| hook `'session.state'` instead of `'session.*'` | a Claude Code without `session.state`; `npm run typecheck` (2.1.332 contract) |
| drop the matcher | the glob hears `session.state` alone |
| `session.start` always resets the turn | both reload tests |
| `placeNotes` asks `state !== 'busy'` again | with `session.state`: a note lands at the main turn's end |

- [ ] **Step 4:** Run `npm run typecheck && npm test && make check-contract`. The last one runs the plugin validator. If it refuses the spelling of the hook, change the spelling, but keep the glob and the matcher.
- [ ] **Step 5:** Commit: `Pane: busy, waiting and idle come from session.state where Claude Code has it (#69)`.

### Task 4: The live check and the version table

- [ ] **Step 1:** In `docs/verification/pane.md`, after item 59:

```markdown
60. **Subagents do not change the pane's state** (#69).
    Setup: a logged-in session on a Claude Code that has `session.state`
    (2.1.353 does), a terminal narrower than 110 columns, so that the pane
    is drawn above the prompt and its first row shows the state. Open
    `/cctop-pane`. Ask for two small subagents one after the other in one
    turn, then for one in the background that outlives its turn.
    Expected: the row reads `● BUSY · turn N` from the prompt to the end of
    the turn. N does not move and the clock does not restart when a
    subagent starts or ends. A permission prompt shows `◆ WAITING`. While
    the background agent works on after the turn, the row stays `● BUSY`
    with `—` for the clock, then reads `○ IDLE`. Run `/reload-plugins` in
    the middle of a turn after a change to a plugin file: the row reads
    `● BUSY` again, with `—` for the clock.
    Claude Code version:
    Result: pending
```

- [ ] **Step 2:** In `plugin/README.md`, row 0.14.0, put this before `; says so at session start`:

```markdown
; busy, waiting and idle come from the new `session.state` event where Claude Code raises it, and from the main turn's start and end where it does not
```

- [ ] **Step 3:** Commit: `Docs: the live check for busy and idle with subagents (#69)`.

### Task 5: Before handing over

- [ ] `caffeinate -s -i make check`, `npm run typecheck`, `npm test`, `make check-contract`, `cargo build --release`, `make check-pane`.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| A subagent's start and end change neither state, nor turn number, nor poll interval | `a subagent's start and end in the middle of a turn move nothing but the agent list`, with and without `session.state`. It also covers the clock and the usage timer |
| After a reload during a turn the pane shows busy, where `session.state` exists | `a reload in the middle of a turn …`, and the real pane (below) |
| Without `session.state` the plugin still loads and follows the main turn | `a Claude Code without session.state …`, the 2.1.332 typecheck, and the real pane on 2.1.332 (loading only: the turn needs a login) |
| A live check is added as pending | item 60, `Result: pending` |

## Checking it in the real pane, without a login

Import `Pane` from `scripts/pane_e2e.py` and open it at **100 columns**: below 110 the pane is drawn above the prompt, and its first row shows the state. The docked pane shows the binary's header instead, so there only the interval tells.

1. Read the row containing `· turn`, and count `query summary` in `pane.calls()` over 12 s.
2. Type `!`, then `sleep 45`, then Enter, with a second between them. Read both again.
3. While it runs, append a comment line to `pane.dir/"plugin/hooks/pane.tsx"`. Claude Code reloads the module by itself: wait for one more `self-check ok` in the debug log. Read both again.
4. After the sleep ends, read both again.

Seen with the code of this plan:

| Moment | base, 2.1.353 | new, 2.1.353 | new, 2.1.332 |
|---|---|---|---|
| idle | `○ IDLE`, 1 round in 12 s | `○ IDLE`, 1 | `○ IDLE`, 1 |
| `!sleep 45` runs | `○ IDLE`, 1 | `● BUSY`, 4 | `○ IDLE`, 1 |
| after the reload | `○ IDLE`, 1 | `● BUSY`, 3 | `○ IDLE`, 1 |
| after the sleep | `○ IDLE`, 1 | `○ IDLE`, 1 | `○ IDLE`, 1 |

A round of real queries takes longer than 2 s on a busy machine, so 3 rounds are enough; 1 is a failure. On 2.1.332 Claude Code itself writes one line about the reload into the transcript.

**Cannot be shown without a login:** real subagents, a real permission prompt, a main turn on 2.1.332. The unit tests cover them, and item 60 is for a person.

## Appendix: `tests/pane/turn-state.test.ts`

```ts
import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type ProcessScript } from './harness';
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { register } from '../../plugin/hooks/pane';

// Issue #69: busy, waiting and idle are the main session's. A subagent raises
// turn.start and turn.complete too, and a reload in the middle of a turn
// starts from a fresh model.
const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const AGENT = { agentId: 'agent-1' };

function boot(opts: { store?: Record<string, unknown>; unknown?: string[] } = {}) {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_FIXTURES.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process, store: opts.store });
  let lists = 0;
  const list = $.agent.list;
  $.agent.list = () => ((lists += 1), list());
  let usage = 0;
  const read = $.session.usage;
  $.session.usage = ((o?: never) => ((usage += 1), read(o))) as typeof read;
  const { on, dispatch, registrations } = fakeOn($, { surface: { columns: 160, bodyColumns: 72 }, unknown: opts.unknown });
  register(on, {});
  const start = () => dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
  const open = async () => {
    await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
    await settle();
  };
  const turnStart = (who: { agentId?: string } = {}) => dispatch('turn.start', { text: 'hi', turnId: 't', ...who }, () => ({ turnId: 't' }));
  const turnComplete = (who: { agentId?: string } = {}) =>
    dispatch('turn.complete', { answer: 'ok', durationMs: 900, isAborted: false, turnId: 't', reason: 'answer', ...who }, () => ({ text: 'ok' }));
  const state = (status: string, waitingFor?: string) =>
    dispatch('session.state', { status, ...(waitingFor === undefined ? {} : { waitingFor }) }, () => ({ status }));
  const advance = async (ms: number) => {
    for (let left = ms; left > 0; left -= 1000) {
      $.clock.tick(Math.min(1000, left));
      await settle();
    }
  };
  /** The inline form's first row: `● BUSY · turn 1 · 0:02 · …`. */
  const line = async () => renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 80, { placement: 'inline' })), 80)[0] ?? '';
  const polls = (verb = 'summary') => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] === verb).length;
  /** Rounds in the next 10 s: 5 while busy, 1 otherwise. */
  const rounds = async () => {
    const before = polls();
    await advance(10_000);
    return polls() - before;
  };
  return { $, dispatch, registrations, start, open, turnStart, turnComplete, state, advance, line, polls, rounds, lists: () => lists, usage: () => usage };
}

for (const reported of [false, true]) {
  test(`a subagent's start and end in the middle of a turn move nothing but the agent list (${reported ? 'with' : 'without'} session.state)`, async () => {
    const p = boot();
    await p.start();
    await settle();
    await p.open();
    if (reported) await p.state('busy');
    await p.turnStart();
    await p.advance(2000);
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:02/);

    const lists = p.lists();
    assert.deepEqual(await p.turnStart(AGENT), { turnId: 't' });
    await p.advance(1000);
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:03/, 'neither the number nor the clock');
    assert.deepEqual(await p.turnComplete(AGENT), { text: 'ok' });
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:03/, 'still busy');
    await settle();
    assert.equal(p.lists(), lists + 2, 'the agent list is read at both');
    const usage = p.usage();
    assert.equal(await p.rounds(), 5, 'a round every 2 s');
    assert.equal(p.usage(), usage + 10, 'the usage timer runs on');

    await p.turnComplete();
    if (reported) await p.state('idle');
    assert.match(await p.line(), /^○ IDLE · turn 1 · —/);
    assert.equal(await p.rounds(), 1, 'a round every 10 s');
  });
}

test('a reload in the middle of a turn: the pane is busy, though session.state arrives while session.start still runs', async () => {
  const p = boot({ store: { pane: { open: true, view: 'overview' } } });
  const starting = p.start();
  await p.state('busy');
  await starting;
  await settle();
  await settle();
  assert.match(await p.line(), /^● BUSY · turn 0 · —/, 'when the turn began is not known, so no clock');
  assert.equal(await p.rounds(), 5);
  await p.turnComplete();
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE/);
});

test('a reload while a prompt waits on the person: the pane is waiting', async () => {
  const p = boot({ store: { pane: { open: true, view: 'overview' } } });
  const starting = p.start();
  await p.state('waiting', 'permission prompt');
  await starting;
  await settle();
  await settle();
  assert.match(await p.line(), /^◆ WAITING/);
});

test('a permission prompt in a turn: waiting, read at once, then at the idle cadence; the turn clock runs on', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(1000);
  const before = p.polls();
  await p.state('waiting', 'permission prompt');
  await settle();
  assert.equal(p.polls(), before + 1, 'one round at once');
  const usage = p.usage();
  assert.equal(await p.rounds(), 1);
  assert.equal(p.usage(), usage, 'no usage read while nothing runs');
  assert.match(await p.line(), /^◆ WAITING · turn 1 · 0:11/);
  await p.state('busy');
  assert.match(await p.line(), /^● BUSY · turn 1 · 0:11/);
  assert.equal(await p.rounds(), 5);
});

test('a background agent that outlives the turn keeps the session busy, with no turn clock and every verb read', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(2000);
  const during = p.polls('advice');
  await p.advance(2000);
  assert.equal(p.polls('advice'), during, 'advice waits for the end of the turn');
  await p.turnComplete();
  assert.match(await p.line(), /^● BUSY · turn 1 · —/);
  assert.equal(await p.rounds(), 5);
  assert.ok(p.polls('advice') > during);
  await p.turnComplete(AGENT);
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE · turn 1/);
});

test('a Claude Code without session.state: the plugin loads and follows the main turn', async () => {
  const p = boot({ unknown: ['session.state'] });
  await p.start();
  await settle();
  await p.open();
  assert.match(await p.line(), /^○ IDLE · turn 0/);
  await p.turnStart();
  await p.advance(1000);
  assert.match(await p.line(), /^● BUSY · turn 1 · 0:01/);
  assert.equal(await p.rounds(), 5);
  await p.turnComplete();
  assert.match(await p.line(), /^○ IDLE · turn 1/);
  assert.equal(await p.rounds(), 1);
});

test('the glob hears session.state alone: no other session event is sent to the plugin', () => {
  const globs = boot().registrations.filter((r) => r.event.includes('*'));
  assert.deepEqual(globs.map((r) => [r.event, r.matcher]), [['session.*', { status: ['busy', 'waiting', 'idle'] }]]);
});

test('a Stop ends the turn and its clock; the session stays busy until session.state says otherwise', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(1000);
  await p.dispatch('session.stop', { isTurnRunning: true }, () => ({ isTurnRunning: true }));
  assert.match(await p.line(), /^● BUSY · turn 1 · —/);
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE · turn 1 · —/);
  assert.equal(await p.rounds(), 1);
});
```
