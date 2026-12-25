# `cctop serve`: One Resident Engine per Pane Instead of Polling: Implementation Plan (issue #76)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** An open pane gets its figures from one `cctop serve` process that it starts with `$.process.open` and talks to over that process's stdin and stdout. The process loads the session once, reads on as the files grow, and sends one JSON line only when an answer changed (plus a slow beat, so "stale" still means something). Every answer is what `cctop query <verb>` prints at the same moment. Closing the pane stops the process; reopening starts a fresh one. When `$.process.open` is missing, the binary has no `serve`, the engine never says hello or exits, or `CCTOP_PANE_ENGINE=off` is set, the pane polls exactly as today.

**Architecture:**
- **Rust.** `src/serve.rs` (new) holds the protocol (`Control`, `Want`), a pure `Schedule`, `Answers` (a `load::Kept` session plus what was last sent per verb) and `run`, the loop: a reader thread turns stdin lines into `Control`s over a channel, and the main thread waits on that channel with a timeout from the `Schedule`. Each computation is `Kept::state` → `query::take_advice` → `query::answer_round`, the same three calls `cctop query round` and `cctop mcp` make. So the answers equal `cctop query` by construction, and the tests prove it. `src/main.rs` adds `Command::Serve`. `src/query.rs` gets `answer_round`, shared with `QueryWhat::Round`. `src/load.rs` gets `Kept::transcript`.
- **Pane.** `plugin/hooks/engine.ts` (new) holds the line splitter, the message parser, the text of what the pane sends, and `createEngineLink`, which owns one child token and its read loop. `poller.ts` gets an engine mode. While the link serves, no `cctop query` process starts: the timer only judges stale, and `tick`, `pollNow`, `pause`, `resume`, `queryNow`, `reschedule` and `sync` become messages to the engine. Answers go through the same `applyRound` the polled round uses (factored out of `queryRound`). `pane.tsx` builds the `Children` facade (`childrenOf($)`, a cast, because 2.1.332 has no `$.process.open`), reads `CCTOP_PANE_ENGINE`, sends a lease every heartbeat, adds an observe-only `session.load` hook, and writes `feed` into the marker. `src/pane.rs` prints it in `cctop pane status`.
- **Harness.** `scripts/pane_e2e.py` accepts `serve` as the pane's first round, gets `--jobs`, and a new `engine` mode measures update latency and the engine's life (close, reopen, `/clear`, a forced kill, a hot reload).

**Tech Stack:** Rust (serde_json, libc, clap: existing dependencies), TypeScript (Node ≥ 22, `node --test`). No new dependency.

**Spec:** issue #76 (scope decided 2026-12-22: the pane only, over its own pipes, no socket; closing the pane stops the engine). Rules for every ticket: #66. It builds on #70 (`load::Kept`, `query round`), #72 (the clock), #73 (hidden pane, marker heartbeat, `HIDDEN_VERBS`, `SLOW_FACTOR`).

## Global Constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `9c3a17c61e4cf5f45792260193acefea8eb971c1`. Local commits only: no push, no PR, nothing posted to GitHub (the readings for the #76 comment go into `docs/serve.md` and the handback).
- Never start Claude Code with a login or a model call (no `claude -p`, no `BUN_BE_BUN`). Claude Code runs only through `scripts/pane_e2e.py`, never more than two panes at once (`--jobs 2`). Never touch `~/.claude` or `~/.cctop`: every test and spike sets `HOME` (and `CCTOP_HOME` where the binary reads it) to a temporary folder and removes it afterwards. Remove the harness's `cctop-e2e-*` folders you made (`ls -d "$TMPDIR"/cctop-e2e-*` before and after; delete only the new ones). Never kill a process you did not start: `pkill` is not used; kill by the pid you started or found under your own e2e folder's path.
- No local paths, session ids or email in commits. Each commit builds and passes `make check`. Commit subjects in prose (`Serve: …`, `Pane: …`, `Tests: …`, `Docs: …`, `Harness: …`), each ending with the session's two attribution lines. Never `git stash`: set work aside with a WIP commit.
- Run `make check`, `npm test`, the harness and every timing test one after the other, never side by side, all under `caffeinate -s -i`.
- Rustfmt reformats whole files: fold drift in files you touch into the commit.
- No version change: 0.12.0 / plugin 0.14.0 belong to the release commit. `TESTED_WITH` stays.
- The plugin runs on 2.1.332 and later: `npm run typecheck` compiles it against `tests/contract/claude-code-2.1.332.d.ts`, which has no `$.process.open`. It is read through our own type, with polling as the fallback.
- Read-only rule: the engine writes only to its stdout and stderr (and the lineage and baseline caches that `cctop query` already writes). It never writes the advisor file.

## What the base does (read for this plan)

- **The pane's poll** (`plugin/hooks/poller.ts`). `round()` (`:401`) runs `sync()`, reads `cctop query --help` once (`readVerbs`, `:241`), filters the wanted verbs (`:411`: supported, `IDLE_ONLY_VERBS` skipped while a turn runs, the overview only while shown, `only` for a subset), then runs `queryRound` (`:313`, one `cctop query round --verbs … --session <key> --surface pane [--max-turns N]` with `ROUND_TIMEOUT_MS` 20 s) or one process a verb. It dispatches `round`, `round.timed`, `tick`, reschedules, judges stale and writes the marker. `unchanged()` (`:225`) drops an answer whose text equals the last applied one, so an unchanged answer builds no model (#73). The cadence is `pollInterval` (`:93`): 2 s busy, 10 s otherwise, at least `SLOW_FACTOR` (4) × the last round, at most 60 s. Stale is `staleAfter` = max(30 s, 3 × interval). The key is the transcript path when `$.session.info()` gave one, else the id (`queryKey`, `:257`). `sync()` (`:378`) follows `/clear` by re-reading `$.session.id()`.
- **The pane's lifecycle** (`plugin/hooks/pane.tsx`). `openPane` (`:1584`) starts the poller, heartbeat (`HEARTBEAT_MS` 10 s, `:74`), clock and usage reads. `paneClosed` (`:1627`) stops them. `markHidden`/`unhide` (`:229`, `:259`) pause and resume the poller. The heartbeat (`:272`) writes the marker even while hidden. `turnEndedHidden` (`:976`) runs one `tick(HIDDEN_VERBS)` (`coach`, `summary`) at a main turn's end while hidden. `followSession` (`:1461`) runs `sync()` on each `turn.start`. `register` (`:1798`) resets all module state, which is what a reload does in the tests (`tests/pane/quiet.test.ts:236`). `pollerEngine($)` (`:1330`) is the facade the validator allows. Newer API is read through a cast (`readCellPixels`, `:608`). There is no `session.load` hook yet. `$.clock.sleep` is not used anywhere in `plugin/hooks`.
- **The API** (d.ts of 2.1.355, `plugin/.claude/types/claude-code.d.ts:5185` and `ProcessChildren` at `:12819`). `$.process.open({argv, cwd?, env?})` → `{token, pid?}`. `send({token, text})` writes up to 4 MiB and is raised as `process.spawn` (other mods see it). `read({token})` → `{stream, text}` | `{stream, base64}` | `{exit: {code, signal}}`, in pieces, not lines. `end` closes stdin. `close` ends the token and the child's tree. "An unload, a reload, a lost worker and the session's exit end it." At a hot reload `every` stops (`:4987`). `session.load` exists in 2.1.332 and 2.1.355. `next(e)` resolves `{id}` or `{skip}`. A failing guard is skipped and the swap runs (`:6893`).
- **One state** (`src/load.rs`). `Kept::state(&Target)` (`:368`) resolves the target, reads on (`Session::read_on`) or reopens, and returns `Session::state()`, a clone of what the transcript said, completed with agents, team, spools, prefix scan, status line, account facts and baseline (`complete`, `:277`). `cctop mcp` holds one `Kept` (`src/mcp.rs:62`), and `tests/mcp_kept.rs` proves a kept session answers what a fresh query prints while the session grows. `complete` runs `git rev-parse` once (the prefix scan). That is one process per computation, as each `cctop query` has today.
- **The round** (`src/main.rs:759`, `src/query.rs:863`). `load_state_lines` → `take_advice` → `query::round(verbs, |v| { if v == "overview" { state.refresh_lineage() } answer(&state, v, max_turns) })` → `{schema: 1, answers, errors}`, compact. `query::VERBS` (`:819`) lists the 14 verbs. `main()` sets `SIGPIPE` to `SIG_DFL` (`:351`), so a write to a closed pipe kills the process. A write error is handled too, in case a parent left the signal ignored.
- **The advisor file** (`src/advisor/mod.rs`). The TUI attaches as the single writer and takes `<session>.advisor.lock` (`take_lock`, `:1603`). `Engine::for_state` (`:875`, used by `take_advice`) attaches as a reader and only evaluates. No query path calls `save` except a snooze (`:1484`), which writes only while no live lock exists. So a reader that never snoozes never writes the file.
- **The tests' fake** (`tests/pane/harness.ts`). `fakeEngine` scripts `process.run` by argv (`:513`) and has no `open`. `fakeOn` dispatches hooks. A reload is `register(fakeOn($).on, {})` again.
- **The harness** (`scripts/pane_e2e.py`). A stand-in `cctop` on PATH replaces any `--session` value with the fixture copy and `exec`s the real binary (`:230`), so `cctop serve` runs under the same pid. `__enter__` waits for `^query (round|events)` in `calls.log` (`:301`). `check` runs four layouts at once (`ThreadPoolExecutor(4)`, `:1034`). `__exit__` kills the tmux server.

