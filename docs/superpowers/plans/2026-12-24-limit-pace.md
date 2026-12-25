# The 5-hour pace on every surface: Implementation Plan (issue #109)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development to implement this plan task by task. Every task writes its failing tests first.

**Goal:** With the 5-hour limit rising fast, the pane, `cctop serve`, `cctop query` and `cctop mcp` show the tip `cctop run` shows ("Slow down before the 5-hour limit"), from the first load on.

**Architecture:** The status-line shim, the only writer of `~/.cctop/status/<id>.json`, also keeps the last 30 minutes of 5-hour percentages beside it, in `~/.cctop/status/<id>.5h.json`. `status::Watcher` starts from that file, so one that was just made knows what a long-running one knows. The projection is computed in one place in `State`, anchored at the newest sample, not at the clock.

**Tech stack:** Rust (`src/status.rs`, `src/ui/state.rs`, `src/ui/panels/limits.rs`, `src/clock.rs`, `src/spool_sweep.rs`), one harness check in `scripts/pane_e2e.py`, docs. No change under `plugin/`, in `src/serve.rs`, `src/load.rs`, `src/attach.rs` or `crates/`.

**Spec:** issue #109; rules for every ticket in #66.

## Global constraints

- Branch `fluid-0.12.0`, base `4d4251837ca7550831e26b41025eac7ae3c7fced`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call; the harness is the only way to run it, at most two panes at once. Never touch `~/.claude` or `~/.cctop`: every test and script sets its own `HOME` (and `CCTOP_HOME` where used). Kill only processes you started; remove temporary folders you made.
- No local paths, session ids or email in commits. Commit subjects in prose, ending with the session's attribution lines.
- Long and timing checks under `caffeinate -s -i`. `make check` and `npm test` one after the other, not side by side.
- Live-terminal checks go to `docs/verification/pane.md` as `Result: pending`.

## The cause (confirmed on the base)

The ticket's guess is right. `metrics::limits::fit` needs `MIN_SAMPLES` = 3 samples. `~/.cctop/status/<id>.json` holds only the newest status line, and the series lives in the memory of one `status::Watcher`:

- `cctop run` keeps one watcher for as long as it runs (`src/attach.rs`, "Status-line samples") and collects one sample per status line.
- `load::Session::complete` (`src/load.rs`) makes a new `Watcher` for every state. `query`, `serve` and `mcp` all come through it, so their series has exactly one sample, `Limits::exhaustion_ms` is `None`, and rule A13 (`RateLimitPacing`) cannot fire.
- "Limit already reached" works because it reads the transcript's 429, not the series.

Reproduced with the base's debug binary, a temporary HOME, a live registry entry, three finished turns, and `cctop statusline-shim` fed 40, 45, 50, 55, 60 % at 1.5 s intervals while all three surfaces ran:

| Surface | `exhaustion_ms` | Coach page |
|---|---|---|
| `cctop run` | set ("projected to run out in 0:30") | Slow down before the 5-hour limit |
| `cctop serve` (one engine, polled after each sample) | `null` | Nothing to do right now |
| `cctop query` | `null` | Nothing to do right now |

`cctop run` itself has the same gap for its first three samples after a start.

Two smaller differences on the same path, fixed by the same change:

1. `complete` applies the status line before it loads the baseline, so `exhaustion_in_active_hours` is always `None` in `query`/`serve` and the tip's evidence never says "past your usual hours".
2. The projection is computed at three different "nows": at the sample (`cctop run`, then frozen), at each load (`query`, `serve`), at each frame (the Limits panel). An idle `cctop run` keeps the tip for ever, while a reload would lose it sample by sample as they leave the window.

## Decisions

