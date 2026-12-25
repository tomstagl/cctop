# Charts That Do Not Change Just Because Time Passes: Implementation Plan (issue #72)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Every task is test first: write the test, run it, see it fail for the reason given, then make it pass.

**Goal:** An answer of `cctop query` (and MCP, and the TUI) changes only when data changes or a clock step is due. Clock steps follow one rule: **a minute while idle, a second while the main session is busy, and a sixtieth of the TTL (5 s) while a 5-minute cache is warm.** Chart specs move only at whole minutes, the cache bar only at its countdown step. Every age and countdown that has its own JSON field gets an epoch-ms timestamp beside today's text. One list in the code names every field that moves with the clock, and a test fails on any other field that does.

**Architecture:** A new module `src/clock.rs` holds the rule (`step_ms`, `busy`, `floor`, `countdown_ms`) and the list (`FIELDS`). `State` keeps its wall clock in `now_ms` and gets `set_clock(now)`, which settles a *shown* clock on the step grid. `State::clock_ms()` returns that shown clock, so every age, countdown, threshold and fire time that already goes through `clock_ms()` steps with it, without touching its call site. `State::minute_ms()` is the same clock floored to a whole minute; rates and the spend chart use it, so charts never move faster than a minute. The cache bar rounds its countdown up to a sixtieth of the TTL. The load (`load::Session::complete`, used by `cctop query`, `query round` and `cctop mcp`) and the TUI set the clock through `set_clock`. A state whose `now_ms` is written directly (the unit tests) keeps today's exact clock, so the existing tests keep their meaning.

**Tech Stack:** Rust (MSRV 1.85), serde_json; Python 3 for the harness. No new dependency. Nothing under `plugin/` changes; the pane's fixtures are regenerated.

**Spec:** issue #72; rules for every ticket in #66. #73 (the pane compares answers) and #75 (`cctop run` writes nothing when nothing changed) build on this.

## Global Constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `c7a600df2d3e6a63a08a6052eb68e672ef020e80`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call (no `claude -p`, no `BUN_BE_BUN`). The harness (`scripts/pane_e2e.py`) is the only way to run it, with at most two panes at once (see "Proof"). Never touch `~/.claude` or `~/.cctop`: every test and every manual `cctop query` sets `HOME` to a temporary folder and removes `CCTOP_HOME`. Remove every temporary folder you make. Never kill a process you did not start.
- No local paths, session ids or email in commits. Each commit builds and passes `make check` and `npm test`. Commit subjects in prose (`Clock: …`, `Query: …`, `Overview: …`, `Tests: …`, `Docs: …`), ending with the session's two attribution lines.
- Generated files are regenerated, never hand-edited, **in the commit whose change moves them**, and that commit's body says why they moved: `tests/query_compat.pins` (`CCTOP_PINS_UPDATE=1 cargo test --test query_compat`), the pane fixtures (`scripts/pane-fixtures.sh`, every suffix listed in Task 5), insta snapshots (`INSTA_UPDATE=always cargo test`, then strip `assertion_line:` and delete `*.snap.new`). Read every regenerated diff: each changed value must be a clock value, a new timestamp field, or the cache bar's rounding. Anything else is a bug.
- `make check` and `npm test` one after the other, never side by side (timing tests). Long and timing checks under `caffeinate -s -i`.
- No version change: 0.12.0 / plugin 0.14.0 is the release commit's.
- The plugin keeps running on Claude Code 2.1.332: nothing in `plugin/` changes in this ticket.

## What the base does (measured for this plan)

Release build of the base, a temporary `HOME`, every verb at `CCTOP_FAKE_NOW=T` and `T + 10 s`, paths with array indices collapsed. A dead fixture without `CCTOP_FAKE_NOW` reads its clock at its last line (`State::clock_ms`, `src/ui/state.rs:2108`) and never moves; with `CCTOP_FAKE_NOW` (`clock_override`) it moves like a live session. These fields differed 10 s apart:

- **summary:** `current_turn_elapsed.value`, `cache.expires_in.value`, `burn_rate.value`, `input_rate.value`
- **ledger:** `[].duration.value` (the open turn)
- **dashboard:** `header.line`, `header.elapsed`, `header.phase.elapsed`, `header.phase.tokens[]`, `cells[].{label,mid,short}[].text`, `act.{line,short}[].text`, `lines.l0`, `lines.l1`, `composition_note`, `bodies[].rows[][].text` (bodies cache, cost, work, tools, advisor, events)
- **overview:** spend (`charts[1]`): `figure`, `verdict.text`, `legend[].text`, `readouts[].x`, `axis[].x`, `spec.x.to`, `spec.y.to`, `spec.forecast.{from.x,to.x,to.y,low,high}`, `fallback_cells`; cache (`charts[3]`): `bar.series[0].points[0].x`, `bar_fallback_cells`; context (`charts[0]`): `note`
- **coach:** `state.line`, `state.tokens[]`, `lights[].{number,text,figure,lines[]}`, `lines.l0`, `lines.l1`, `nudge.{fired_at_ms,headline,line1,line2,saving,body,evidence[]}`
- **advice:** `primary.{fired_at_ms,headline,saving,body,evidence,action}`, `items[].{headline,saving,body,evidence,action}`
- **agents:** `teammates[].elapsed.value`
- Never: `tools`, `files`, `events`, `prefix`, `sources`, `lineage`, `baseline`.