## Decisions (Proposed; the maintainer may object)

1. **The engine is built on `load::Kept`, not on `attach.rs`'s TUI hooks.** The ticket names `attach.rs`, but its acceptance line is "equals `cctop query` for the same point in time". `Kept` is the reader that `cctop mcp` already keeps, and #70 proved it equals a fresh load. `attach.rs`'s hooks build the TUI's state (git numstat, process sampling, OTLP), which `cctop query` does not show. Each computation costs only what is new, plus `complete()`.
2. **When it computes.** Visible: every `BUSY_MS` 2 s while the pane says busy, every `IDLE_MS` 10 s otherwise (today's poll rates). Also as soon as the transcript grew (a `stat` every `WATCH_MS` 250 ms), on a `poll` message, and on a `want` that changed. Two computations are at least `max(MIN_GAP_MS 1 s, SLOW_FACTOR 4 × the last one's duration)` apart, at most 60 s, the same rule as #73. Hidden (`shown: false`): it never computes on its own. It answers only a `poll`, which the pane sends at a main turn's end with `HIDDEN_VERBS`, the agreed slow rate of #73.
3. **What it sends.** A line when any wanted verb's answer text differs from what it last sent, or when an error appeared or cleared. Otherwise a beat (a `round` with no answers) when nothing was sent for `BEAT_MS` 10 s while visible, and always in answer to a `poll`. The pane treats every `round` as its tick, so stale (30 s) still means "the engine is not answering".
4. **The protocol** (all lines ASCII JSON: anything above 0x7F is escaped, so a piece can never split a character). Engine → pane: `{"kind":"hello","schema":1,"version":"…","verbs":[…]}` at once, before any load. Then `{"kind":"round","seq":n,"ms":t,"answers":{verb: answer, … changed only},"errors":{verb: text},"answered":[verbs that answered]}`, or `{"kind":"failed","seq":n,"ms":t,"error":"…"}` when the session cannot be loaded (it keeps trying at its cadence). Pane → engine: `{"want":{"verbs":[…],"maxTurns":n|null,"busy":b,"shown":s}}` when any of these changed; `{"poll":{"verbs":[…]|null,"fresh":b}}` (`fresh` forgets what was sent for those verbs, so they come in full); `{"lease":true}` every heartbeat. These are verbs, numbers and booleans only: no session text reaches what other mods can see. The session key goes on argv, as it does for `cctop query` today.
5. **When it exits.** It exits on stdin EOF or a read error, on a write error to stdout (or `SIGPIPE`), when its parent pid changes (checked at every wake, at least every 250 ms; this covers a force-killed Claude Code whose pipe a grandchild still holds), and when no input line came for `LEASE_MS` 60 s (six missed heartbeats; this covers a reload whose old copy's timers stopped while the host kept the child). Exit code 0 in each case. Its reason goes to stderr in one line.
6. **Fallback.** The pane polls as today when `$.process.open` is not a function (2.1.332 to 2.1.336), when `CCTOP_PANE_ENGINE=off`, when the child exits or the read rejects before hello (a binary without `serve` exits 2 at once), or when no hello comes within `HELLO_TIMEOUT_MS` 10 s. If the engine exits after hello, the pane polls for the rest of this open and logs one line. The next open tries the engine again. No retry loop runs inside one open.
7. **The engine never writes the advisor file and takes no lock.** It is a reader like every `cctop query` (`Engine::for_state`). Snoozes stay `cctop query coach --snooze` processes, which already queue for the TUI writer. After a snooze answer the pane sends `poll` with `fresh` for `coach`. "One writer" therefore stays the TUI's lock, unchanged.
8. **No `$.clock.sleep`.** The ticket saw one never resolve after a reload. The link uses `$.clock.after` (the hello timeout) and `every` (the existing heartbeat) only. Task 0 records whether `sleep` misbehaves; nothing relies on it.
9. **The marker carries `feed`**: `{"kind":"engine"}` or `{"kind":"poll","why":"off"|"no process.open"|"no serve"|"no hello"|"exited"}`. `cctop pane status` prints it. A person doing the live check can then see which path runs.
10. **`cctop query` from the shell is untouched** (scope decision). The browser page of #83 keeps its own process. #33's shell criterion is measured after #70, not here.

## Riskiest assumption: test it first (Task 0)

1. **`$.process.open` works from this plugin in the real Claude Code.** That means four things. `claude plugin validate --strict` accepts the call through a cast. Pieces arrive while the child keeps running, not only at its exit. `close` ends the child. A session exit and a hot reload end it too. If pieces are held back until exit, the whole design fails. If a reload leaves the child alive, Decision 5's lease is what saves it.
2. **A kept session recomputes fast enough on an 80 MB transcript** for "an update within 2 s". `cctop mcp` already keeps a session, so it can be timed without new code.

## File Structure

| File | Change |
|---|---|
| `src/serve.rs` | new: `Control`, `Want`, `parse_control`, `write_line`, `Schedule`, `Answers`, `Round`, `run`, constants; unit tests |
| `src/lib.rs` | `pub mod serve;` |
| `src/query.rs` | `pub fn answer_round(state: &mut State, verbs: &[String], max_turns: usize) -> Value` |
| `src/main.rs` | `Command::Serve(ServeArgs)`, `fn serve(a: ServeArgs)`; `QueryWhat::Round` calls `answer_round` |
| `src/load.rs` | `impl Kept { pub fn transcript(&self) -> Option<&Path> }` (and `Session::transcript`) |
| `src/pane.rs` | `feed_check(inputs) -> Option<Check>` and its test |
| `tests/serve.rs` | new: the real binary end to end |
| `plugin/hooks/engine.ts` | new: `Children`, `Piece`, `EngineMessage`, `Want`, `createLines`, `parseEngineLine`, `wantText`, `pollText`, `LEASE_TEXT`, `serveArgv`, `HELLO_TIMEOUT_MS`, `createEngineLink` |
| `plugin/hooks/poller.ts` | `PollerEngine.children?`, `clock.after`; `wantedVerbs`, `applyRound`; engine mode in every method; `lease()`, `feed()` |
| `plugin/hooks/model.ts` | `Feed` type, `feed` in `Model` (`'books'`), action `{type: 'feed', feed}` |
| `plugin/hooks/pane.tsx` | `childrenOf($)`, `readEngineEnv($)`, the lease in `heartbeat`, the `session.load` hook, `followSession(id?)`, `fresh` poll after a snooze, `feed` in `writeMarker` (poller.ts) |
| `tests/pane/harness.ts` | `FakeEngineOptions.children`, `FakeChild`, `fakeEngine().children` |
| `tests/pane/engine.test.ts` | new: splitter, parser, texts, link |
| `tests/pane/engine-pane.test.ts` | new: the pane over a fake engine |
| `scripts/pane_e2e.py` | `--jobs`, `serve` as the first round, mode `engine` |
| `docs/serve.md` | new: protocol, life, fallback, measured figures |
| `docs/query.md`, `plugin/README.md`, `README.md`, `CLAUDE.md` | one paragraph each where the pane's polling is described |
| `docs/verification/pane.md` | live check 68, `Result: pending`, with the automated reading |

## Tasks

### Task 0: Spike the two assumptions (no commit)

- [ ] **0a, `$.process.open` in the real pane.** Make `/private/tmp/claude-501/s/485541441570/scratchpad/spike-open/` with `plugin/.claude-plugin/plugin.json` (name `cctop`, version `0.0.0-spike`), `plugin/hooks/hooks.json` (`{"modules":["./pane.tsx"]}`) and `plugin/hooks/pane.tsx`. On `session.start`, after `next(e)`, the module logs `cctop: spike self-check ok` (the harness waits for `self-check`). It then reads `$.process` through `as unknown as { open?: Function; … }`, and if `open` is a function it opens `['/bin/sh', '-c', 'echo ready; while IFS= read -r l; do echo "got:$l"; done; echo eof >&2', 'spike-<random>']`. It sends `ping\n` and runs a read loop that logs `spike piece <JSON>` for every piece, the exit included. Copy `fixtures/session-b.jsonl` into `spike-open/fixtures/`. Run `claude plugin validate --strict spike-open/plugin` and note the result.
- [ ] Drive it with a scratch script that imports `scripts/pane_e2e.py` (`importlib`, `python3 -I`) and uses `Pane(tree=spike-open, binary=target/release/cctop, pane=False)`. In the debug log, expect `spike piece {"stream":"stdout","text":"ready\n"}` and `got:ping` while the child still runs (`ps -o pid,command | grep spike-<random>` lists it). Then append a comment to `<e2e dir>/plugin/hooks/pane.tsx` and watch for a second load line, which means a hot reload. Note whether the first `sh` is gone within 5 s, and whether a `$.clock.sleep(100)` placed after the reload resolves (Decision 8). Then leave the `with` block (tmux `kill-server`) and check `ps` for `spike-<random>` again after 5 s. Last, a run where `kill -9` hits the `claude` pid (found by `pgrep -f "<e2e dir>/run.sh"`'s child, under this run's own folder only).
- [ ] **Pass:** pieces arrive before the exit; close, reload (if the reload happens) and exit leave no `spike-…` process; the validator passes. **Otherwise:** stop and record. If pieces wait for the exit, the ticket needs another transport (the maintainer decides). If a reload leaves the child, Decision 5's lease stays mandatory and the live check says so.
- [ ] **0b, the cost of a kept recomputation.** `for i in $(seq 50); do cat fixtures/session-b.jsonl; done > $SCRATCH/big.jsonl` (≈ 83 MB). In a temp `HOME`, run `cctop mcp` and send `initialize` followed by 6 × `tools/call cctop_summary {"session": "<big.jsonl>"}`. Time each answer (Python, `time.monotonic`) and read the process's CPU (`ps -o time=`) after the first and after the last call. **Pass:** each later call takes ≤ 500 ms of wall time. **Otherwise:** profile `Session::state` (the `told.clone()` and `complete`), and raise `MIN_GAP_MS` or split the clone before Task 3. Then the 2-s line is at risk; say so on the handback.
- [ ] Note every figure under "Task 0 readings" at the end of this file. Delete `spike-open`, `big.jsonl` (keep it until Task 12 if wanted) and the e2e folders this task made.

### Task 1: `query::answer_round` (`src/query.rs`, `src/main.rs`)

```rust
/// Several verbs over one state, as `cctop query round` prints them: the
/// lineage is read once, before the overview.
pub fn answer_round(state: &mut State, verbs: &[String], max_turns: usize) -> Value
```

- [ ] Test `query::tests::answer_round_reads_the_lineage_only_for_the_overview`. On fixture B's state: `answer_round(&mut s, &["summary".into()], 50)` leaves `s.ancestors_usd` untouched (`None`), and with `"overview"` it is `Some(_)` after the call, for a fixture with a parent (use the lineage fixture the `lineage` tests use; if none exists, assert through `State::lineage_due()` turning `None`). Also assert that `answer_round(…)["answers"]["summary"] == answer(&s, "summary", 50).unwrap()`. It fails to compile first.
- [ ] Implement it (the closure from `main.rs:760` moves here). `QueryWhat::Round` calls it. `tests/query_round.rs` stays green unchanged, and that is the proof the refactor kept the bytes.
- [ ] Commit `Query: the round's verbs over one state are one function, for the engine to share (#76)`.