1. **The shim keeps the series; no reader does.** Keeping a `Watcher` in `load::Session` would fix only an engine that was open during the rise: a pane opened later, polling and `mcp`'s first call would stay wrong, and the engine sees only the samples its 2 s / 10 s rounds happen to meet. The shim sees every status line, already runs then, and writes only cctop's own folder. So **polling with `cctop query` gives the tip too**; there is no exception to explain on the ticket.
2. **A file beside the payload**, `<id>.5h.json`, `[[epoch_ms, percent], …]`, oldest first. The payload stays byte for byte what Claude Code sent. A dot is not allowed in a session id (`is_safe_session_id`), so the name cannot collide with a session's. Percentages and times only: no prose.
3. **What is kept:** a sample whose percentage differs from the last kept one, or that is at least 60 s younger; nothing older than `FIT_WINDOW_MS` (30 min, all the fit reads). The status line can run several times a second; this keeps the file at a few KB and most shim runs without a second write. The same function is used in memory, so all watchers hold the same series.
4. **The fit is anchored at the newest kept sample**, `exhaustion(series, newest)`, so the moment it names does not move between samples (#72). It is dropped once that sample is `FIT_WINDOW_MS` old at `State::minute_ms()`, and for a session whose clock stands still: an ended session has no pace. That second rule is needed now, since a series on disk outlives its session.
5. **`State::set_clock` settles the projection.** Every surface calls it after its last collector (`complete` ends with it), so the baseline is known by then and an idle session's stale tip goes at a whole minute. It leaves limits without a series alone (tests and witnesses set `exhaustion_ms` by hand).
6. **Not changed:** the engine's and pane's cadence; the rule's words, class and order; a moment already passed while the last sample is under 30 min old still reads "less than a minute", as `cctop run` does today. Old `<id>.json` files are never pruned today and stay so; only the new files are swept.
7. **A reset starts the pace anew** (found in review). After a fast rise the line through both sides of a reset still rises, so `limits::fit` reads only the samples since the percentage last fell by more than 2 points.

Riskiest assumption: that the watcher's own sample (timed by the file's mtime) does not add a second point next to the shim's (timed by its clock), which would make surfaces disagree by when they looked. Task 1's `a_watcher_made_late_knows_what_an_early_one_knows` tests it first.

## Files

| File | Change |
|---|---|
| `src/status.rs` | `series_path`, `read_series`, `note_5h`, `store_at`; `Watcher::poll` starts from the file |
| `src/ui/state.rs` | `State::settle_pace`, called from `apply_status` and `set_clock` |
| `src/ui/panels/limits.rs` | reads `l.exhaustion_ms` instead of fitting on its own |
| `src/clock.rs` | `FIELDS` entries for what goes when the pace is too old |
| `src/spool_sweep.rs` | prunes `status/*.5h.json` after `PRUNE_AFTER_MS` |
| `src/metrics/registry.rs` | caveat of `limit_exhaustion`; then regenerate `docs/metrics.md`, the README block, `site/` |
| `tests/serve.rs`, `tests/tui_pty.rs` | end-to-end tests |
| `scripts/pane_e2e.py`, `Makefile`, `CLAUDE.md` | the `pace` check in the real pane |
| `README.md`, `docs/verification/pane.md` | what is kept; one live check |

---

## Task 1: the shim keeps the series, a watcher starts from it

**Files:** `src/status.rs`.

**Signatures:**

```rust
/// Two samples with the same percentage are kept at least this far apart.
pub const SAME_PCT_MS: i64 = 60_000;

/// `status/<id>.5h.json` beside `status/<id>.json`.
pub fn series_path(status: &Path) -> PathBuf          // status.with_extension("5h.json")

/// The kept `(epoch ms, five_hour used %)` samples, oldest first; empty when
/// the file is missing or not understood.
pub fn read_series(status: &Path) -> Vec<(i64, f64)>

/// Takes a sample in: only when its percentage is new or the last one is
/// `SAME_PCT_MS` old. Drops what the fit no longer reads. True when kept.
pub fn note_5h(series: &mut Vec<(i64, f64)>, at_ms: i64, pct: f64) -> bool

/// [`store_in`] at a given time.
pub fn store_at(home: &Path, payload: &[u8], at_ms: i64) -> std::io::Result<Option<PathBuf>>
```