`fired_at_ms` moves because a dead fixture's engine fires anew on every call, at the clock.

**Busy or idle at the moments the tests use** (`query coach` state word, cache TTL): fixtures A, S and B at line 738 + 240 s are IDLE with a warm 1 h cache; B at 788 + 240 s and R are WAITING (R has a 5 m cache, warm 30 s after its last line, cold 400 s after it); B, C, D, E, T, W at their last line + 240 s and B at line 214 have a turn running; W-live at its `.now` runs a turn on a warm 5 m cache.

**Clock values the fixtures use:** `tests/query_compat.rs`'s `FAKE_NOW` 1790000000000 is 20 s past a whole minute, so idle answers there move by 20 s: the pins change. `fixtures/session-w-live.now` (1789233275000) is a whole second and runs a turn, so its texts keep their values; its spend chart moves to the minute.

**The pane** draws the text verbatim (it does not format these ages) and reads `fired_at_ms` only as a toast key. Its own render clock (background tasks' elapsed, the nudge's "ago", the overview header's turn time from hooks, the running tool) is #73's.

## Decisions (Proposed; the maintainer may object)

1. **The rule** (`clock::step_ms`):
   - `None`: the clock stands still (an ended session read without `CCTOP_FAKE_NOW`): today's behaviour, nothing floors.
   - `1_000` while **busy**: no one is being waited for (`state.waiting().is_none()`) and a turn runs (`coach::turn_running`) or the registry says busy (`SessionStatus::Busy`).
   - `ttl / 60` (5 000) while a **5-minute cache is warm**, read at the exact clock (otherwise the rule would depend on itself).
   - `60_000` otherwise, which is also a sixtieth of a 1-hour cache.
2. **Shown clock** = the exact clock floored to the step on the epoch grid (`ms - ms.rem_euclid(step)`). All texts then change together, once per wall-clock minute while idle: one redraw a minute. Formats stay as they are ("keep the text", for older plugins and MCP readers), so an `m:ss` text keeps its seconds digits for a minute while idle. Showing minutes only while idle is a separate decision, not taken here.
3. **Charts move at most once a minute.** `cost::rates` and the spend chart read `State::minute_ms()`. The spend axis ends at the later of the last point and the whole minute (on the wall-clock grid, so it steps with the texts). The cache bar's value is rounded **up** to a sixtieth of its TTL (`clock::countdown_ms`): 60 steps, 5 s for the 5-minute cache, a minute for the hour. Its Warn/Ok role reads the rounded value.
4. **Settled states only.** `set_clock` stores `(now_ms, shown)`. `clock_ms()` and `minute_ms()` use it only while `now_ms` still equals the stored value, so a direct write to `now_ms` (91 sites in unit tests) reads the exact clock as today. Production sets the clock through `set_clock` only.
5. **Timestamps beside text**, only where an age or countdown has its own field. Prose that contains an age (dashboard cells, bodies and act line, coach lights and nudge, advice) gets none. Those fields are named in `clock::FIELDS`, and #73 compares answers without them.
   - `summary.clock = {"now_ms": <shown clock>, "step_ms": <step or null>}`
   - `summary.cache.expires_at_ms` (epoch ms the entry expires; `null` before the first call or when the status line reports it cold)
   - `summary.current_turn_started_at_ms`
   - `dashboard.header.started_at_ms` (beside `elapsed`), `dashboard.header.phase.started_at_ms` (the current turn's start, beside `phase.elapsed`)
   - `coach.state.since_ms` (what the state line's age counts from: waiting since, silent since; skipped when `None`)
   - `coach.lights[cache].until_ms` (skipped when `None`, so other lights print as before)
   - `overview.charts[cache].until_ms` (skipped when `None`)
   - `agents.agents[].started_at_ms`, `agents.teammates[].started_at_ms` (beside `elapsed`)
   - The ledger already has `started_at_ms`.
   All are plain integers, not `{value, metric_id}` objects, so `src/metrics/registry.rs` and `docs/metrics.md` do not change.
6. **The list** `clock::FIELDS` is `(verb, path pattern, Step)`, where `Step` is `Clock` (moves with the shown clock), `Minute` (only at whole minutes) or `Countdown` (the cache bar's sixtieths). Paths use dots. An array element that is an object with a string `id` is named by its id (`bodies.cache`, `charts.spend`, `lights.cache`); any other element by its index. `*` matches one segment and `**`, only last, matches zero or more.
7. **Compatibility:** new keys only, no key removed or retyped. The pins change on purpose: values move to the step and keys are added. `tests/query_compat.shapes`, taken from the base, holds every (verb, path, type) plugin 0.13.0 can read, and a test keeps it a subset of what the new binary prints.
8. **The TUI uses the rule too** (`set_clock` at every place it reads the clock), because the TUI and the pane must show the same words. Toasts keep the exact `now_ms`. #75 builds the "write nothing" half on this.
9. **Consequences, accepted:** while idle an alert or a nudge that waits for the clock fires up to one step late (59 s at most; 5 s with a warm 5-minute cache); a 1-hour cache reads warm until the minute after it expired.

## File map

| File | Change |
|---|---|
| `src/clock.rs` (new) | the rule, `FIELDS`, `matches`, unit tests |
| `src/lib.rs` | `pub mod clock;` |
| `src/ui/state.rs` | field `shown_clock: Option<(i64, i64)>`; `set_clock`, `exact_clock_ms`, `clock_ms`, `minute_ms`, `cache_clock_at`, `cache_expires_at_ms`; `apply_status` reads `clock_ms()` (line ~1874), not `now_ms` |
| `src/metrics/cost.rs` callers | every `cost::rates(.., state.clock_ms())` becomes `state.minute_ms()`: `src/query.rs:84`, `src/dashboard.rs:1205`, `src/verdict.rs:717` (grep for others) |
| `src/overview.rs` | spend `now` from `minute_ms()`; cache bar through `clock::countdown_ms`; `Chart.until_ms` |
| `src/query.rs` | `summary.clock`, `cache.expires_at_ms`, `current_turn_started_at_ms`, `started_at_ms` on agent and teammate rows |
| `src/dashboard.rs` | `Header.started_at_ms`, `PhaseCell.started_at_ms` |
| `src/coach.rs` | `StateLine.since_ms`, `Light.until_ms` (cache light); the fixture-B moments test uses `set_clock` |
| `src/agent_ledger.rs` | `started_at_ms` on `Row` and `TeammateRow` |
| `src/load.rs` | `complete()` sets `clock_override` first, then `state.set_clock(app::now_ms())` at its start and again at its end |
| `src/app.rs`, `src/main.rs`, `src/attach.rs`, `src/replay.rs` | `set_clock` instead of writing `now_ms` (app.rs:1158 and 1181, main.rs:602, attach.rs:16, replay.rs:70) |
| `src/theme.rs` (`fixture_w_snapshots::app`), `src/ui/coach_view.rs` (`app_at`) | `set_clock` after `clock_override = true`, as the binary does |
| `tests/clock_steps.rs` (new) | Done when 1 and 2 |
| `tests/query_compat.rs`, `tests/query_compat.shapes` (new) | Done when 3 |
| `scripts/pane_e2e.py` | `steady` subcommand: a live fixture in a real pane, answers kept |
| `docs/query.md`, `docs/mcp.md`, `CLAUDE.md`, `docs/verification/pane.md` | the clock rule; the list rule; live check 62 (pending) |
| regenerated | `tests/query_compat.pins`, `tests/pane/fixtures/*.json`, insta snapshots of the moments and the W-live dashboard |

---

## Task 1: What plugin 0.13.0 reads stays there (Done when 3, part 1)

**Files:** `tests/query_compat.rs`, new `tests/query_compat.shapes`.

- [ ] **Test.** In `tests/query_compat.rs` add:

```rust
/// Every (verb, path, JSON type) an answer of plugin 0.13.0's binary had, over
/// every fixture and pinned argv: `tests/query_compat.shapes`. A reader of an
/// older release finds each of them still, with the same type; new keys are free.
/// `CCTOP_SHAPES_UPDATE=1` rewrites the file, only when a field is removed on purpose.
#[test]
fn old_fields_are_still_there() { … }
```

  It reuses `calls(fixture)` and `Home::query` with `FAKE_NOW`. It flattens each answer to lines `<verb> <path> <type>`, where `type` is one of `null bool number string array object`, every array index is `*`, and the paths of an empty array or object are the container itself. It takes the union over all fixtures and argv (sorted, deduplicated). For the overview it uses the verb name `overview` with and without `--max-turns`.
  - Assert: every line of the file is in the new union, **except** a `null` line whose path the new union has with another type (a value that is now present is still readable). The failure message lists the missing lines and says "a field plugin 0.13.0 reads is gone or changed type".
  - With `CCTOP_SHAPES_UPDATE=1`, write the union with a two-line header comment (what it is, how it is rewritten) and pass.
- [ ] Generate on the **base code**: `CCTOP_SHAPES_UPDATE=1 cargo test --test query_compat old_fields_are_still_there`, then run it without the variable: it passes. Check the file holds no local path (the fixtures are named relatively; teammate paths are `fixtures/…`).
- [ ] **Red (once, not committed):** delete one key from `summary_object` (for example `"api_calls"`) and see `old_fields_are_still_there` fail and name `summary api_calls object`. Undo.
- [ ] Commit: `Tests: the fields plugin 0.13.0 reads, kept as shapes (#72)`.

## Task 2: The rule (`src/clock.rs`, `State::set_clock`)

**Files:** new `src/clock.rs`, `src/lib.rs`, `src/ui/state.rs`.

- [ ] **Tests first** (`src/clock.rs` `mod tests`). Build states the way `src/coach.rs` tests do (`State::new(Pricing::bundled())`, `Line::parse` of JSON lines with timestamps on 2026-01-01). Set `session.alive = true` (or `clock_override = true`) unless the test says otherwise.
  - `an_ended_session_keeps_its_clock`: `alive = false`, `clock_override = false`, `ended_at_ms = Some(1_000_123)`, `set_clock(5_000_000)`: `step_ms(&s) == None`, `s.clock_ms() == 1_000_123`, `s.minute_ms() == 1_000_123`.
  - `idle_moves_in_whole_minutes`: a closed turn (prompt, `end_turn` answer, `turn_duration`) whose cache expired, `T = 1_790_000_045_678`: `step_ms == Some(60_000)`; after `set_clock(T)`, `clock_ms() == 1_790_000_040_000`; `set_clock(T + 10_000)` gives the same `clock_ms()`; `set_clock(T + 20_000)` gives `1_790_000_100_000`.
  - `a_running_turn_moves_in_seconds`: a prompt with no answer yet (`coach::turn_running` true): `step_ms == Some(1_000)`, `clock_ms() == T - T % 1_000`.
  - `waiting_for_a_person_is_not_busy`: the same plus `session.permission_pending = true`: `Some(60_000)`.
  - `a_warm_five_minute_cache_moves_in_five_seconds`: an answer with usage and no `ephemeral_1h` (TTL 5 m) at `t0`; at `t0 + 30_000`: `Some(5_000)`; at `t0 + 301_000`: `Some(60_000)`.
  - `a_warm_hour_cache_moves_in_minutes`: the same with `cache_creation.ephemeral_1h_input_tokens > 0` (TTL 1 h): `Some(60_000)` at `t0 + 30_000`.
  - `countdowns_round_up_to_a_sixtieth_of_the_ttl`: `countdown_ms(0, 300_000) == 0`, `(1, 300_000) == 5_000`, `(5_000, 300_000) == 5_000`, `(5_001, 300_000) == 10_000`, `(300_000, 300_000) == 300_000`, `(3_540_001, 3_600_000) == 3_600_000`, `(61_000, 3_600_000) == 120_000`.
  - `a_direct_write_reads_the_exact_clock`: `set_clock(T)`, then `s.now_ms = T + 7`: `clock_ms() == T + 7` and `minute_ms() == T + 7`.
  - `minute_clock_floors_a_settled_moving_clock`: running turn, `set_clock(T)`: `minute_ms() == T - T.rem_euclid(60_000)` while `clock_ms() == T - T % 1_000`.
  - `patterns_match_ids_indices_and_tails`: `matches("bodies.*.rows.**", "bodies.cache.rows.3.1.text")`; `matches("a.**", "a")`; `!matches("a.*", "a.b.c")`; `matches("items.*.headline", "items.0.headline")`; `!matches("charts.spend.**", "charts.cache.note")`.
  - `fields_are_well_formed`: every `FIELDS` entry's verb is one of the 14 verbs `query round` answers; no path is empty or has an empty segment; `**` appears only as the last segment; no two entries are equal.
- [ ] Run `cargo test clock::` and see them fail to compile (red), then implement:

```rust
//! The clock the surfaces show (#72): one rule for every age, countdown and
//! chart, so an answer changes only when data changes or a step is due.
use crate::ui::State;

pub const SECOND_MS: i64 = 1_000;
pub const MINUTE_MS: i64 = 60_000;
/// A countdown moves in sixtieths of its TTL: 5 s for the 5-minute cache, a minute for the hour.
pub const COUNTDOWN_STEPS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step { Clock, Minute, Countdown }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field { pub verb: &'static str, pub path: &'static str, pub step: Step }

/// Every answer field that moves with the clock (filled in Task 5).
pub const FIELDS: &[Field] = &[];

/// No one is waited for, and a turn runs or the registry says busy.
pub fn busy(state: &State) -> bool;
/// The step the shown clock moves in; `None` while it stands still.
pub fn step_ms(state: &State) -> Option<i64>;
pub fn floor(ms: i64, step: i64) -> i64 { ms - ms.rem_euclid(step) }
pub fn countdown_step_ms(ttl_ms: i64) -> i64 { (ttl_ms / COUNTDOWN_STEPS).max(SECOND_MS) }
/// `remaining_ms` rounded up to the countdown step; 0 stays 0.
pub fn countdown_ms(remaining_ms: i64, ttl_ms: i64) -> i64;
pub fn matches(pattern: &str, path: &str) -> bool;
/// The entry that names `path` of `verb`, if any.
pub fn field(verb: &str, path: &str) -> Option<&'static Field>;
```

  `State` (`src/ui/state.rs`):

```rust
/// The clock `set_clock` settled: the `now_ms` it was settled for and the
/// clock shown (src/clock.rs). Read only while `now_ms` is unchanged.
pub shown_clock: Option<(i64, i64)>,

pub fn set_clock(&mut self, now_ms: i64);      // now_ms = it; shown = floor(exact, step) or exact when the step is None
pub fn exact_clock_ms(&self) -> i64;           // the body of today's clock_ms()
pub fn clock_ms(&self) -> i64;                 // shown when settled for this now_ms, else exact
pub fn minute_ms(&self) -> i64;                // floor(exact, MINUTE_MS) when settled and the clock moves, else exact
pub fn cache_clock_at(&self, now: i64) -> Option<CacheClock>;  // today's cache_clock body; cache_clock() = cache_clock_at(self.clock_ms())
pub fn cache_expires_at_ms(&self) -> Option<i64>;              // the moment cache_clock_at counts down to
```

  `step_ms` reads the cache with `cache_clock_at(state.exact_clock_ms())`. `set_clock` clears `shown_clock` before it computes the step, so nothing inside reads a stale value. Nothing in production calls `set_clock` yet, so no output changes: `make check` (pins, snapshots) and `npm test` stay green unchanged.
- [ ] Commit: `Clock: one rule for the shown clock, and State::set_clock (#72)`.

## Task 3: Charts move at most once a minute; the cache bar in sixtieths

**Files:** `src/overview.rs`, `src/query.rs`, `src/dashboard.rs`, `src/verdict.rs` (the `cost::rates` callers).

- [ ] **Tests first** (`src/overview.rs` `mod tests`; load with `crate::load::state_from_prefix`, then `s.clock_override = true; s.set_clock(t)`):
  - `the_spend_chart_holds_within_a_minute_while_a_turn_runs`: fixture B, 214 lines (a turn runs, step 1 s). `t = floor(line_214_ts, 60_000) + 80_000` (a whole minute plus 20 s, after the line): `build(&s_at(t)).charts[1] == build(&s_at(t + 10_000)).charts[1]` (the whole `Chart`, `PartialEq`), and its `axis[0].x` is `(floor(t, 60_000) - t0) / 60_000.0`, where `t0` is the first turn's start.
  - `the_spend_chart_moves_at_the_minute`: the same at `t + 40_000` (the next minute): `spec.x.to` or `axis[0].x` differ.
  - `the_cache_bar_moves_in_sixtieths_of_its_ttl`: fixture R (5 m cache) at its last line + 30 s, and + 32 s (the same 5-second step, chosen so: `floor` of both is equal): the `bar` specs are equal, `bar.series[0].points[0].x % 5_000.0 == 0.0`; at + 37 s they differ. Fixture B whole (1 h, not settled, a dead clock): `x % 60_000.0 == 0.0`.
  - `rates_read_the_minute`: fixture B 214 lines settled at `t` and `t + 10_000`: `cost::rates(&s.agg, s.cost.pricing(), s.minute_ms())` equal; `query::summary` `burn_rate` and `input_rate` equal.
- [ ] Red: the spend test fails on `axis[0].x` (it follows the second), the bar test on `% 5_000`.
- [ ] Implement:
  - `spend()`: `minutes(state.minute_ms())` instead of `minutes(state.clock_ms())` (overview.rs:548).
  - `cache()`: `let shown = clock::countdown_ms(k.remaining_ms, ttl);` for the bar's point and for `role` (`shown <= band`). The `note` text keeps `spoken(k.remaining_ms)` (a Clock field).
  - Every `cost::rates(…, state.clock_ms())` → `state.minute_ms()` (`grep -rn "rates(" src`).
- [ ] The bar's rounding moves answers of dead fixtures too (fixture B's bar is no longer a whole minute of ms past its line): regenerate the pins, the pane fixtures (`overview*.json`, `overview-cells-b.json`) and any snapshot it moves, in this commit; read the diff (only `bar…x`, `bar_fallback_cells` and the cells' drawing of the bar may change). `npm test` green.
- [ ] Commit: `Overview: the spend axis ends on the minute, the cache bar steps in sixtieths of its TTL (#72)`.

## Task 4: Timestamps beside the ages and countdowns

**Files:** `src/query.rs`, `src/dashboard.rs`, `src/coach.rs`, `src/overview.rs`, `src/agent_ledger.rs`.

- [ ] **Tests first:**
  - `query::tests::summary_carries_the_clock_and_the_moments_beside_its_ages`: fixture R at last line + 30 s, settled: `v["clock"]["step_ms"] == 5000`; `v["cache"]["expires_at_ms"] - v["clock"]["now_ms"] == v["cache"]["expires_in"]["value"]`. Fixture B 214 lines settled at `t`: `current_turn_started_at_ms + current_turn_elapsed.value == clock.now_ms`. Fixture B whole, not settled: `clock.step_ms` is `null`, `clock.now_ms` is the last line's ms.
  - `dashboard::tests::the_header_carries_the_starts_of_its_times`: fixture B 214 lines: `header.started_at_ms` is the session's start, and `fmt::duration_ms(clock_ms - started_at_ms) == header.elapsed`; `phase.started_at_ms` is turn 2's start.
  - `coach::tests::the_cache_light_and_the_state_line_carry_their_moments`: fixture B 738 + 240 s settled: `lights[1].until_ms == Some(state.cache_expires_at_ms())`; the context light's JSON has no `until_ms` key; at 788 + 240 s (waiting) `state.since_ms` is the wait's start; at 214 lines `since_ms` is the silence's start when `silent …` is a token.
  - `overview::tests::the_cache_chart_carries_its_expiry`: `charts[3].until_ms` equals `summary.cache.expires_at_ms` while the bar is drawn; `None` (key absent) when cold.
  - `query::tests::agent_rows_carry_their_start`: fixture D: every teammate with an `elapsed` has a `started_at_ms` with `elapsed == clock - started_at_ms` while it runs; same for a running agent of fixture C or W.
- [ ] Red, then implement with `#[serde(skip_serializing_if = "Option::is_none")]` on every new struct field (`Light.until_ms`, `Chart.until_ms`, `StateLine.since_ms`), so answers that have no such moment keep their bytes. `Header.started_at_ms`, `PhaseCell.started_at_ms` and the summary fields are always present (`null` when unknown).
- [ ] Regenerate the pins and every pane fixture (new keys), in this commit. `old_fields_are_still_there` passes (only additions). `npm test` green.
- [ ] Commit: `Query: epoch timestamps beside every age and countdown that has its own field (#72)`.

## Task 5: Every surface reads the stepped clock; the list and its test (Done when 2 and 1)

**Files:** new `tests/clock_steps.rs`; `src/clock.rs` (`FIELDS`); `src/load.rs`, `src/app.rs`, `src/main.rs`, `src/attach.rs`, `src/replay.rs`, `src/ui/state.rs` (`apply_status`); test helpers in `src/coach.rs`, `src/theme.rs`, `src/ui/coach_view.rs`.

- [ ] **Test first: `tests/clock_steps.rs`.** One `query round --verbs summary,ledger,dashboard,overview,coach,tools,files,agents,advice,events,prefix,sources,lineage,baseline` per (moment, clock), with `HOME` a temporary folder (removed in `Drop`), `CCTOP_HOME` removed and `CCTOP_FAKE_NOW` set; at most four processes at once (`std::thread::scope`).
  - **Moments:** every `fixtures/*.jsonl` at its last line + 240 s; fixture B at `--lines 214` + 20 s, `--lines 738` + 240 s, `--lines 788` + 240 s; fixture R at its last line + 30 s and + 400 s; fixture W-live at its `.now`. The base clock `b` is the moment's time (`last_ts(path, lines)` from the line's `timestamp`, parsed with `cctop::metrics::cost::parse_ts_ms`).
  - **Clocks:** `inside = floor(b, 60_000) + 80_000` (a whole minute plus 20 s) and `inside + 10_000`; `across = floor(b, 60_000) + 115_000` and `across + 10_000` (the second one in the next minute). For W-live use its `.now` as `b`, so its turn still runs.
  - **Paths:** flatten both answers to `verb.path → value` with the notation of Decision 6. The diff is the set of paths whose value differs or that exist on one side only.
  - `answers_differ_only_in_clock_fields` (Done when 2):
    - for `inside`: every differing path has a `clock::field(verb, path)` whose step is `Clock` or `Countdown` (a `Minute` field must not move within a minute);
    - if `answers.summary.clock.step_ms == 60000` at both clocks, the two outputs are **byte-identical**;
    - for `across`: every differing path has a `clock::field`;
    - coverage: at least three moments have `step_ms` 60000, at least one 5000 (fixture R + 30 s), at least one 1000 (fixture B at 214); every moment's `summary.clock.now_ms == floor(clock, step_ms)`;
    - the failure message lists each unlisted path with both values, cut at 120 characters.
  - `chart_specs_hold_between_steps` (Done when 1): for every moment at `inside`, for every chart of `answers.overview.charts`, `spec` and `fallback_cells` are byte-identical (`serde_json::to_string`) at both clocks. `bar` and `bar_fallback_cells` are identical too, unless the countdown crossed a step between them: `crossed = ceil_div(exp - now1, s) != ceil_div(exp - now2, s)` with `exp = summary.cache.expires_at_ms`, `nowN = summary.clock.now_ms`, `s = ttl / 60` (ttl from `summary.cache.ttl.value`: `5m` or `1h`). Assert also that some moment had a bar and no change (it proves the check can pass), and that every bar `x` is a multiple of `s`. At `across`, assert that the spend chart moved for at least one moment (it proves the check can fail).
- [ ] **Red:** run `cargo test --test clock_steps`. It fails on every moment and names the paths of "What the base does". Keep the output for the commit body.
- [ ] **Implement:**
  - `src/load.rs` `complete()`: set `state.clock_override` first, then `state.set_clock(crate::app::now_ms())` (instead of `state.now_ms = …`), so the collectors that read `state.clock_ms()` (`read_team`, …) see the shown clock. At the end of `complete()`, call `state.set_clock(state.now_ms)` once more: the hooks can change whether someone is waited for.
  - `src/ui/state.rs` `apply_status`: `s.at_ms.max(self.clock_ms())` instead of `self.now_ms` (a live status line's exhaustion forecast).
  - TUI: `app.state.set_clock(now_ms())` at `src/app.rs` 1158 and 1181, `src/main.rs` 602; `s.set_clock(crate::app::now_ms())` in `attach::fresh_state`; `state.set_clock(at)` in `src/replay.rs` 70. Toasts keep reading `now_ms`.
  - Tests that stand for what the binary prints at a clock: `coach::tests::fixture_b_moments_match_the_pane_fixtures`, `theme::fixture_w_snapshots::app` and `ui::coach_view::tests::app_at` call `set_clock(…)` after `clock_override = true`.
  - Fill `clock::FIELDS` until the test passes, one doc comment per group saying why it moves. Starting list (the test decides; a path enters only when its value is computed from the clock, never to silence a data difference):
    - `Clock`: `summary` `current_turn_elapsed.value`, `cache.expires_in.value`, `cache.warm.value`, `clock.now_ms`, `clock.step_ms`; `ledger` `*.duration.value`; `dashboard` `header.line`, `header.elapsed`, `header.phase.elapsed`, `header.phase.tokens.*`, `cells.*.**`, `act.**`, `lines.*`, `composition_note`, `bodies.cache.rows.**`, `bodies.cost.rows.**`, `bodies.work.rows.**`, `bodies.tools.rows.**`, `bodies.advisor.rows.**`, `bodies.events.rows.**`, `bodies.limits.rows.**`; `coach` `state.line`, `state.tokens.*`, `lights.*.**`, `lines.*`, `nudge.fired_at_ms`, `nudge.headline`, `nudge.line1`, `nudge.line2`, `nudge.saving`, `nudge.body`, `nudge.evidence.**`, `nudge.action`; `advice` `primary.fired_at_ms` and `primary.`/`items.*.` `headline`, `saving`, `body`, `evidence.**`, `action`; `agents` `agents.*.elapsed.value`, `teammates.*.elapsed.value`; `overview` `charts.context.note`, `charts.cache.note`.
    - `Minute`: `summary` `burn_rate.value`, `input_rate.value`; `overview` `charts.spend.**`.
    - `Countdown`: `overview` `charts.cache.bar.**`, `charts.cache.bar_fallback_cells.**`.
    - Not listed, so the test proves they never move with the clock: the context body, every chart spec but spend's and the bar, `tools`, `files`, `events`, `prefix`, `sources`, `lineage`, `baseline`.
- [ ] Regenerate the pins, every pane fixture and the moved insta snapshots (the coach view's waiting and idle moments, fixture W-live's dashboard if its strip moved), in this commit. Read every diff (see Global Constraints). `cargo test` and `npm test` green, including the row-identity tests.
- [ ] Commit: `Clock: answers, MCP and the TUI read the stepped clock; one list names what moves with it (#72)`. The body lists the rule and the regenerated files.

**Pane fixture commands** (each suffix the directory holds):

```
scripts/pane-fixtures.sh
scripts/pane-fixtures.sh fixtures/session-b.jsonl b
scripts/pane-fixtures.sh fixtures/session-c.jsonl c
scripts/pane-fixtures.sh fixtures/session-d.jsonl d
scripts/pane-fixtures.sh fixtures/session-w.jsonl w
CCTOP_FAKE_NOW=$(cat fixtures/session-w-live.now) scripts/pane-fixtures.sh fixtures/session-w-live.jsonl wlive
scripts/pane-fixtures.sh fixtures/session-r.jsonl r353 2.1.353
```

The script runs `cargo run` with the real `HOME`. Run it with `HOME` set to a temporary folder (and `CCTOP_HOME` unset), so no account file is read and nothing is written to `~/.cctop`. Then check `git status`: only `tests/pane/fixtures/` moved.

## Task 6: The real pane over a live clock (harness)

**Files:** `scripts/pane_e2e.py`.

- [ ] Add `steady`: `scripts/pane_e2e.py steady [--session fixtures/session-a.jsonl] [--seconds 80] [--bin …] [--tree …]`. One pane, 140 columns, charts `cells`. The stand-in gets `export CCTOP_FIXTURE_LIVE=1` (the fixture reads as a live session on the real clock) and, for `query round` calls only, saves the answer: `f=$(mktemp "$dir/answers/$(date +%s)-XXXXXX")`, runs the binary with stdout to `$f`, `cat "$f"`, exits with the binary's status. Every other call keeps `exec` (bash 3.2 on macOS: no `$EPOCHREALTIME`). The `check` path does not change.
- [ ] After `--seconds`, compare consecutive answers. Pairs whose file seconds fall in the same wall-clock minute, neither within 2 s of a minute boundary, must be byte-identical. Print the differing top-level paths of the pairs across a minute. Exit 1 when a same-minute pair differs, when fewer than three such pairs were seen, or when the debug log has a broken line (the `check` rules). Remove the pane's folder as `check` does.
- [ ] No unit test (the script has none). Its red is run against the base build in the Proof (Done when 1, step 3), if one is available.
- [ ] Commit: `Harness: steady, the real pane on a live fixture keeps its answers within a minute (#72)`.

## Task 7: Docs

- [ ] `docs/query.md`, new section "## The clock". It states the rule; `summary.clock` (`now_ms`, `step_ms`, `null` for an ended session); the timestamps beside the ages (list of Decision 5); that formatted texts keep their formats and move only at the steps; that charts move at most once a minute and the cache bar in sixtieths of its TTL; and that `src/clock.rs` `FIELDS` names every field that moves with the clock.
- [ ] `docs/mcp.md`: one line under `cctop_summary`: it carries `clock` and the timestamps.
- [ ] `CLAUDE.md`, "Rules that are easy to break": "A value that moves with the clock reads `State::clock_ms()` (stepped) or `minute_ms()` (charts, rates), never `now_ms`, and its field is named in `clock::FIELDS`; `tests/clock_steps.rs` fails otherwise. Production sets the clock with `State::set_clock`."
- [ ] `docs/verification/pane.md`, item **62. An idle pane sends nothing between minutes** (#72). Setup: iTerm2, a live session idle after a turn on a 1 h cache, `/cctop-pane` open on the Overview, for 3 minutes. Expected: the screen changes once per wall-clock minute, not every 10 s; with a 5 m cache, the countdown moves in 5-second steps until it is cold. `Claude Code version:` and `Result: pending`. Never marked passed.
- [ ] Commit: `Docs: the clock rule, its timestamps and live check 62 (#72)`.

---

## Proof: how each "Done when" line is shown

Build once with `cargo build --release` under `caffeinate -s -i` before any harness run. The harness opens at most two panes at once: never run `check` without `--only`. Run it per group (each matches at most two layouts): `--only "140 cells"`, `--only "140 image"`, `--only "140 auto"`, `--only "180 cells"`, `--only "180 image growing"`, `--only "180 image large"`, `--only "180 auto"`, `--only 340`.

1. **Every chart spec is byte-identical for the same fixture at `CCTOP_FAKE_NOW` and 10 s later, unless a minute or countdown step lies between.**
   - `tests/clock_steps.rs::chart_specs_hold_between_steps` over 16 moments (idle, busy, waiting, a warm 5 m cache, a cold one), with the countdown exception computed from `expires_at_ms`.
   - Unit tests of Task 3.
   - Real pane: `scripts/pane_e2e.py steady` on fixture A (idle on the real clock) exits 0. If a base build is at hand (`git worktree add <scratch>/base c7a600d` and `cargo build --release` there, or an earlier `target/release/cctop` copied before Task 3), `steady --bin <base binary>` exits 1, because the header's elapsed time moves every round. Remove the scratch worktree afterwards (`git worktree remove`).
2. **One list in the code names every clock-driven text field. A test compares all answers 10 s apart and fails on any difference outside that list.**
   - `src/clock.rs::FIELDS` (one list).
   - `tests/clock_steps.rs::answers_differ_only_in_clock_fields`: all 14 verbs of `query round`, 10 s apart, inside a minute and across one. Inside a minute: only `Clock`/`Countdown` fields may move. Idle: nothing may move. Across: only listed fields.
   - Its red run on the base is in Task 5's commit body.
   - `cctop mcp` answers through the same `load::Session::complete`, which settles the clock (Task 5).
3. **An older plugin still works with the new binary.**
   - `tests/query_compat.rs::old_fields_are_still_there`: shapes taken from the base, never weakened.
   - `help_lists_the_verbs_plugin_0_13_0_polls` (exists) still passes.
   - The regenerated pins, explained in the commit bodies.
   - Real pane: the base plugin with the new binary. Export the base tree with `git worktree add <scratch>/base c7a600d`, run `scripts/pane_e2e.py check --tree <scratch>/base --bin target/release/cctop --only …` for each group above (all `ok`, no broken log line), then `git worktree remove <scratch>/base`.
4. **The row-identity tests between TUI and pane pass.**
   - `npm test`: `tests/pane/overview.test.ts` "fixture B renders row-identical…", "fixture W live: the header strip renders row-identical…", the header and badge row tests.
   - `cargo test coach::tests::fixture_b_moments_match_the_pane_fixtures`, all on the regenerated fixtures and snapshots.
   - Plus `scripts/pane_e2e.py check` per group with the new plugin and binary: all `ok`.

Also run before handing back: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `npm run typecheck`, `claude plugin validate --strict ./plugin` (side by side); then `make check`, then `npm test` (one after the other, under `caffeinate -s -i`).

## Not in this ticket

Report these as open; do not build them here.

- **The pane's own render clock** (background tasks' elapsed, the nudge's "N ago", the overview header's turn time from hooks, a running tool's time) still moves with every render: #73 floors it with `summary.clock.step_ms`. #73 also decides whether `clock::FIELDS` reaches the pane (for example a `clock_fields` entry in `query round`).
- **`cctop run` writing nothing when nothing changed** (#75). This ticket only gives the TUI the same shown clock.
- **Minute-only formats while idle** (an `m:ss` text keeps stale seconds for a minute). That is a decision for the maintainer.
- Clock sources that only a live session has (a status line's samples, hook events, team spools, `history.jsonl`) are not in any fixture. `tests/clock_steps.rs` cannot see them. `steady` sees a live clock, but without a status line.

## Review Focus

- `State::set_clock` / `clock_ms`: the step reads the cache at the exact clock, never the shown one (no self-reference). A direct `now_ms` write must fall back to the exact clock.
- `load::Session::complete`: `clock_override` is set before the first `set_clock`, and the clock is settled again after the hooks were applied.
- Every regenerated pin, fixture and snapshot diff: only clock values, new timestamp keys, or the bar's rounding.
- `clock::FIELDS`: no entry for a value that is not computed from the clock; the context body and the non-spend chart specs stay out.
- The shapes file: taken from the base before any change, and only lines with a matching new type count as kept.