### Task 2: Protocol, ASCII lines, schedule (`src/serve.rs`, pure)

```rust
pub const WATCH_MS: u64 = 250;
pub const BUSY_MS: u64 = 2_000;
pub const IDLE_MS: u64 = 10_000;
pub const MIN_GAP_MS: u64 = 1_000;
pub const SLOW_FACTOR: u32 = 4;
pub const MAX_GAP_MS: u64 = 60_000;
pub const BEAT_MS: u64 = 10_000;
pub const LEASE_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Want { pub verbs: Vec<String>, #[serde(rename = "maxTurns")] pub max_turns: Option<usize>, pub busy: bool, pub shown: bool }

#[derive(Debug, Clone, PartialEq)]
pub enum Control { Want(Want), Poll { verbs: Option<Vec<String>>, fresh: bool }, Lease, Closed }

/// One stdin line; unknown keys beside a known one are ignored (a newer pane).
pub fn parse_control(line: &str) -> Result<Control, String>

/// `value` as one line of ASCII JSON (every char above 0x7F as \uXXXX, surrogate
/// pairs above the BMP), then `\n` and a flush.
pub fn write_line<W: std::io::Write>(out: &mut W, value: &serde_json::Value) -> std::io::Result<()>

/// When to compute, on a clock the caller passes (Duration since start).
pub struct Schedule { /* busy, shown, last_start, last_took, last_sent */ }
impl Schedule {
    pub fn new() -> Schedule;                          // idle, shown, nothing computed
    pub fn set(&mut self, busy: bool, shown: bool);
    pub fn gap(&self) -> Duration;                     // max(MIN_GAP, SLOW_FACTOR × last_took), ≤ MAX_GAP
    /// Due now: visible and (the cadence ran out, or `grew` and the gap passed).
    pub fn due(&self, now: Duration, grew: bool) -> bool;
    pub fn computed(&mut self, started: Duration, took: Duration);
    pub fn sent(&mut self, at: Duration);
    pub fn beat_due(&self, now: Duration) -> bool;     // visible, ≥ BEAT_MS since the last line
    /// How long the loop may wait: never past WATCH_MS (the transcript and parent checks).
    pub fn wait(&self, now: Duration) -> Duration;
}
```

