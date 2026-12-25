# The Pane Stops Doing Work Nobody Sees: Implementation Plan (issue #73)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** An open pane does work only when something it shows changed. Unchanged `cctop query` answers and unchanged usage readings cause no model change and no render. The one-second usage timer is replaced by Claude Code's own events. A hidden pane starts no `cctop` process apart from one small round when a main turn ends, and it polls again at once when it is shown. A slow round stretches the poll interval. The "pane is open" marker keeps its own heartbeat, so `cctop split` and `cctop pane status` still see a hidden pane as open. Ages the pane computes itself follow #72's rule (whole minutes while idle).

**Architecture:** Everything is in `plugin/hooks/` and its tests. Nothing under `src/` changes.
- `poller.ts` keeps the text of each verb's last applied answer and drops an answer whose text is the same. `pollInterval` also takes the last round's duration. New `pause`/`resume` and a verb subset for `tick`.
- `model.ts` labels every `Model` key as drawn or bookkeeping (`MODEL_KEYS`). `needsRender(before, after)` is true only when a drawn key changed. The `usage`, `round` and `tick` reducers return the same object, or change bookkeeping only, when nothing new arrived.
- `pane.tsx` asks for a render only when `needsRender` says so. It reads usage from `session.measure` and once per main `turn.step` (no timer), and runs a 10 s heartbeat while open. The heartbeat writes the marker, reads `$.ui.panes()`, and sends one probe invalidate when nothing has invalidated for 60 s, so the hidden watch never runs dry. It pauses the poller while the pane is hidden and resumes it on the next render.
- `views/format.ts` gets `Ages` and `shownClock`, a mirror of `src/clock.rs`'s `Ages`, read off `summary.clock`. The views use them for the ages they compute from the render clock.
- `scripts/pane_e2e.py` gets two modes: `quiet` (bytes written to the terminal, renders and queries over 60 s idle) and `hidden` (queries while `/diff` hides the pane, and the refresh when it comes back).

**Tech Stack:** TypeScript (Node ≥ 22, `node --test`), Python 3 for the harness, tmux. No new dependency.

**Spec:** issue #73. The rules for every ticket are in #66. It builds on #72 (`summary.clock`, `clock::FIELDS`, `docs/query.md` "The clock") and on the pty harness part of #84 (`scripts/pane_e2e.py`).

## Global Constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `3d474d2235d8ce8cb27c3b63d0caa873e15ba551`. Make local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call (no `claude -p`, no `BUN_BE_BUN`). Run it only through `scripts/pane_e2e.py`, with at most two panes at once (`check` opens four in parallel, so run it as `--only` slices of two, or accept that `make check-pane` is the harness's own exception noted on #84). Never touch `~/.claude` or `~/.cctop`. Remove every temporary folder you make, including the harness's `cctop-e2e-*` folders from your runs. Never kill a process you did not start.
- Put no local paths, session ids or email in commits. Each commit builds and passes `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin` and `make check`. Write commit subjects in prose (`Pane: …`, `Poller: …`, `Tests: …`, `Harness: …`, `Docs: …`) and end each with the session's two attribution lines.
- Run `make check` and `npm test` one after the other, never side by side (timing tests). Run long and timing checks, and every `pane_e2e.py` run, under `caffeinate -s -i`.
- The plugin keeps running on Claude Code 2.1.332. `session.measure`, `turn.step` and `$.ui.panes()` all exist in `tests/contract/claude-code-2.1.332.d.ts` (lines 6288, 6356, 3258), so no glob or fallback is needed. `npm run typecheck` proves the types (`tsconfig.oldest.json`). Task 0 proves the load.
- No version change: 0.12.0 and plugin 0.14.0 belong to the release commit.
- Validator rules (`CLAUDE.md`): keep module state in module-scope `let`s. Pass `$` only into top-level `function`s of `pane.tsx`. Never name a local `h` or `Fragment`. Failures in a `.catch` read `next.error`.
- Keep no model text. `turn.step` chunks and `session.measure` can carry the model's words. Forward the stream untouched, never read a chunk's text, and store only the usage figures.

## What the base does (read for this plan)