`store_in(home, payload)` becomes `store_at(home, payload, <SystemTime::now() in epoch ms>)`; never `CCTOP_FAKE_NOW`, since the payload's mtime is real time too.

- [ ] **Failing tests** in `status::tests`, each with its own temporary home, removed at the end. Helper `payload(pct: f64) -> String` = `PAYLOAD` with the five-hour percentage replaced.
  - `the_shim_keeps_the_last_half_hour`: `store_at` with 40 % at `T`, 41 % at `T+60_000`, 42 % at `T+31*60_000` → `read_series` is `[(T+60_000, 41.0), (T+31*60_000, 42.0)]` and `<id>.json` is byte for byte the last payload.
  - `a_repeated_percentage_is_kept_once_a_minute`: 62 % at `T`, `T+1_000`, `T+59_999`, `T+60_000`, then 63 % at `T+60_001` → `[(T, 62.0), (T+60_000, 62.0), (T+60_001, 63.0)]`.
  - `a_payload_without_limits_leaves_the_series`: after one sample, a payload without `rate_limits` → `<id>.json` replaced, `read_series` unchanged; without any sample no `.5h.json` exists.
  - `a_broken_series_file_starts_over`: `not json` in the file → `read_series` is empty, the next `store_at` writes one sample, `Ok`.
  - `a_series_that_cannot_be_written_does_not_stop_the_payload`: a directory stands at `series_path` → `store_at` is `Ok(Some(_))` and the payload is stored.
  - `a_watcher_made_late_knows_what_an_early_one_knows`: one `Watcher` polled after each of five `store_at` calls (40, 45, 50, 55, 60 % at `now-4 min … now`; after each call set the payload's mtime to that time + 7 ms with `File::set_modified`), a second made after the last. `early.series_5h == late.series_5h`, length 5, and `metrics::limits::exhaustion(&late.series_5h, now)` is `now + 8 min` (±1 ms).
  - `without_a_series_file_a_watcher_collects_its_own`: payloads written with `std::fs::write` alone (as an older shim did), three percentages with later mtimes → `series_5h.len() == 3`.
- [ ] Run `cargo test status::tests`; they fail (the functions are missing: add stubs returning `Vec::new()`/`false` to see them fail on assertions).
- [ ] **Implement.**
  - `note_5h`: skip when the last kept sample has the same percentage and `at_ms - last.0 < SAME_PCT_MS`; else `retain(|(t, _)| *t >= at_ms - FIT_WINDOW_MS && *t <= at_ms)` (a clock set back drops the future) and push.
  - `store_at`: parse and check the id as today, create the folder; when the payload has `rate_limits`, read the series, `note_5h`, and when kept write it through `<id>.5h.tmp<pid>` and a rename, its error swallowed. **Then** write the payload as today: a reader that sees the new payload finds the series that belongs to it.
  - `Watcher::poll`: when the payload has `rate_limits`, take `read_series(&self.path)` as the series if it is not empty and its last time is not before the one in memory; then `note_5h(&mut self.series_5h, s.at_ms, pct)`. Change the doc of `series_5h` from "last 24 h" to the fit window. `poll` still returns early on an unchanged mtime, so the second file is read only with a new payload.
- [ ] `cargo test status::` passes, `shim_adds_under_three_milliseconds` and `store_and_watch_roundtrip` unchanged among them.
- [ ] Commit: `Status line: the shim keeps the last half hour of the 5-hour limit (#109)`.

## Task 2: one projection for every surface

**Files:** `src/ui/state.rs`, `src/ui/panels/limits.rs`, `src/clock.rs`.

**Signature:** `fn settle_pace(&mut self)` on `State` (private).

```rust
/// When the 5-hour limit runs out at the pace of the samples: the line fitted
/// at the newest one, so the moment moves only with a new sample. None for a
/// session that ended, or once that sample is as old as the fit's window.
fn settle_pace(&mut self) {
    let Some(&(newest, _)) = self.limits_series_5h.last() else { return };
    let fresh = self.clock_moves()
        && self.minute_ms() - newest < crate::metrics::limits::FIT_WINDOW_MS;
    let ex = fresh
        .then(|| crate::metrics::limits::exhaustion(&self.limits_series_5h, newest))
        .flatten();
    // `active` as `apply_status` computes it today
    if let Some(l) = self.limits.as_mut() { /* both fields */ }
}
```

- [ ] **Failing tests** in `ui::state::tests`. Helper `rising(newest: i64) -> Vec<(i64, f64)>`: ten samples a minute apart, 51 % … 60 %, the last at `newest` (runs out at `newest + 40 min`). Helper sample: `Sample::parse` of a payload with both limits, a reset 4 h after `newest`, `at_ms = newest`.
  - `the_pace_moves_only_with_a_sample`: `clock_override = true`; `set_clock(newest + 1_000)`, `apply_status`, note `exhaustion_ms`; after `set_clock` at `+10 s`, `+61 s`, `+10 min`, `+29 min` it is the same number, equal to `newest + 40 min` ±1 ms.
  - `an_old_pace_goes_at_a_minute`: the same state after `set_clock(newest + 31 min)` → `exhaustion_ms` and `exhaustion_in_active_hours` are `None`, `five_hour_pct` is still 60, and `advisor::rules` A13 gives `None`; a new sample brings it back.
  - `an_ended_session_has_no_pace`: `alive = false`, no override, `ended_at_ms = newest + 1_000` → `None` after `apply_status` and after `set_clock`.
  - `the_usual_hours_count_whenever_the_baseline_was_read`: `apply_status` first (`exhaustion_in_active_hours` is `None`), then `baseline` with one peak hour 12 hours from `fmt::local_hour(ex)`, then `set_clock` → `Some(false)`. This is `load::Session::complete`'s order.
  - `a_projection_set_by_hand_stays`: `limits_series_5h` empty, `exhaustion_ms = Some(5)` → still `Some(5)` after `set_clock` (the rule witnesses rely on it).
- [ ] In `ui/panels/limits.rs`, change `gauges_countdown_projection_and_other_sessions`: `clock_override = true` first, then `set_clock(now)` with `now` the fixture's clock; call `app.state.set_clock(now)` after each change of `limits_series_5h`. Its assertions stay as they are. Add `the_panel_says_what_the_tip_says`: `exhaustion_ms = Some(now + 600_000)` and an empty series → the panel contains `exhausted in 10:00`.
- [ ] Run them and see them fail, then **implement**: move the projection out of `apply_status` into `settle_pace`, call it there and as the last statement of `set_clock`; the panel matches on `l.exhaustion_ms`.
- [ ] `clock::FIELDS`: the pace goes at a minute without new data. Add, with a comment saying so, `Step::Minute`: `summary` `limits.exhaustion_ms.**` and `limits.exhaustion_in_active_hours`; `overview` `page.limits`, `page.limits_short`, `page.limits_level`. `coach` and `advice` words, lights and `page.waiting` are listed already.
- [ ] `cargo test ui:: clock:: advisor:: coach` (separate runs, cargo takes one filter) and `cargo test --test clock_steps --test query_compat` pass, `tests/query_compat.pins` and the snapshots untouched.
- [ ] Commit: `Limits: one projection for the panel, the tip and the query, fixed between samples (#109)`.

## Task 3: `serve`, `query` and `run` say the same

**Files:** `tests/serve.rs`, `tests/tui_pty.rs`. Written before Task 1 is implemented if done by one person; both must be shown red on the base (`git worktree add` in the scratch folder, or before the first implementation commit) and green after Task 2.

- [ ] `tests/serve.rs`: `a_rising_five_hour_limit_gives_the_tip`. Uses `Live::new(now)` (fake clock, live registry entry). The transcript is three finished turns on a small context written by the test (user line, assistant line with `claude-opus-5` and `end_turn`, `turn_duration`), the last two minutes before `now`, so no other tip fires. Order:
  1. engine started, `want` hidden, `poll` → `answers.coach.page.tip.title == "Nothing to do right now"`.
  2. `.5h.json` with ten samples a minute apart, 51 … 60 %, the last at `now - 1_000`; then the payload with 60 %, a reset 4 h after `now`, its mtime set to `now - 990`.
  3. `poll` → `coach.nudge.rule == "A13"`, tip title `Slow down before the 5-hour limit`, `summary.limits.exhaustion_ms.value` within 2 ms of `now - 1_000 + 40 min`.
  4. The held answers equal `live.fresh()` for every verb: polling says the same, words and numbers.
  5. The payload again with 61 % appended to the series, `poll` → the value moves, and equals `fresh` again.
  (Check the exact JSON path of the rule's id in `query coach` first; the tip's title is the assertion that counts.)
- [ ] `tests/tui_pty.rs`: `a_rising_five_hour_limit_gives_run_serve_and_query_one_tip`, under `SERIAL`, real clock. Home with a registry entry naming the test's pid, a fresh `baseline.json` (so nothing is started in the background), the transcript above with times just before now. One `cctop serve` child (a small guard struct that closes stdin and waits on drop), one `Pty` with `run --session <id>` at 160×60. Then four samples through the **real shim**, `cctop statusline-shim` with the payload on stdin: 45, 50, 55, 60 %, 1.2 s apart. Then:
  - `run`: press `c`, the `screen()` contains `Slow down before the 5-hour limit`;
  - `serve`: a `poll` with `fresh` → that tip title and rule A13;
  - `query coach`: the same title and rule, before and after `run` has quit.
  To show that neither depends on `run` or its advisor file, three samples (30, 35, 40 %) go through the shim **before** the `Pty` starts, and `serve` and `query` are asked then too: same title and rule.
  On the base only the `run` line holds: record that output in the commit body.
- [ ] `cargo test --test serve --test tui_pty --test mcp_kept --test query_round` pass, under `caffeinate -s -i`.
- [ ] Commit: `Tests: a rising 5-hour limit gives run, serve and query one tip (#109)`.

## Task 4: the new file is swept

**Files:** `src/spool_sweep.rs`.

- [ ] **Failing test** `old_limit_samples_are_pruned`: `status/s1.5h.json` 8 days old, `status/s2.5h.json` 6 days old, `status/s1.json` 8 days old → `sweep` returns `pruned: 1`; only the first is gone.
- [ ] **Implement:** in `sweep`, delete files in `home/status` whose name ends in `.5h.json` and whose `age_ms` is over `PRUNE_AFTER_MS`. Say so in the module doc.
- [ ] Commit: `Sweep: samples of the 5-hour limit go after seven days (#109)`.

## Task 5: the real pane

**Files:** `scripts/pane_e2e.py`, `Makefile`, `CLAUDE.md`.

The harness shows a fixture file, which has no session id and so no status line. `Pane` gets `registered=False`; with `True` the session copy is named `<uuid4>.jsonl` and `home/.claude/sessions/<pid>.json` names it with the harness's own pid, `cwd` the work folder, `status` `idle`. `load::resolve` finds a transcript path through the registry by its stem, so cctop reads it as a live session. Method `pane.status(pct, resets_in_s=4*3600)` runs the real `cctop statusline-shim` with `HOME` and `CCTOP_HOME` of the pane.

- [ ] `check_pace(tree, binary, feed) -> (said, problems)`, `feed` `engine` or `poll` (`CCTOP_PANE_ENGINE=off`), one pane at a time, 180 columns, cells. The session: three finished turns as in Task 3.
  1. Click `Coach`: `Nothing to do right now` is on screen (else the check proves nothing).
  2. Three samples (50, 55, 60 %), 1.2 s apart. Within 30 s `Slow down before the 5-hour limit` is in the pane's body, with `60 % of the 5-hour limit is used.`
  3. The tip's title on screen is `cctop query coach`'s `page.tip.title` for the same home.
  4. The marker's feed is `feed`; no broken lines in the debug log; nothing written to the transcript; `cctop` calls in `calls.log` over the next 30 s no more than the feed's own cadence allows (engine: none; poll: at most `30 / IDLE_POLL_S + 1`).
- [ ] Add `pace` to the choices, `main`, the module doc, `make check-pane` and the `make check-pane` line in `CLAUDE.md`.
- [ ] Run with the base binary (`--bin` of a release build of the base): `FAIL`, no tip, with both feeds. With the new one: `ok` with both.
- [ ] Commit: `Harness: a rising 5-hour limit in the real pane (#109)`.

## Task 6: docs

- [ ] `src/metrics/registry.rs`, `limit_exhaustion`: the formula says the last 30 min **up to the newest sample**; the caveat adds that `cctop statusline-shim` keeps the samples (`~/.cctop/status/<session>.5h.json`), and that there is no projection for an ended session or when the newest sample is over 30 min old. Regenerate: `cctop metrics --md > docs/metrics.md`, `cctop metrics --readme README.md`, `make site`. Commit only files whose content moved for this reason.
- [ ] `README.md`, "How it works", the status-line bullet: the shim also keeps the 5-hour percentages of the last 30 minutes, times and numbers only, deleted after 7 days.
- [ ] `docs/verification/pane.md`, item 90, **The tip to slow down in the pane** (#109). Setup: an account with a 5-hour limit, `cctop install` done, `/cctop-pane coach` beside a session that works hard. Expected: when `cctop run` in another terminal says "Slow down before the 5-hour limit", the pane's Coach page says it within 10 s, and a pane opened only then says it at once. `Result: pending`.
- [ ] Commit: `Docs: where the pace of the 5-hour limit comes from (#109)`.

## Final checks

Run on the last commit, release build first, under `caffeinate -s -i`:

- [ ] `make check`, then `npm test`, `npm run typecheck`, `claude plugin validate --strict ./plugin`.
- [ ] `python3 scripts/pane_e2e.py pace`, `check`, `coach`, and `quiet` against the base binary and the new one: the same number of renders and queries.
- [ ] `git diff --stat 4d42518 -- plugin crates src/serve.rs src/load.rs src/attach.rs src/tail.rs tests/query_compat.pins` is empty.
- [ ] No `cctop-*` folders of these runs left in the temp directory; `~/.cctop` untouched (no `.5h.json` there from a test).

## Definition of done

| "Done when" (#109) | Proof |
|---|---|
| The cause is confirmed here | "The cause" above, with the run of all three surfaces on the base. The text for the ticket is that section; posting it is the caller's |
| A test feeds a rising 5-hour limit to `serve` and gets the same tip as `cctop run` | `a_rising_five_hour_limit_gives_run_serve_and_query_one_tip` (real shim, real `run`, real `serve`); numbers exact in `a_rising_five_hour_limit_gives_the_tip`; in the real pane `pane_e2e.py pace` |
| Polling with `cctop query` gives the tip too | the `query` assertions in both tests, `pane_e2e.py pace` with `poll`, and `query` asked with no `run` ever started |
| Nothing else reads Claude Code's files more often (#72) | the reader's files and cadence are not in the diff; the one new read is cctop's own `.5h.json`, once per load or per new payload; `the_pace_moves_only_with_a_sample`; `clock_steps`; `quiet` counts equal to the base; `pace` step 4 |

**Only a person can confirm:** live check 90, with a real account's limit.

**Not covered:** a pane beside a Claude Code whose status line does not run the shim: there are no limits at all then, as today. After an update the series starts with the next status line, so the tip needs three kept samples once.