The cadence is `max(BUSY_MS or IDLE_MS, gap())`, capped at `MAX_GAP_MS`, counted from the last start. The first computation is due as soon as a `Want` arrived.

- [ ] Tests (each fails to compile first, then on a wrong constant):
  - `control_lines_parse`: `{"want":{"verbs":["summary"],"maxTurns":40,"busy":true,"shown":false}}` → `Want{…}`; `{"poll":{"verbs":null,"fresh":false}}` → `Poll{verbs: None, fresh: false}`; `{"poll":{"verbs":["coach"],"fresh":true}}`; `{"lease":true}` → `Lease`; `{"want":{…},"later":1}` still parses; `"x"`, `{}`, `{"want":1}` → `Err`.
  - `lines_are_ascii_and_read_back_the_same`: a value holding `"é · 😀 \u{7f}"` and a nested map is written. The bytes are all `< 0x80`, there is exactly one `\n`, at the end, and `serde_json::from_slice` gives the value back.
  - `idle_and_busy_cadences`: after `computed(0 s, 50 ms)`, idle is not due at 9.9 s and is due at 10 s; after `set(true, true)` it is due at 2 s.
  - `a_grown_transcript_waits_for_the_gap`: after `computed(0, 50 ms)`, `due(0.5 s, true) == false` and `due(1.0 s, true) == true`.
  - `a_slow_computation_stretches_the_gap_to_at_most_a_minute`: `took = 3 s` → `gap() == 12 s`; `took = 20 s` → `gap() == 60 s`; busy is then not due at 2 s.
  - `hidden_never_computes_on_its_own`: `set(false, false)`: `due(t, grew)` is false for any `t` up to 10 min, and `beat_due` too.
  - `a_beat_after_ten_quiet_seconds`: `sent(0)`; `beat_due(9.9 s) == false`, `beat_due(10 s) == true`.
  - `the_loop_never_sleeps_past_the_watch`: `wait(now) <= 250 ms` in every case above.
- [ ] Implement. Commit `Serve: the protocol, ASCII lines and when to compute (#76)`.

### Task 3: `Answers`, only what changed (`src/serve.rs`, `src/load.rs`)

```rust
pub struct Round { pub answers: serde_json::Map<String, Value>, pub errors: serde_json::Map<String, Value>, pub answered: Vec<String> }
impl Round { pub fn is_news(&self) -> bool; pub fn to_message(&self, seq: u64, ms: u64) -> Value }

pub struct Answers { kept: crate::load::Kept, target: crate::load::Target, sent: HashMap<String, String> }
impl Answers {
    pub fn new(target: Target) -> Answers;
    /// The state now and every verb in `verbs`; only answers whose compact text
    /// differs from the last one sent for that verb go in `answers`. `Err` when
    /// the session cannot be loaded. A panic in the load is caught and is an `Err`.
    pub fn round(&mut self, verbs: &[String], max_turns: usize) -> Result<Round, String>;
    /// Forget what was sent for `verbs` (all when `None`): they come in full next time.
    pub fn forget(&mut self, verbs: Option<&[String]>);
    /// Verbs no longer wanted are forgotten, so wanting them again sends them.
    pub fn keep_only(&mut self, verbs: &[String]);
    pub fn transcript(&self) -> Option<&Path>;
}
```

`round` = `kept.state(&target)` → `query::take_advice` → `query::answer_round` → split `answers`/`errors`. An error that is present now and was absent at the last round is news, and so is one that went away (the engine keeps the last error set).

- [ ] Tests (`serve::tests`, fixture paths through `Target { session: Some(<fixture>), .. }`, `HOME` not read for a fixture):
  - `the_first_round_sends_every_verb_and_the_next_none`: fixture B, all 14 `query::VERBS`. Round 1 holds 14 answers and `answered.len() == 14`. Round 2 holds 0 answers, `answered.len() == 14` and `!is_news()`.
  - `a_new_max_turns_sends_the_overview_alone`: after a round at 50, a round at 10 changes `answers` to the overview only (fixture B has more than 10 turns).
  - `forget_and_keep_only_resend`: `forget(Some(&["coach"]))` → the next round has exactly `coach`; `keep_only(&["summary"])`, then a round with `summary, coach` → exactly `coach`.
  - `an_unknown_verb_is_an_error_not_a_panic`: `round(&["nope"], 50)` gives `errors["nope"]`, it is news once, and the same again is not news.
  - `a_missing_session_is_an_err`: `Target{session: Some("00000000-not-there")}` with `HOME` at an empty temp dir → `Err(text)` mentioning the key.
  - `load::tests::kept_names_its_transcript`: `Kept::transcript()` is `None` before the first `state`, and the fixture path after it.
- [ ] Implement. Commit `Serve: a kept session answers only the verbs that changed (#76)`.

### Task 4: The loop and `cctop serve` (`src/serve.rs::run`, `src/main.rs`)

```rust
pub enum Exit { StdinClosed, StdoutBroken, Orphaned, LeaseExpired }

/// Writes hello at once, then answers until one of `Exit`'s reasons.
pub fn run<W: std::io::Write>(target: Target, input: impl std::io::BufRead + Send + 'static, out: W) -> Exit
```

`main.rs`: `Serve(ServeArgs)`, where `ServeArgs { #[arg(long, required = true)] session: String, #[arg(long, value_parser = ["query", "pane"])] surface: Option<String> }`. The about line: "Answer the query verbs for one session over stdin and stdout, sending only what changed (the pane's engine)." It calls `set_reader_surface`, runs `run`, writes `cctop serve: <reason>` to stderr and exits 0.

The loop: a thread reads `input.lines()`, sends `Control`s (an unparsable line goes to stderr as `cctop serve: ignored a line of <n> bytes`, never its text) and `Closed` at EOF or error. The main thread `recv_timeout(schedule.wait(now))`. At each wake it checks `libc::getppid()` against the one read at start, the lease (`last input` ≥ `LEASE_MS`), and whether the transcript's `(len, mtime)` changed. It then computes when `schedule.due(…)`, on a `Poll` (even hidden; only its verbs, after `forget` when `fresh`) or on a changed `Want`. It writes when `is_news()`, for a `Poll`, or when `beat_due`. A write error ends it with `StdoutBroken`.