- **Renders.** `replaceModel` (`pane.tsx:286`) asks for a render on every new `Model` object while the pane is open. Each poll creates one twice: `round` builds a new `query` object even when every answer is the same (`model.ts:442`), and `tick` writes `queryAt` (`model.ts:446`). `usage` always builds a new model (`model.ts:383`). So every poll and every usage read asks for a render, even when nothing drawn moved.
- **Usage.** `startUsageTimer` (`pane.tsx:1263`) calls `$.session.usage()` every second while busy and the pane is open. It is also called on open, after `turn.complete` and after a `/clear` rotation.
- **Polling.** `poller.ts` polls on `$.clock.every(2 s busy | 10 s idle)` from `start` (the pane opens and the binary is present) until `stop` (the pane closes). Hidden does not stop it. Each round writes the marker (`poller.ts:368`). That write is the marker's only refresh while the pane is open, apart from visibility changes.
- **Hidden.** It is detected only after an invalidate: `watchForRender` (`pane.tsx:175`) marks the pane hidden when no `ui.render` arrives within `HIDDEN_AFTER_MS` (2 s) and pins `HIDDEN_STATUS`. A render lifts it (`noteRender`). With fewer invalidates the watch fires less often (trap 1). `docs/claude-code-panels.md` §5.4 says that under `/diff` no render is requested, and that hiding `/diff` brings the pane back "at once".
- **Marker readers.** `src/pane.rs:60` and `src/split.rs:11` count `open: true` with a `heartbeatAt` older than 30 s as closed (trap 2). `STALE_AFTER_MS` (`poller.ts:69`) is the same 30 s and drives the `cctop query stale` footer.
- **Coach consumers.** `coachChanged` (toast, `notifyNudge`) and `placeNotes` run on a changed `query.coach` / `query.summary` reference (trap 3). They do nothing while the pane is closed, because the poller does not run then.
- **Render-clock ages** (the pane computes them from the render hook's `now`): the coach nudge's `N ago` (`views/coach.tsx:529`, `formatAgo`), the background tasks' elapsed (`views/agents.tsx:112`, `formatDuration`), the rate-limit `resets in` (`model.ts:625`, `formatCountdown`, via `views/overview.tsx:476`). Two more run only while busy: the turn's elapsed in the header (`views/overview.tsx:56`) and the running tool (`views/tools.tsx:52,65`). Every other age is query text, which #72 already steps.
- **The harness** runs without a login (`env -i`, an empty `CLAUDE_CONFIG_DIR`), so the byte check runs anywhere `claude` and `tmux` are installed. It is local only, not CI, because CI has no `claude`.

## Decisions (Proposed; the maintainer may object)

1. **Compare whole answers; the pane gets no copy of `clock::FIELDS`.** Between two clock steps every answer is byte-identical: that is #72's contract, proven by `tests/clock_steps.rs` and `pane_e2e.py steady`. So an answer whose text changed holds either new data or a due clock step, and the pane must draw both. Comparing with the clock fields left out would hide the due step (its ages would freeze until the next real change) or need a second clock in the plugin. A TS copy of `FIELDS` would also drift from the Rust list. The ticket's "leaving out the clock-driven fields" therefore holds by construction: a change in those fields alone happens only at a due step. Task 9's `quiet` check proves it in the real pane. If the maintainer wants the list in the pane anyway, `query round` can add a `clock_fields` entry later without breaking older plugins.
2. **What counts as drawn.** `MODEL_KEYS` labels every `Model` key `'drawn'` or `'books'`. Bookkeeping: `queryAt`, `usageAt`, `lastBreakdownAt`, `renderedAt`, `lastTree`, `loadedAt`, `selfCheck`, `openedAt`, `visibility`, `hiddenBy` (new), `coachToasted`, `coachToastTurn`, `lastRoundMs` (new). Everything else is drawn. Because the table is a `Record<keyof Model, …>`, a new field does not compile until someone labels it. When unsure, label it `drawn`.
3. **Usage by events.**
   - `session.measure` applies `{context, rateLimits, cost, promptCache}` onto the last `usage` (`startedAt` is kept), whether the pane is open or not: it is pushed and free.
   - Each main `turn.step` (`e.agentId === undefined`) makes one `$.session.usage()` read after its stream ends, while the pane is open and not hidden.
   - One read stays on open and after a `/clear` rotation. The read after `turn.complete` goes: `session.measure` covers it.
   - Identical figures change no drawn key.
4. **Hidden** (`model.visibility === 'hidden'`) has two causes. `hiddenBy: 'render'`: the existing 2 s watch after an invalidate, which is the `/diff` case and pins `HIDDEN_STATUS`. `hiddenBy: 'panes'`: `$.ui.panes()` lists our pane with `isShown: false` or `isPlaced: false`, a tab behind another pane or one waiting undrawn, and no status is pinned (the `/diff` wording would be wrong there).
   - While hidden the poller is paused: no timer, no round.
   - **Trap 3, the agreed slow poll:** at the end of each main turn (`session.state` idle, or `turn.complete` on a Claude Code without `session.state`) one `query round --verbs coach,summary` runs (`HIDDEN_VERBS`). That keeps toasts, notifications and placed transcript rows coming at the moment they are placed (between turns), and costs nothing while idle. With no binary that has `round`, it is two single-verb processes.
5. **Resume.** Any `ui.render` of the pane while it is hidden, and a heartbeat whose `$.ui.panes()` shows it placed and shown again, lifts the hidden state and calls `poller.resume()`. That runs one full round at once and re-arms the timer, so fresh data arrives within one round, well inside one interval. Stale is judged from the resume, so the `cctop query stale` footer does not flash on return.
6. **Heartbeat** (`HEARTBEAT_MS = 10_000`, while open, hidden or not):
   - It writes the marker, which stays fresh against the 30 s readers with two writes to spare.
   - It reads `$.ui.panes()`.
   - If nothing has invalidated for `VISIBILITY_PROBE_MS = 60_000` while the pane counts as visible, it invalidates once. That re-arms the 2 s watch, so `/diff` is noticed within about 70 s even when no data changes. An unchanged tree sends 0 bytes to the terminal, and while idle the minute clock step usually invalidates first anyway.
   - Rounds keep writing the marker too.
7. **Slow rounds.** `pollInterval(model, lastRoundMs) = min(MAX_POLL_MS, max(base, SLOW_FACTOR × lastRoundMs))`, with `SLOW_FACTOR = 4` (a round takes at most about a quarter of wall time) and `MAX_POLL_MS = 60_000`. `base` is 2 s busy and 10 s otherwise. A failed round counts its time too. Stale is judged at `staleAfter(interval) = max(STALE_AFTER_MS, 3 × interval)`, so a stretched interval does not turn the footer stale.
8. **Render-clock ages** follow #72 through `summary.clock`:
   - `shownClock(model, now)` is `summary.clock.now_ms` while the main turn is not running and `step_ms ≥ 60 000`. Otherwise it is `now`.
   - `agesOf(model).minutes` is true under the same condition, so idle ages print `<1m`, `4m`, `2h10` and the pane's own ages match the answer's texts.
   - While busy the pane keeps seconds and the render's own clock, as today.

## Riskiest assumption: test it first (Task 0)

**The pane can be told hidden from shown without the renders it no longer asks for.** The design relies on three facts:
- (a) hiding `/diff` makes Claude Code render the pane without an invalidate from us (§5.4 says "at once", read from the binary on 2.1.270, never observed in the harness);
- (b) an idle Claude Code with the pane open writes 0 bytes to the terminal when the tree is unchanged (without this the byte check cannot pass, whatever the plugin does);
- (c) what `$.ui.panes()` answers while `/diff` holds the dock.

If (a) fails, resume must come from the heartbeat: it would invalidate every 10 s while hidden, and the watch would decide. If (b) fails, the byte check counts the difference against a pane-closed control run. (c) only decides whether `hiddenBy: 'panes'` also covers `/diff`. The design does not depend on it.

## File Structure

| File | Change |
|---|---|
| `plugin/hooks/model.ts` | `MODEL_KEYS`, `needsRender`; `hiddenBy`, `lastRoundMs` fields; `usage`/`round`/`tick` reducers return early on nothing new; `round` action gains `answered`; `usage.measure` action |
| `plugin/hooks/poller.ts` | per-verb last text, dedupe; `pollInterval(model, lastRoundMs)`, `staleAfter`; `pause`/`resume`/`paused`; `tick(verbs?)`; round timing; constants |
| `plugin/hooks/pane.tsx` | `replaceModel` gated by `needsRender`; usage timer removed; `session.measure` and `turn.step` hooks; heartbeat (marker, panes, probe); pause/resume; hidden turn-end round |
| `plugin/hooks/views/format.ts` | `Ages`, `agesOf`, `shownClock`, `ageAgo`, `ageLong`, `ageCountdown` |
| `plugin/hooks/views/coach.tsx`, `agents.tsx`, `overview.tsx`, `tools.tsx`, `model.ts` (`usageRows`) | read ages through the above |
| `tests/pane/harness.ts` | fake `$.ui.panes()` (`ui.panesAnswer`), `dispatchStream` for `turn.step` |
| `tests/pane/quiet.test.ts` (new) | unchanged answers and usage cause no render |
| `tests/pane/hidden.test.ts` (new) | hidden pane: no process beyond the slow round, resume, marker heartbeat, probe |
| `tests/pane/ages.test.ts` (new) | the `Ages` table shared with `src/clock.rs` |
| `tests/pane/poller.test.ts`, `lifecycle.test.ts`, `turn-state.test.ts`, `visibility.test.ts` | adapt the tests that assumed a usage timer or a render per poll |
| `scripts/pane_e2e.py` | `quiet` and `hidden` modes, `Pane(git=True)`, the byte counter |
| `docs/verification/pane.md` | item 63, pending |
| `docs/claude-code-panels.md` §5.4 | what Task 0 read: `$.ui.panes()` under `/diff`, the render on return |
| `CLAUDE.md` | the two new harness modes on the `make check-pane` line |

## Tasks

### Task 0: Spike the riskiest assumption (no commit)

- [ ] Build the base: `cargo build --release` (under `caffeinate -s -i`).
- [ ] In a scratch copy of the harness (scratchpad, not the tree), add a byte counter: `tmux -L <socket> pipe-pane -O -t 0 'python3 -u <dir>/count.py <dir>/bytes.log'`. `count.py` reads stdin in chunks and writes `<epoch ms> <bytes>` per chunk.
- [ ] Run fixture A live (`live=True`, `CCTOP_PANE_CHARTS=cells`) for 120 s twice, once with `pane=False` (plugin loaded, no pane) and once with the pane open. Record bytes outside the first 15 s settle, the minute steps from the kept answers' `summary.clock.now_ms`, and the debug-log lines per `Pane` render (find the line the log writes per render; record its exact pattern for Task 9).
- [ ] Give the work folder a git repo with one committed file and one edit, open the pane, type `/diff`, wait 30 s, type `/diff` again. In the plugin copy only (`self.dir/plugin`), add a temporary `$.ui.log` of `JSON.stringify(await $.ui.panes())` in a 5 s `$.clock.every`, and a log line in the `ui.render` hook. Record: whether the screen shows the diff panel, what `panes()` says under `/diff`, and whether a render arrives within 1 s of the second `/diff` without an invalidate.
- [ ] Load check on 2.1.332: a module with an `async function*` `turn.step` hook that `return yield* next(e)` and a `session.measure` hook loads (`self-check` line in the log) with the 2.1.332 build first on PATH (from npm `@anthropic-ai/claude-code-darwin-x64@2.1.332`, as #71 did), and `claude plugin validate --strict` accepts the generator hook.
- [ ] Write the readings into this plan under "Task 0 readings" and choose the branch:
  - (a) true: resume by render, as designed.
  - (a) false: the heartbeat invalidates every 10 s while hidden by `render`.
  - (b) false: Task 9 subtracts the control run.
  - `/diff` unreachable in the harness: the `hidden` mode uses `panes()` hiding instead (open a second pane of a scratch plugin) and says so.
  - Then remove the scratch folders.

### Task 1: Ages and the shown clock (`views/format.ts`)

- [ ] Test `tests/pane/ages.test.ts`:
  - `ages: by the minute and by the second, as src/clock.rs prints them`: copy the table of `ages_print_seconds_or_whole_minutes` (`src/clock.rs:614`) row by row. `ageAgo(MINUTES, 0) === '<1m'`, `ageAgo(MINUTES, 59_999) === '<1m'`, `ageAgo(MINUTES, 252_000) === '4m'`, `ageLong(MINUTES, 7_800_000) === '2h 10m'`, `ageAgo(MINUTES, 7_800_000) === '2h10'`, `ageAgo(SECONDS, 8_000) === '8s'`, `ageLong(SECONDS, 48_000) === '0:48'`, `ageAgo(MINUTES, -5_000) === '<1m'`.
  - `ageCountdown: minutes under a minute read <1m, seconds otherwise`: `ageCountdown(MINUTES, 30_000) === '<1m'`, `ageCountdown(SECONDS, 30_000) === '30s'`, `ageCountdown(MINUTES, 9_000_000) === '2h 30m'`, `ageCountdown(X, 0) === 'now'`.
  - `agesOf and shownClock follow summary.clock`: an idle model with `summary.clock = {now_ms: T, step_ms: 60000, from_ms: F}` gives `agesOf(m).minutes === true` and `shownClock(m, T + 42_000) === T`. The same with `step_ms: 5000` gives `false` and `T + 42_000`. With `step_ms: null` or no summary: `false` and `now`. A busy model (`turn.startedAt` set, state `busy`) with a 60 000 step gives `false` and `now`.
  - Run `npm test`: it fails because the exports do not exist.
- [ ] Implement in `plugin/hooks/views/format.ts`:
  ```ts
  export type Ages = { minutes: boolean };
  export const SECONDS: Ages; export const MINUTES: Ages;
  export function agesOf(model: Model): Ages;
  export function shownClock(model: Model, now: number): number;
  export function ageAgo(a: Ages, ms: number): string;       // formatAgo, or <1m / Nm under an hour
  export function ageLong(a: Ages, ms: number): string;      // formatDuration, or <1m / Nm under an hour
  export function ageCountdown(a: Ages, ms: number): string; // formatCountdown, <1m under a minute
  ```
  Read `summary.clock` with the existing `at()` helper. A missing or non-number `step_ms` means seconds.
- [ ] Commit: `Pane: ages and the shown clock read off summary.clock (#73)`.

### Task 2: Render only when something drawn changed (`model.ts`, `pane.tsx`)

- [ ] Tests in `tests/pane/quiet.test.ts`:
  - `needsRender: bookkeeping alone draws nothing`: `needsRender(m, reduce(m, {type: 'tick', at, ok: true})) === false`. Also `false` for `renderedAt`, `usageAt`, `lastBreakdownAt` and `coachToasted` changes. It is `true` for `reduce(m, {type: 'query', verb: 'tools', data: {...}})` and for `view` and `stale` changes.
  - `MODEL_KEYS names every key of a model`: `Object.keys(initialModel()).sort()` deep-equals `Object.keys(MODEL_KEYS).sort()`. The compile-time half is the `Record<keyof Model, …>` type.
  - `reduce: a round with nothing new is the same model`: `reduce(m, {type: 'round', answers: {}, answered: []}) === m`. `answered: ['tools']` with `queryErrors.tools` set clears the error and keeps `query` the same object.
  - `reduce: usage with the same figures changes only usageAt`: `needsRender(m1, reduce(m1, {type: 'usage', usage: sameCopy, at: later})) === false`, and `m2.query === m1.query`.
  - Run: they fail on the missing exports, and on `round` and `usage` building new objects.
- [ ] Implement:
  ```ts
  export const MODEL_KEYS: Readonly<Record<keyof Model, 'drawn' | 'books'>>;
  export function needsRender(before: Model, after: Model): boolean; // some drawn key with before[k] !== after[k]
  ```
  Extend the `round` action with `answered: QueryVerb[]`: `answers` holds only the changed verbs, `answered` every verb that answered, which clears its error. Add fields `hiddenBy: 'render' | 'panes' | null` and `lastRoundMs: number | null` to `Model` and `initialModel`, both `books`. Reset them on close (`paneClosed`), not on `session.id` rotation. In `pane.tsx` `replaceModel`: `if ((model.open || model.actOpen) && needsRender(before, model)) requestRender(...)`. Every other branch of `replaceModel` stays.
- [ ] Adapt `tests/pane/lifecycle.test.ts` `20 model changes in 1 s …`: it must use drawn changes. Use `session.compact`, which changes `compactions` (drawn), so the test should pass unchanged. Confirm that it does.
- [ ] Commit: `Pane: a model change that draws nothing asks for no render (#73)`.

### Task 3: The poller drops unchanged answers (`poller.ts`)

- [ ] Tests in `tests/pane/poller.test.ts`:
  - `a round whose answers did not change dispatches nothing that draws`: `bootPoller` with `roundScripts()`. After the first tick, capture `model()`. Run a second tick with the same scripted answer. Assert `model().query === before.query` and `needsRender(before, model()) === false`.
  - `a round with one changed verb applies only that verb`: swap `fixture('tools')` for a changed copy in the script. Assert `model().query.tools` deep-equals the new copy, and `model().query.summary === before.query.summary` (same reference).
  - `a single-verb poll (no round) skips an unchanged stdout`: with `binaryScripts(HELP)`, two ticks give `model().query.summary` as the same reference.
  - `after a /clear the first answers apply even when their text is the same`: rotate the id (as in `a rotated session id …`), answer the same text, and assert `model().query.summary` is defined.
  - `a verb that failed and answers the same text again clears its error`: fail `tools` in one round, answer the old text in the next, and assert `model().queryErrors.tools === undefined`.
  - Run: they fail because the base re-dispatches every answer.
- [ ] Implement: `const lastText = new Map<QueryVerb, string>()`.
  - Single verb: compare `result.stdout`.
  - Round: compare `JSON.stringify(round.answers[verb])`.
  - Skip a verb only when its text matches **and** `getModel().query[verb] !== undefined`, which covers rotation and first answers.
  - Set `lastText` only when the answer is applied. Clear it in `sync` on rotation.
  - Dispatch `round` with `answers` (changed only) and `answered`, and skip the dispatch when both are empty and no error needs clearing.
  - `queryNow` follows the same rule.
- [ ] Commit: `Poller: an answer that did not change is not applied again (#73)`.

### Task 4: Usage from events, not a timer (`pane.tsx`, `harness.ts`)

- [ ] Harness. Add `dispatchStream(event, e, chunks: unknown[], result: unknown)` to `fakeOn`. It runs the chain's async generators: the innermost `next(e)` is an async generator that yields `chunks` and returns `result`, with `.result` set. It drains the outer generator and returns its return value, as Claude Code does.
- [ ] Tests in `tests/pane/quiet.test.ts`, through the hooks (`boot` as in `lifecycle.test.ts`, pane open, binary present):
  - `busy for 10 s reads usage once per main step, not once a second`: `turnStart`, `$.clock.tick(10_000)` gives no `session.usage` call beyond the open's one. Count calls by wrapping `$.session.usage` in the test. Then three `dispatchStream('turn.step', {turnId:'t1', index:i, model:'m', messageCount:3}, [{kind:'text', text:'secret'}], {...})` give exactly 3 more reads.
  - `a subagent's step reads nothing`: a step with `agentId: 'a1'` makes 0 reads.
  - `a step's stream passes through untouched and nothing keeps its text`: the chunks yielded out equal the chunks in (deep-equal). The result equals the core's. `JSON.stringify(model-visible state)` does not contain `secret`. Assert this through the marker file and the rendered text (`renderToText`) of every view.
  - `session.measure applies the figures without a read, and the same figures draw nothing`: dispatch `session.measure` with `{context:{tokens:1000, window:200000}, rateLimits:[], changed:['context']}`. The Overview's text shows `1k / 200k`, and there is no new `session.usage` call. Dispatch the same figures again 5 s later: `$.ui.invalidates['ui.render']` is unchanged.
  - `no usage timer is ever armed`: after `turnStart`, `$.clock.pending()` equals the count before it plus the poller's re-armed timer only. Assert `pending()` is unchanged across `turnStart` (the poller's timer is replaced, not added).
  - Run: they fail (the base reads every second; there is no `turn.step` or `session.measure` hook).
- [ ] Implement:
  - Delete `USAGE_POLL_MS`, `usageTimer`, `startUsageTimer` and `stopUsageTimer`. `followState` keeps only `poller?.reschedule()`.
  - `on('session.measure', ($, e, next) => { noteMeasure($, e); return next(e); }).catch(...)`.
  - `on('turn.step', async function* ($, e, next) { const result = yield* next(e); if (e.agentId === undefined) noteStep($); return result; }).catch(($, e, next) => next(e))`. Use the stream form the d.ts shows for `.catch` on a streaming event.
  - `noteStep($)`: `if (model.open && model.visibility !== 'hidden') readUsage($)`.
  - `noteMeasure($, e)`: `apply($, {type: 'usage', usage: {...(model.usage ?? {startedAt: 0}), context: e.context, rateLimits: e.rateLimits, cost: e.cost, promptCache: e.promptCache}, at})` and `notifyResets` as `readUsage` does. Leave out keys that are `undefined` (`exactOptionalPropertyTypes`).
  - Remove the `readUsage` after `turn.complete`.
- [ ] Adapt tests that counted the usage timer: grep `tests/pane` for `session.usage` counts and `USAGE_POLL_MS`. Each changed assertion keeps its intent (fresh figures at turn end now come from `session.measure`).
- [ ] Commit: `Pane: usage comes from session.measure and each main step, not a 1 s timer (#73)`.

### Task 5: A slow round stretches the interval (`poller.ts`)

- [ ] Tests in `tests/pane/poller.test.ts`:
  - `pollInterval: a slow round stretches the interval, capped at a minute`: `pollInterval(busyModel, 0) === 2000`, `pollInterval(busyModel, 3000) === 12000`, `pollInterval(idleModel, 2000) === 10000`, `pollInterval(idleModel, 20000) === 60000`.
  - `a round that took 3 s while busy: the next tick is 12 s later, a fast one brings 2 s back`: the script for the round is a `() => Promise` that advances the fake clock by 3 000 ms before it answers (`$.clock.tick` inside the script). Count rounds over `advance(11_000)` (0 new) and `advance(1_000)` (1 new). Then make the script fast again and assert 2 s spacing.
  - `stale waits three intervals once the interval is stretched`: with `lastRoundMs` giving a 60 s interval, `advance(45_000)` with no answer leaves `model().stale === false`, and `advance(135_000)` gives `true`.
  - Run: they fail (`pollInterval` takes one argument; the interval is fixed).
- [ ] Implement:
  ```ts
  export const SLOW_FACTOR = 4; export const MAX_POLL_MS = 60_000;
  export function pollInterval(model: Model, lastRoundMs?: number | null): number;
  export function staleAfter(intervalMs: number): number;
  ```
  `round()` reads the clock before and after. It dispatches `{type: 'round.timed', ms}` (`lastRoundMs`, books) and calls `poller.reschedule()`. `updateStale` uses `staleAfter(pollInterval(getModel(), getModel().lastRoundMs))`.
- [ ] Commit: `Poller: a slow round waits longer before the next (#73)`.

### Task 6: The marker's own heartbeat (`pane.tsx`) — do it after Task 7

- [ ] Test in `tests/pane/hidden.test.ts`:
  - `the marker stays fresh while polling is paused`: open the pane, hide it (`surface.hidden = true`, a drawn change, `tick(HIDDEN_AFTER_MS)`), then `$.clock.tick(120_000)` in steps of 5 000. At each step, `Date.parse(marker().heartbeatAt)` is at least `now - 15_000`, and `marker().open === true` and `marker().visibility === 'hidden'`. No `cctop query` was started meanwhile (the paused poller from Task 7; until Task 7 lands, assert only freshness).
  - `the heartbeat stops with the pane`: after `close('person')` and `tick(60_000)`, the marker's `heartbeatAt` equals the close's write and `open === false`.
  - Run: on the base the polls keep the marker fresh by accident, so the test is only meaningful once polling pauses. **Order:** do Task 7 before this task. With Task 7's pause in place and no heartbeat, this test is red (the heartbeat is 120 s old). After this task it is green. Task 7's commit therefore carries a temporary write of the marker in `markHidden` only, which this task replaces.
- [ ] Implement: `let heartbeatTimer: Timer | null`. `startHeartbeat($)` runs in `openPane` when the pane was not open and arms `$.clock.every(HEARTBEAT_MS, () => heartbeat($))`. `stopHeartbeat()` runs in `paneClosed` and `register`. `heartbeat($)` calls `updateMarker($)` now; Task 7 adds the panes read and the probe.
- [ ] Commit: `Pane: the marker keeps its own 10 s heartbeat while the pane is open (#73)`.

### Task 7: A hidden pane stops polling and comes back at once (`pane.tsx`, `poller.ts`, `harness.ts`)

- [ ] Harness: `ui.panes` answers `$.ui.panesAnswer` when it is set. Otherwise it lists each id in `openIds` as `{id, title: id, isShown: !surface.hidden, isFocused: false, isPlaced: true}`. Expose `panesAnswer` on `FakeExtras.ui`.
- [ ] Tests in `tests/pane/hidden.test.ts`:
  - `a pane hidden by /diff starts no cctop process while idle`: open, settle, `surface.hidden = true`, a drawn change, `tick(HIDDEN_AFTER_MS)` (status pinned). Then `const before = queries().length; tick(300_000)`. Assert `queries().length === before`.
  - `a hidden pane runs one coach-and-summary round when a main turn ends`: hidden as above, then `turnStart`, `session.state busy`, `turnComplete`, `session.state idle`. Exactly one new query, `['cctop','query','round','--verbs','coach,summary', …]`. A subagent's `turn.complete` (`agentId`) adds none. With a binary without `round`, it is two queries, `coach` and `summary`.
  - `showing it again refreshes within one interval`: hidden for 60 s, then `surface.hidden = false` and `dispatch('ui.render', paneRender(...))`. After `settle()` a full `query round` (every polled verb) has started, so the delay is 0 ms, under `IDLE_POLL_MS`. After `tick(IDLE_POLL_MS)` one more starts: the timer runs again. `$.ui.statuses` ends with `undefined`. `model stale` is false: the footer has no `cctop query stale` line in `renderToText`.
  - `a pane listed as not shown counts as hidden, with no status line`: `$.ui.panesAnswer = [{id:'cctop', isShown:false, isPlaced:true, …}]`, `tick(HEARTBEAT_MS)` gives `marker().visibility === 'hidden'` and `$.ui.statuses` without `HIDDEN_STATUS`. Then `tick(120_000)` gives 0 queries. Set `panesAnswer` back to shown and `tick(HEARTBEAT_MS)`: one round starts and the visibility is `visible`.
  - `a visible pane that has not invalidated for a minute is probed once`: open, settle, no changes, `tick(VISIBILITY_PROBE_MS + HEARTBEAT_MS)` gives exactly one more `ui.render` invalidate. With `surface.hidden = true` set beforehand, the watch then marks it hidden within `HIDDEN_AFTER_MS`.
  - `a hidden pane reads no usage on a step`: hidden, then a main `turn.step` makes 0 `session.usage` calls. `session.measure` still applies (the model's `usage` moves).
  - Run: they fail (the base keeps polling every 10 s while hidden; there is no panes read and no probe).
- [ ] Implement:
  - `poller.ts`: `pause()` cancels the timer and keeps `active`, so answers in flight still apply. `resume()` reads the clock into `startedAt`, re-arms the timer and ticks now. `paused()`. `tick(verbs?: readonly QueryVerb[])` runs `round(verbs)`, where `round` intersects `wanted` with `verbs` when given and skips the marker write and `tick` dispatch for a subset round (those time the full rounds only). `reschedule()` does nothing while paused.
  - `pane.tsx`:
    - `markHidden($, by)`: set `hiddenBy`; pin the status only for `'render'`; call `poller?.pause()`; update the marker.
    - `noteRender`: when it was hidden, reset `hiddenBy` and call `poller?.resume()`.
    - `heartbeat($)`: `updateMarker`. Then `$.ui.panes()`: our row missing (closed under us) changes nothing, since `ui.close` handles it. `!isShown || !isPlaced` gives `markHidden($, 'panes')`. Shown and placed while `hiddenBy === 'panes'` lifts it and resumes. Then the probe, if `visibility !== 'hidden'` and `now - invalidatedAt >= VISIBILITY_PROBE_MS`.
    - Turn end while hidden, in `noteState` (`idle`) and in `turn.complete` when `!model.turn.isStateReported`: `void poller?.tick(HIDDEN_VERBS)`.
    - `HIDDEN_VERBS: readonly QueryVerb[] = ['coach', 'summary']` goes in `model.ts`.
  - Keep `failedVerbs` from naming errors of verbs a hidden round did not ask.
- [ ] Adapt `visibility.test.ts` `a pane the surface stops drawing turns hidden …`. Its "every further change re-arms the watch" stays true. Add an assertion there that no query starts while hidden.
- [ ] Commit: `Pane: a hidden pane stops polling and polls at once when shown again (#73)`.

### Task 8: The pane's own ages follow the shared rule (views)

- [ ] Tests (extend the existing view tests):
  - `coach.test.ts`, `an idle nudge's age reads whole minutes and moves only with the answer's clock`: a `coach` fixture with `nudge.fired_at_ms = T - 125_000` and a `summary` with `clock {now_ms: T, step_ms: 60000}`. Rendered at `now = T + 40_000` the card says `2m ago`; at `T + 50_000` the text is identical. With `fired_at_ms = T - 8_000`, an idle render says `<1m ago`, and a busy one (`step_ms: 1000`, turn running, `now = T`) says `8s ago`.
  - `views.test.ts`, `an idle background task's elapsed reads whole minutes`: the agents fixture with a task `started_at` of `T - 252_000`, idle clock at 60 000, shows `4m`. Busy shows `4:12`.
  - `overview.test.ts`, `a rate-limit countdown under a minute reads <1m while idle`: `usage.rateLimits[0].resetsAt = T + 30_000`, idle clock gives `resets in <1m`; busy gives `resets in 30s`.
  - Run: they fail (the views read the raw render `now` and print seconds).
- [ ] Implement: in `buildPane`, `renderView` gets `shownClock(model, now)` in place of `now` and passes `agesOf(model)` down where an age is formatted: `coach.tsx:529` `ageAgo`, `agents.tsx:112` `ageLong`, and `usageRows(usage, now, ages)` with `ageCountdown`. The tools view's running time and the header's turn elapsed run only while busy, so they keep seconds through `agesOf`, with no change in output. Pass `ages` anyway so one rule reads everywhere.
- [ ] Regenerate nothing: the pane fixtures come from the binary, which does not change. Run `npm test` in full (row identity between the TUI and the pane included).
- [ ] Commit: `Pane: ages the pane computes itself read whole minutes while idle (#73)`.

### Task 9: The harness counts bytes, renders and queries (`scripts/pane_e2e.py`)

- [ ] `Pane(..., git=False, bytes=False)`:
  - `git=True` makes `work/` a git repo with one committed file and one uncommitted edit, so `/diff` has something to show.
  - `bytes=True` starts `pipe-pane -O` into `self.dir/bytes.log` (`<epoch ms> <n>` per chunk, from a counter script written into `self.dir`) right after `_settle()`.
- [ ] `check_quiet(tree, binary, session, seconds=60)`:
  - Fixture A live, cells, Overview.
  - Wait `seconds` after the settle.
  - Read the steps: the distinct `summary.clock.now_ms` of the kept answers.
  - Allowed windows: `[step, step + IDLE_POLL_MS + 5 s]` (the poll after the step, plus a round).
  - FAIL on any byte outside a window, on more `Pane` renders (the debug-log pattern from Task 0) than steps + 1 (the probe), and on a broken log line. Print bytes, renders and queries.
  - If Task 0 found (b) false, run the `pane=False` control for the same time and compare the difference instead.
- [ ] `check_hidden(tree, binary, seconds=60)`:
  - `git=True`. Open the pane, settle, type `/diff`, wait 5 s, mark the `calls.log` length, wait `seconds`.
  - FAIL on any new `query` line (no turn ends without a model call).
  - Type `/diff` again and wait at most `IDLE_POLL_MS`. FAIL unless a `query round` line with every polled verb appears and the screen shows the pane (`│`).
  - Read the marker under `self.dir/home/.cctop/pane/` during the hidden wait: `open: true`, `visibility: hidden`, `heartbeatAt` under 30 s old at the end.
  - If Task 0 found `/diff` unusable, use the documented substitute.
- [ ] Wire both into `main()` (`what` choices `quiet`, `hidden`; `--seconds`), and update the module docstring and the `CLAUDE.md` `make check-pane` line.
- [ ] Run under `caffeinate -s -i`, one pane at a time: `python3 scripts/pane_e2e.py quiet --seconds 60` and `… hidden --seconds 60` against the branch build, and once against the base build (`--tree` of a base checkout made with `git worktree add` in the scratchpad, removed after). Record both readings in the commit body: on the base the hidden pane keeps polling (6 rounds a minute) and the quiet pane renders each poll; on the branch both are 0 or a step's worth.
- [ ] Commit: `Harness: count the pane's bytes, renders and queries while idle and while hidden (#73)`.

### Task 10: Docs

- [ ] `docs/verification/pane.md`, new item **63. A hidden pane rests; a closed one is closed** (#73):
  - Setup: iTerm2, a live session idle after a turn, `/cctop-pane` open. `/diff` for 2 minutes, then `/diff` again. Then `/cctop-pane close` for 2 minutes and `/cctop-pane` again. Activity Monitor filtered on `cctop`.
  - Expected:
    - While hidden, no `cctop` process starts (one after a turn ends, if you run one); `!cctop pane status` says the pane is open and hidden; `cctop split` refuses.
    - On the second `/diff` the pane shows current figures within a second or two.
    - While closed, no `cctop` process; `cctop pane status` says closed.
    - Reopened, it is current at once.
  - `Claude Code version:` and `Result: pending`, plus an "Automated reading" line with Task 9's figures.
- [ ] `docs/claude-code-panels.md` §5.4: add what Task 0 read (`$.ui.panes()` under `/diff`; the render on return) with the Claude Code version.
- [ ] `docs/hooks.md` or the plugin README, wherever the pane's polling is described (grep `every 2 s`, `10 s`, `usage`): the new cadence (stretched by slow rounds), hidden behaviour and the usage events.
- [ ] Commit: `Docs: the pane while hidden, its heartbeat and live check 63 (#73)`.

### Task 11: Full checks

- [ ] Under `caffeinate -s -i`: `cargo build --release`. Side by side with it: `npm run typecheck`, `claude plugin validate --strict ./plugin`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`. Then one after the other: `cargo test --workspace`, `npm test`, `CCTOP_WASM_TIMING=1 npm test` (timing only), `python3 scripts/pane_e2e.py check` (10 layouts), `… steady --seconds 80`, `… quiet`, `… hidden`.
- [ ] Optional, if time allows: `make check-pane` with the 2.1.332 build first on PATH, which proves the new hooks load there in a real pane.
- [ ] Remove every `cctop-e2e-*` folder these runs left, and the scratch worktree.

## How each "Done when" line is proven

| Done when | Proof |
|---|---|
| Tests: unchanged answers cause no render | `quiet.test.ts`: `needsRender: bookkeeping alone draws nothing`, `reduce: a round with nothing new is the same model`, `reduce: usage with the same figures changes only usageAt`, `session.measure … the same figures draw nothing`. `poller.test.ts`: `a round whose answers did not change dispatches nothing that draws`, `a single-verb poll (no round) skips an unchanged stdout`. |
| … a hidden pane starts no `cctop` process beyond the agreed slow poll | `hidden.test.ts`: `a pane hidden by /diff starts no cctop process while idle` (0 queries in 300 s), `a hidden pane runs one coach-and-summary round when a main turn ends` (exactly one), `a pane listed as not shown counts as hidden …` (0 in 120 s). Real pane: `pane_e2e.py hidden` (0 `query` lines in 60 s under `/diff`). |
| … showing it again refreshes within one interval | `hidden.test.ts`: `showing it again refreshes within one interval` (a full round starts on the first render, 0 ms after, then the timer resumes). Real pane: `pane_e2e.py hidden` (a full `query round` within `IDLE_POLL_MS` of the second `/diff`). |
| Test: the marker stays fresh while polling is paused | `hidden.test.ts`: `the marker stays fresh while polling is paused` (heartbeat ≤ 15 s old through 120 s hidden, against the 30 s of `src/pane.rs:60` and `src/split.rs:11`). Real pane: `pane_e2e.py hidden` reads the marker. |
| Local harness: over 60 s idle the pane writes 0 bytes, apart from a due clock step | `pane_e2e.py quiet --seconds 60`: bytes outside `[step, step + 10 s + 5 s]` must be 0; renders ≤ steps + 1. It runs without a login (the harness's empty config), locally only because CI has no `claude`. The base reading goes in the commit body for comparison. |
| Live check added as pending: pane hidden versus closed | `docs/verification/pane.md` item 63, `Result: pending`. Automation never marks it passed. |

Not in "Done when", still required by #66: `make check && npm test` green, `npm run typecheck` (2.1.332 contract included), validator, `pane_e2e.py check` 10/10 and `steady`. Also row identity: the TUI and the pane print the same ages, because the pane's own ages now follow the answer's clock (Task 8).

## Definition of done

- **Automated:** every test named above fails first for its stated reason, then passes. Task 11's commands are all green.
- **Live, observed by the agent:** `pane_e2e.py quiet` and `hidden` readings on the branch and on the base build, recorded in Task 9's commit body and in item 63's automated reading.
- **Only the maintainer:** Decisions 1 (no TS copy of `clock::FIELDS`), 4 (the slow poll is one `coach,summary` round per main turn end; none while idle or closed) and 7 (×4, capped at 60 s); live check 63 at a real terminal.

## Task 0 readings

Read 2026-12-21 on Claude Code 2.1.354 (the harness's), base build 3d474d2, fixture A live, cells, 140 columns.

- **(b) true.** Over 120 s idle, bytes written to the terminal after the first 15 s: 0 with the pane open (three clock steps fell in the run, at −59 s, +1 s and +61 s; the steps changed nothing drawn in cells), 145 bytes with the plugin loaded and no pane (one chunk at 17.5 s). So the byte check needs no control run.
- **The render line** of the debug log: `hooks module cctop@<scope> ui.render settled in <n>ms (…) key=cctop`, one per render of the pane (`<scope>` is `inline` under `--plugin-dir`). On the base, every idle poll draws twice: the round, then `queryAt` 250 ms later (24 lines a minute).
- **(c) `$.ui.panes()` under `/diff`:** the dock shows `cctop  Diff` as two tabs, and `panes()` answers `[{"id":"cctop","isShown":false,"isFocused":false,"isPlaced":true}]` for as long as the diff shows; `isShown: true` again within 3 s of the second `/diff`. So `hiddenBy: 'panes'` covers `/diff` too, read by the 10 s heartbeat.
- **(a) not proven in its strong form.** The second `/diff` brought a render 10 ms later, but the base's poll had invalidated 1.3 s before (during the diff), so a render with no pending invalidate was not observed. The design does not depend on it: the heartbeat's `panes()` read resumes the poller within 10 s, a render resumes it at once. Task 9's `hidden` check tells the two apart by the delay.
- **Harness trap:** `Pane._typed("/diff")` returns at once when `/diff` is already on screen (the first one is in the transcript), so the second `/diff` was never typed. Task 9 types it with `send-keys -l` directly.
- **Load on 2.1.332:** a module with `on('turn.step', async function* …)` (`yield* next(e)`) and `on('session.measure', …)` loads there (self-check line), and 2.1.332's `claude plugin validate --strict` accepts it.

Branch: (a) as designed, with the heartbeat's `panes()` as the second way back; (b) true, no control run.