- [ ] Integration tests in `tests/serve.rs`. Each test spawns `env!("CARGO_BIN_EXE_cctop") serve --session <fixture> --surface pane` with `HOME` at a temp dir (removed in `Drop`), `CCTOP_HOME` unset, and `CCTOP_FAKE_NOW` from `<fixture>.now` when present. A helper `Serve { child, stdin, lines: Receiver<String> }` reads stdout on a thread. All fail first: there is no `serve` command.
  - `hello_comes_first_before_any_load`: the first line within 2 s parses as `kind == "hello"`, `schema == 1`, and `verbs == query::VERBS`, with an unresolvable `--session 00000000-not-there`. After a `want`, the next line is `kind == "failed"` with `error` naming the key, and the process is still running 1 s later.
  - `every_line_is_ascii_json`: fixture T (the largest), want all 14 verbs. Every byte of the first two lines is `< 0x80` and each line parses.
  - `exits_when_stdin_closes`: after hello, drop `stdin`. `wait` returns within 5 s with success, and stderr names `stdin closed`.
  - `exits_when_stdout_breaks`: after hello, drop the stdout reader (close the pipe), then send `{"poll":{"verbs":null,"fresh":true}}` and keep stdin open. The process ends within 5 s, either successfully or by `SIGPIPE` (`ExitStatusExt::signal() == Some(13)`).
  - `exits_when_its_parent_dies`: `sh -c '"$1" serve --session "$2" & echo $!' sh <bin> <fixture B>` with the test holding the stdin pipe open. It reads the pid line, `sh` exits at once, and `libc::kill(pid, 0)` fails within 5 s. The test kills that pid in a guard if it is still alive at the end (it started it).
  - `answers_a_poll_and_sends_nothing_unchanged`: fixture B ended (clock still), `want` all verbs with busy true. The first `round` has 14 answers. No line arrives in the next 3 s (busy computations happen, nothing changed, beat at 10 s). A `poll` with `fresh:false` answers within 2 s with `answers == {}` and `answered.len() == 14`.
  - `an_appended_line_is_sent_within_two_seconds`: a copy of `fixtures/session-b.jsonl` cut at line 700. Want summary, idle. After the first round, append lines 701–760 in one write. A `round` whose `summary` changed arrives within 2 s, measured from the write. It is repeated 3 times (60 lines each), each within 2 s.
  - `hidden_sends_nothing_but_polls`: want with `shown:false`. Append lines: nothing arrives in 3 s. `poll` with `["coach","summary"]` answers those two only.
  - `never_writes_the_advisor_file`: a live home as in `tests/mcp_kept.rs` (the registry names this test's pid, a fresh baseline). Run 3 polls. Afterwards `$HOME/.cctop` holds no `*.advisor.json`, `*.advisor.lock` or `*.advisor.tmp` (list the directory recursively and assert by suffix).
  - `the_lease_ends_a_silent_engine` (not ignored; it runs in seconds): run it with `CCTOP_SERVE_LEASE_MS=1500`, the one test knob, read in `run` only when `cfg!(debug_assertions)`, so a release build ignores it. No input after the first want → exits within 4 s, stderr `lease expired`. A second run sends `{"lease":true}` every 500 ms for 4 s and the process is still alive.
- [ ] Implement. Commit `Serve: cctop serve answers over its own pipes and exits with them (#76)`.

### Task 5: Equal to `cctop query` (`tests/serve.rs`)

- [ ] `every_verb_answers_what_cctop_query_prints_on_every_fixture`: for every `fixtures/*.jsonl`, sorted (at least 10, as `query_round.rs` asserts). Send `want` with all 14 verbs and `maxTurns: null`, and take the first `round`. For each verb, `answers[verb]` == the parsed stdout of `cctop query <verb> --session <fixture>` with the same `HOME` and `CCTOP_FAKE_NOW` (`query_round.rs`'s `Home::json`). Then a second engine with `maxTurns: 12`: `answers["overview"] ==` `query overview --max-turns 12`. Errors must be empty. It must fail before Task 4 (no command). Prove it bites by changing `answer_round`'s lineage call to run after the overview (the overview of the fixture with a parent then differs); revert.
- [ ] `a_growing_live_session_answers_what_a_fresh_query_prints`: reuse `tests/mcp_kept.rs`'s `Live` set-up (copy the helper; the test files do not share code). Step through the same growth: transcript lines, a subagent file, a hook-spool line, the status-line sample, the context spool. After each step send `poll` (`fresh: false`) and fold the `round`'s `answers` into a held map. The held map must equal `cctop query round --verbs <all 14>`'s `answers` at the same `CCTOP_FAKE_NOW`, step for step.
- [ ] Commit `Tests: the engine answers what cctop query prints, fixture by fixture and while a session grows (#76)`.

### Task 6: The pane's pure engine pieces (`plugin/hooks/engine.ts`)

```ts
export type Piece = { stream: 'stdout' | 'stderr'; text: string } | { stream: 'stdout' | 'stderr'; base64: string } | { exit: { code: number | null; signal: string | null } };
export type Children = {
  open(request: { argv: readonly string[] }): Promise<{ token: unknown }>;
  send(args: { token: unknown; text: string }): Promise<void>;
  read(args: { token: unknown }): Promise<Piece>;
  close(args: { token: unknown }): Promise<void>;
};
export type Want = { verbs: readonly QueryVerb[]; maxTurns: number | null; busy: boolean; shown: boolean };
export type EngineMessage =
  | { kind: 'hello'; version: string; verbs: string[] }
  | { kind: 'round'; seq: number; ms: number; answers: QueryData; errors: Partial<Record<QueryVerb, string>>; answered: QueryVerb[] }
  | { kind: 'failed'; seq: number; ms: number; error: string };
export const HELLO_TIMEOUT_MS = 10_000;
export const LEASE_TEXT = '{"lease":true}\n';
export function serveArgv(key: string): string[];          // ['cctop','serve','--session',key,'--surface','pane']
export function createLines(): { push(text: string): string[] };
export function parseEngineLine(line: string): EngineMessage | null;
export function wantText(want: Want): string;               // fixed key order, '\n'-ended
export function pollText(verbs: readonly QueryVerb[] | null, fresh: boolean): string;
```

`createLines` keeps the unfinished tail as an array of pieces and joins it only when a newline arrives, so a 200 kB line in 4 kB pieces costs one join, not 50. `parseEngineLine` returns `null` for a non-object, an unknown `kind`, or a `round` without `answers`. It drops answer keys that are not `QueryVerb`s.

- [ ] `tests/pane/engine.test.ts` (fails first: no module):
  - `a piece that ends mid-line waits for the rest`: `push('{"kind":"he')` → `[]`; `push('llo"}\n{"a')` → `['{"kind":"hello"}']`; `push('":1}\n')` → `['{"a":1}']`.
  - `two lines in one piece, and an empty line, come out apart`: `push('a\n\nb\n')` → `['a', 'b']`.
  - `a long line in many pieces is joined once`: 50,000 pieces of 4 chars and a final `\n` give one line of 200,000 chars. Wrap `Array.prototype.join` in a counter and expect it called at most 2 times.
  - `the parser keeps the known kinds and verbs`: hello, round and failed parse. `{"kind":"other"}`, `[]`, `"x"`, malformed JSON → `null`. A round's `answers.nope` is dropped.
  - `what the pane sends is verbs, numbers and booleans only`: for 200 random wants (verbs drawn from `QUERY_VERBS`, `maxTurns` from null and 1–200, both booleans), `wantText` matches `^\{"want":\{"verbs":\[("[a-z]+"(,"[a-z]+")*)?\],"maxTurns":(null|\d+),"busy":(true|false),"shown":(true|false)\}\}\n$`. `pollText` matches `^\{"poll":\{"verbs":(null|\[…\]),"fresh":(true|false)\}\}\n$`. `LEASE_TEXT` is exact.
- [ ] Implement. Commit `Pane: the engine's lines, messages and requests, pure (#76)`.

### Task 7: The fake engine's children (`tests/pane/harness.ts`)

```ts
export type FakeChild = {
  argv: string[]; sent: string[]; closed: boolean;
  out(text: string): void; err(text: string): void; exit(code: number | null, signal?: string | null): void;
};
// FakeEngineOptions: children?: (argv: string[]) => 'accept' | Error
// FakeExtras: children: { opened: FakeChild[] } | undefined
```

Without `children` in the options, `$.process` has no `open` (today's fake, and 2.1.332). With it, `open` creates a `FakeChild` (or rejects with the `Error`). `read` resolves the next queued piece (one per `out`/`err`/`exit` call) and rejects after `close`. `register` called again (a reload) does not close children itself: a test helper `hostReload($)` marks every open child closed and queues its exit, as the host does ("a reload … ends it").

- [ ] `tests/pane/harness.test.tsx` gains `fake children: pieces in order, read waits, close ends reads`: open, `out('a')`, `err('b')`, `exit(0)` → three reads in that order; a read before any piece resolves after `out`; after `close`, a read rejects.
- [ ] Commit `Tests: the fake engine can hold a child open (#76)`.

### Task 8: The link and the poller's engine mode (`engine.ts`, `poller.ts`, `model.ts`)

```ts
// engine.ts
export type LinkEvents = { message(m: EngineMessage): void; down(why: 'no serve' | 'no hello' | 'exited', detail: string): void };
export type EngineLink = {
  start(key: string): void; stop(): Promise<void>; send(text: string): void;
  state(): 'off' | 'starting' | 'serving'; key(): string | null;
};
export function createEngineLink(children: Children, clock: { after(ms: number, fn: () => void): Timer }, log: (text: string) => void, events: LinkEvents): EngineLink;

// model.ts
export type Feed = { kind: 'engine' } | { kind: 'poll'; why: 'off' | 'no process.open' | 'no serve' | 'no hello' | 'exited' };
// Model.feed: Feed (initial { kind: 'poll', why: 'no process.open' }), MODEL_KEYS.feed = 'books'; Action { type: 'feed'; feed: Feed }

// poller.ts
export type PollerEngine = { …; clock: Pick<EngineInterface['clock'], 'now' | 'every' | 'after'>; children?: Children; engineOff?: () => boolean };
export function wantedVerbs(model: Model, only?: readonly QueryVerb[]): QueryVerb[];   // the filter of round(), moved out
// Poller gains: lease(): void; fresh(verbs: readonly QueryVerb[]): void
```

The link: `start` opens `serveArgv(key)`, sends nothing itself, and arms the hello timeout. The read loop runs `for (;;) { const piece = await children.read({token}); … }` and returns as soon as the token is not the current one. stdout goes to `createLines` → `parseEngineLine` → `events.message`. stderr keeps its last 2 KiB. An exit before hello is `down('no serve', 'exit <code>: <stderr tail>')`, after hello `down('exited', …)`. A rejected `read` or `open` counts the same way. `send` chains on one promise (in order, never awaited by a hook) and logs a failure once. `stop` clears the token first, then `close`s. A late piece of an old token is dropped.

Engine mode in the poller (only when `children` is present, `engineOff()` is false and no engine failed in this open):
- `start()` → `feed` engine (optimistic), `link.start(queryKey(id))`, `send(wantText(want()))`. The timer judges stale only (`updateStale`), and no `process.run` starts. `want()` = `{verbs: wantedVerbs(model), maxTurns: bodyColumns ? maxTurnsFor(...) : null, busy: turn state busy, shown: !paused}`. A want is sent only when its text differs from the last one sent.
- `message`: `hello` → `dispatch({type: 'verbs', verbs: hello.verbs ∩ QUERY_VERBS, isRoundSupported: true})`. `round` → `applyRound(verbs = msg.answered ∪ keys(msg.errors), answers, errors, seq)`, the body factored out of `queryRound` (the same `unchanged`, `failed`, `applied` logic). Then `round.timed` with `msg.ms`, `tick` with `ok = answered.length > 0`, `updateStale`, `writeMarker`, and the `queryNow` waiters resolve. `failed` is handled as `queryRound`'s catch does.
- `down(why)` → log `cctop: engine unavailable (<why>: <detail>), polling` once per open, `feed` poll/why, mark failed for this open, `reschedule()` with the normal timer, `tick()` now.
- `stop()` → `link.stop()` (closing the pane stops the engine) and resets "failed for this open".
- `pause()`/`resume()` → want with `shown`. `resume` also sends `pollText(null, false)`. `tick(verbs)` → `pollText(verbs ?? null, false)`. `pollNow` → the same, unless paused. `reschedule()` → want (busy may have moved). `queryNow(verb)` → want, then resolve on the next `round` or after `QUERY_TIMEOUT_MS`. `fresh(verbs)` → `pollText(verbs, true)`. `lease()` → `LEASE_TEXT` while serving.
- `sync()` rotated, or `queryKey` no longer equal to `link.key()` → `link.stop()`, then `link.start(newKey)` with a fresh want, and `lastText.clear()`.

- [ ] `tests/pane/engine.test.ts` (link, with `fakeEngine({children: () => 'accept'})` and a manual clock):
  - `the link opens cctop serve with the key and hears its lines`: argv equals `serveArgv('/p/s.jsonl')`; `out('{"kind":"hello","version":"0.12.0","verbs":["summary"]}\n')` → one message.
  - `an exit before hello is no serve, after hello exited`: `exit(2)` with stderr `error: unrecognized subcommand 'serve'` → `down('no serve', /exit 2: error: unrecognized subcommand/)`; a second link that said hello → `down('exited', …)`.
  - `no hello in ten seconds is no hello, and the child is closed`: clock + 10,000 ms → `down('no hello')`, `child.closed`.
  - `a piece of a stopped link is dropped`: `stop()` then `out(…)` → no message.
  - `sends go out in order and one failure is logged once`.
- [ ] `tests/pane/poller.test.ts` gains (`fakeEngine({children})`):
  - `with the engine no cctop query process starts`: start, hello, a round from the fixtures, then 120 s of clock ticks with busy and idle → `$.process.calls` holds no argv beginning `cctop query`, and `model.query.summary` deep-equals `fixture('summary')`.
  - `an engine round builds the same model as a polled round`: the same answers through `queryRound` (process script) and through the engine → `deepEqual(model.query, …)` and equal `queryErrors`.
  - `an unchanged engine round causes no dispatch beyond the tick` (#73's rule; count `setModel` calls whose `query` changed: 0).
  - `the engine going down falls back to polling at once`: `exit(1)` after hello → one `cctop query round …` call in the same tick, `feed.why === 'exited'`, exactly one log line `engine unavailable (exited`.
  - `paused sends shown false and no poll; a hidden turn end polls coach and summary; resume sends shown true and a full poll` (the sent texts in order).
  - `queryNow sends a want with the new maxTurns and resolves on the next round`.
  - `a rotated session id replaces the engine`: sync with a new id → the first child closed, the second opened with the new key and a want.
  - `stale: no engine line for 30 s turns stale; a beat clears it`.
- [ ] Implement. Each existing poller and pane test stays green unchanged: their fake has no `open`. Commit `Pane: one cctop serve per open pane; polling when it is not there (#76)`.

### Task 9: Wiring in `pane.tsx`

```ts
type NewerProcess = { open?: Children['open']; send?: Children['send']; read?: Children['read']; close?: Children['close'] };
// The child calls of Claude Code 2.1.337 and later; undefined before (2.1.332's types have none).
function childrenOf($: EngineInterface): Children | undefined;
```

- `childrenOf` reads `$.process as unknown as NewerProcess`. When all four are functions, it returns the facade (`open: (r) => p.open!(r)`, …); otherwise `undefined`. It is a top-level function of `pane.tsx`, so the validator follows it (Task 0a proved the cast passes).
- `readEngineEnv($)`: `$.env.get('CCTOP_PANE_ENGINE')` spelled literally; `off` → `engineOff = true`. It is read at `session.start` beside `readNotifyEnv`.
- `pollerEngine($)` adds `children: childrenOf($)`, `engineOff: () => engineOff` and `clock.after`.
- `heartbeat($)` calls `poller?.lease()` first.
- `on('session.load', async ($, e, next) => { const r = await next(e); if (r.id !== undefined) followSession($, r.id); return r; }).catch(($, e, next) => { log; return next(e); })`. It is observe-only, and `next` is replay-safe in the catch. `followSession($, id?)` passes the id to `poller.sync(id)` (`sync(known?: string)` uses it instead of `$.session.id()` when given).
- `snoozeRule` → after the snooze answer is applied, `poller?.fresh(['coach'])`.
- `writeMarker` puts `feed: model.feed`.

- [ ] `tests/pane/engine-pane.test.ts` (boot as in `lifecycle.test.ts`, with `children`; the fake child answers the first want with a hello and a round built from `QUERY_FIXTURES`):
  - `an open pane starts one engine; closing stops it; reopening starts a fresh one`: `opened.length` 1 after `/cctop-pane`; after `/cctop-pane close` `opened[0].closed`; after reopening `opened.length === 2` and the second is open. No `cctop query` in `$.process.calls`.
  - `a reload ends the old engine and the restored pane opens a new one`: open, `hostReload($)`, `register(fakeOn($…).on, {})`, `session.start` with the store holding `{open: true}` → `opened.length === 2`, the first closed, the second open, and `$.clock.pending()` counts only the new copy's timers.
  - `/clear (a new id at the next turn) replaces the engine`: script `$.session.id` to return `new-id`, `turn.start` → the first child closed, the second opened with `--session new-id` (no transcript path scripted for it).
  - `session.load replaces the engine with the id next(e) gives`: dispatch `session.load` with core `() => ({ id: 'loaded-id' })` → second child's argv names `loaded-id`. The hook returns `{id: 'loaded-id'}` unchanged. A `{skip: 'no'}` result opens nothing.
  - `a session.load hook that throws still lets the swap run`: make `sync` reject → the dispatch resolves to core's `{id}` (`.catch` returned `next(e)`).
  - `with the engine unavailable the pane behaves as before`, four cases: no `children` (2.1.332), `CCTOP_PANE_ENGINE=off`, `children` rejecting open, and a child that exits 2 before hello. Each renders the same overview text (`renderToText`) as a polled pane after one round, and `marker.feed` names the why.
  - `the lease goes out every heartbeat while open, hidden too, and stops when closed` (count `LEASE_TEXT` sends over 60 s open, 60 s hidden, 60 s closed: 6, 6, 0).
  - `a snooze asks the engine for the coach afresh`.
- [ ] Run `npm run typecheck` (both contracts) and `claude plugin validate --strict ./plugin`. Commit `Pane: the engine follows reloads, /clear and session.load, and keeps its lease (#76)`.

### Task 10: `cctop pane status` names the feed (`src/pane.rs`)

- [ ] Test `pane::tests::status_names_the_feed`: marker `feed: {"kind":"engine"}` → check `feed` with text `data from one cctop serve process`. `{"kind":"poll","why":"no serve"}` → `data polled with cctop query (this cctop has no serve: update it)`. `off` → `… (CCTOP_PANE_ENGINE=off)`. `no process.open` → `… (this Claude Code cannot hold a process open)`. `exited` / `no hello` → `… (the engine exited; the next open tries again)` / `(the engine did not answer)`. No `feed` (older module) → no check.
- [ ] Implement `feed_check`, push it beside `charts_check` (`:534`). Commit `Pane status: which feed the pane runs on (#76)`.

### Task 11: The harness (`scripts/pane_e2e.py`)

- [ ] `--jobs N` (default 4, today's) for `check`. The first-round wait becomes `^(query (round|events)|serve )` in `calls.log`, followed by the existing `_settle()`.
- [ ] Mode `engine` (`--session`, default fixture B; `--append`, default `fixtures/session-a.jsonl`):
  1. Open the pane. Find the engine: `pgrep -f "serve --session <self.dir>/session.jsonl"`, which is under this run's folder only. Report its pid and RSS.
  2. Latency: 5 times, append the next 20 lines of `--append` to `self.session` in one write, then poll `self.text()` every 50 ms until the pane's text changes. Record ms. Count debug-log lines matching `timed out|timeout|cctop: .*failed` (expect 0).
  3. `/cctop-pane close` → the engine pid is gone within 5 s. `/cctop-pane` → a new pid.
  4. `/clear` → the old pid gone, a new pid within 5 s (the key moved to the new id).
  5. Hot reload: append `// reload` to `<self.dir>/plugin/hooks/pane.tsx`. If the debug log shows a second load line within 20 s, the old pid is gone within 65 s (the lease at worst) and the pane restored a new one. Otherwise, report "no hot reload in this build".
  6. Forced kill: `kill -9` the `claude` pid (the child of this run's `run.sh`) → no engine pid of this run remains after 5 s.
  It prints one line per step and exits 1 when one fails. Each step that cannot run (no hot reload) says so and does not pass.
- [ ] Run `scripts/pane_e2e.py engine` once on fixture B. Commit `Harness: the engine's latency and life in the real pane (#76)`.

### Task 12: Measure and document

- [ ] **80+ MB** (Done-when 2): `big.jsonl` from Task 0b. `caffeinate -s -i scripts/pane_e2e.py engine --session $SCRATCH/big.jsonl`. Expect all 5 latencies ≤ 2,000 ms and 0 timeout lines. Also on the base build (`--bin` of a build of 9c3a17c from a `git worktree add` in the scratch dir, removed afterwards) for comparison: its latencies and timeout lines.
- [ ] **Memory** (Done-when 5): `/usr/bin/time -l target/release/cctop serve --session fixtures/session-w.jsonl` (211 subagents), fed a want of all 14 verbs, 30 fresh polls 1 s apart, then stdin closed: peak RSS, and RSS after the first and the last round (`ps -o rss=`). The same for `big.jsonl` and fixture B. Compare with `cctop query round` (all 14) on W (`/usr/bin/time -l`).
- [ ] **CPU**: the engine's own CPU (`ps -o time=`) over 60 s idle and visible on fixture B and `big.jsonl`, against `query round` × 6 (the polled pane's minute).
- [ ] `docs/serve.md`: the protocol (Decision 4), when it computes and exits (2, 5), the fallback (6), the advisor (7), the figures above with date, machine and build. `docs/query.md`: one paragraph and a link. `plugin/README.md` and `README.md`, wherever polling is described: the pane uses `cctop serve` and polls when it cannot. `CLAUDE.md` Architecture: "`plugin/hooks/views` (the pane, via `cctop serve`; `cctop query` when the engine is unavailable)", plus `serve.rs` in the pipeline line.
- [ ] `docs/verification/pane.md` item **68. No engine outlives its pane** (#76). Setup: iTerm2, a session with `/cctop-pane` open; `ps -o pid,command | grep 'cctop serve'` in another terminal after each of: `/cctop-pane close`; reopen and `/exit`; reopen and `kill -9` the claude process; reopen and `/reload-plugins` (or editing the plugin under `--plugin-dir`); reopen and `/clear`; `cctop pane status` after reopening. Expected: no `cctop serve` left after each step (a reload's may take up to 60 s), exactly one while the pane is open, and the status line says `data from one cctop serve process`. Then a session of 80 MB or more with the pane open through a turn: figures follow within about 2 s, and no `timed out` line in `~/.claude/debug/latest`. `Claude Code version:` blank, `Result: pending`, with the automated reading from Task 11/12 under it.
- [ ] Commit `Docs: cctop serve, its protocol and its measured cost (#76)`.

### Task 13: Full verification (no commit unless drift)

Run one after the other, under `caffeinate -s -i`:
- [ ] `make check` (fmt, clippy `-D warnings`, `cargo test --workspace`), then `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`, `make check-contract`.
- [ ] `cargo build --release`, `scripts/pane_e2e.py check --jobs 2`: 10 of 10 with the engine (`calls.log` shows `serve`, no `query round`).
- [ ] The same with `CCTOP_PANE_ENGINE=off` in the harness's env (it has an `env` parameter; add `--env K=V` to the CLI if it is missing): 10 of 10, `calls.log` shows `query round`, no `serve`.
- [ ] Old binary: `--bin` the base build (no `serve`): 10 of 10. The debug log has one `engine unavailable (no serve` line and the rest is polling.
- [ ] 2.1.332 (from npm `@anthropic-ai/claude-code-darwin-x64@2.1.332`, first on PATH in the harness, in the scratch dir, removed afterwards): `check --only 140`, polling (`feed.why == "no process.open"` in the marker).
- [ ] `scripts/pane_e2e.py quiet --seconds 60` and `hidden --seconds 60`: still pass. While hidden, the engine's CPU over the 60 s is ≤ 0.05 s (read with `ps`; add it to the `hidden` report).
- [ ] Delete every scratch folder, worktree and `cctop-e2e-*` folder this run made. `git status` is clean apart from the untracked files that were there at the start.

## How each "Done when" line is proven

| Done when | Proof |
|---|---|
| Every verb's answer from the engine equals `cctop query` for the same point in time, for every fixture | `tests/serve.rs::every_verb_answers_what_cctop_query_prints_on_every_fixture` (all 14 verbs × every fixture, against single-verb `cctop query`, with each fixture's `.now`; plus the overview at another `--max-turns`). Its mutation check is in Task 5. `a_growing_live_session_answers_what_a_fresh_query_prints` covers the same while a live session grows. Shared code: `query::answer_round` (Task 1), with `tests/query_round.rs` unchanged and green. |
| On an 80+ MB session the pane shows an update within 2 s and logs no repeated timeouts | Task 12: `pane_e2e.py engine --session big.jsonl` (≈ 83 MB, fixture B × 50) in the real pane. Five appends, each on screen ≤ 2,000 ms, and 0 `timed out|timeout|cctop: … failed` lines, with the base build's figures beside them. CI-sized halves: `tests/serve.rs::an_appended_line_is_sent_within_two_seconds` and `serve::tests::a_grown_transcript_waits_for_the_gap`. The 0b spike gives the per-computation cost. #33's shell criterion is not claimed here. |
| Tests: the engine exits when stdin closes and when stdout breaks, and the pane replaces it after a reload and after a session change | `tests/serve.rs::exits_when_stdin_closes`, `exits_when_stdout_breaks` (plus `exits_when_its_parent_dies`, `the_lease_ends_a_silent_engine`). `tests/pane/engine-pane.test.ts`: `a reload ends the old engine and the restored pane opens a new one`, `/clear (a new id at the next turn) replaces the engine`, `session.load replaces the engine with the id next(e) gives`. `poller.test.ts`: `a rotated session id replaces the engine`. |
| Live check, pending: no engine is left after a normal exit, a forced kill, a plugin reload or `/clear` | `docs/verification/pane.md` item 68, `Result: pending`. The automated reading from `pane_e2e.py engine` steps 3–6 is written under it as a reading, never as a pass. |
| Memory is measured on a session with 50 or more subagents and recorded | Task 12: fixture W (211 subagents), peak RSS and RSS after the first and the 30th round, against `query round`. Recorded in `docs/serve.md` and under item 68. |
| With the engine unavailable, the pane behaves as before | Every existing `tests/pane` test runs unchanged with a fake that has no `$.process.open`. `engine-pane.test.ts::with the engine unavailable the pane behaves as before` covers four causes and the same rendered overview. `poller.test.ts::the engine going down falls back to polling at once`. Real pane: Task 13's `check` with `CCTOP_PANE_ENGINE=off`, with the base binary (no `serve`) and on 2.1.332, all 10 of 10 or the named layout. |
| (Do) nothing drawn while hidden, the engine slows to the agreed rate, the marker keeps its heartbeat | `serve::tests::hidden_never_computes_on_its_own`, `tests/serve.rs::hidden_sends_nothing_but_polls`, `poller.test.ts::paused sends shown false …`, the existing `hidden.test.ts` and `quiet.test.ts` green, `pane_e2e.py hidden` with the engine's CPU while hidden. |
| (Watch out) pieces, half lines, stderr, exit message; no session text sent; never block the thread | `engine.test.ts`: the splitter tests, `an exit before hello is no serve …` (stderr tail in the log), `what the pane sends is verbs, numbers and booleans only`; `tests/serve.rs::every_line_is_ascii_json`. The link never awaits inside a hook, and its loop is one `await read` per piece. |
| (Watch out) one advisor writer | `tests/serve.rs::never_writes_the_advisor_file`, and Decision 7. |

## Definition of done

- **Automated checks:** `make check`, `npm run typecheck`, `npm test`, `claude plugin validate --strict ./plugin`, `make check-contract`, and `pane_e2e.py check --jobs 2` in three pairings (engine, engine off, base binary), plus `--only 140` on 2.1.332. `pane_e2e.py engine`, `quiet` and `hidden` pass.
- **Live behaviour observed (by automation, as readings):** the latencies and timeout count on the 83 MB session, the engine's life through close, reopen, `/clear`, a hot reload and `kill -9`, and its memory and CPU. They are written in `docs/serve.md` and item 68.
- **Only the maintainer can confirm:** item 68 at a real terminal (iTerm2, a real large session, `/reload-plugins`), and Decisions 1–10, mainly the lease (5) and "poll for the rest of the open after an exit" (6).
- **Riskiest assumption:** Task 0a (`$.process.open` streams pieces and dies with the pane in the real Claude Code), run before any code.

## Not in this ticket

- Sharing one engine between processes (a socket), `cctop query` from the shell, the browser page (#83): scope decision.
- Charts drawn in the engine: #77.
- Skipping the idle 10-s computation when no input changed (a fingerprint of every collector's files): measure first (Task 12's CPU figure says whether it is worth it).
- The `git rev-parse` of the prefix scan in every computation: the same cost as one `cctop query` today. A follow-up could throttle it to 30 s as the TUI does.

## Task 0 readings

2026-12-22, Claude Code 2.1.354, macOS, harness `Pane(pane=False)`.

- **Validator.** `$.process` and `$.process.open` may not be read as values (`typeof $.process.open`, `'open' in $.process`, `const p = $.process` all fail strict validation). A cast at the call site, `($.process as unknown as Newer).open({...})`, passes: the cast is erased and the compiled call is `$.process.open(...)`. So `childrenOf($)` always returns a facade whose calls spell the cast at the call site, and a missing `open` (2.1.332) shows as a thrown/rejected `TypeError` on the first `open`, which the link reads as `no process.open`.
- **Pieces stream.** `ready\n` and `got:ping\n` arrived 10-14 ms after `open` while the child kept running (one run had both in one piece, one run had two pieces).
- **Session exit** (tmux kill-server): the child was gone at once.
- **Hot reload** (append to `pane.tsx`): the second load came about 4 s later; the old child was gone and the new copy's child ran. The old read loop logged nothing (the module was gone).
- **`$.clock.sleep(100)`** resolved after 100-101 ms, before and after the reload. Not relied on anyway (Decision 8).
- **`kill -9` of claude:** the child (reading stdin) was gone within 5 s.
- **0b, kept recomputation** (`cctop mcp`, `cctop_summary` on fixture B × 50 = 83 MB, release build): first call 977 ms, then 107-112 ms each (5 calls); CPU 0.87 s after the first, 0.89 s after the sixth; RSS 15.2 → 16.0 MB. Pass (≤ 500 ms).
