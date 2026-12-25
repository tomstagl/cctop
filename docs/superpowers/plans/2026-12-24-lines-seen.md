# `lines_seen` Counts Each Line Once in the TUI: Implementation Plan (issue #104)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development to implement this plan. The failing tests come first.

**Goal:** a transcript line fed through `App::feed` raises `State::lines_seen` by one, as it does in `load.rs`.

**Architecture:** `State::apply` is the only place that counts. `App::feed` and the resume path in `App::toggle_pause` pass the line to the sink and count nothing.

**Spec:** issue #104; rules for every ticket in #66.

## Global constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `e901aa0dca063044ba5b0b657d16207dc7ac3aac`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call; the harness is the only way to run it. Never touch `~/.claude` or `~/.cctop`. Kill only processes you started. Remove the temporary folders you made.
- No local paths, session ids or email in commits. This plan holds a local path: leave it uncommitted, like the plans beside it.
- Long checks under `caffeinate -s -i`, `make check` and `npm test` one after the other.

## What the base does

- `State::apply` (`src/ui/state.rs`, line 2430) ends with `self.lines_seen += 1`, with no early return before it.
- `App::feed` (`src/app.rs`, line 552) and `App::toggle_pause` (line 561, the lines buffered while paused) add one more after calling the sink. The sink of `cctop run` (`src/main.rs`, line 625) is `state.apply(line)`, so each line counts twice.
- `load::Session::read_lines` calls `told.apply(&line)` only: once.
- Every line of the TUI comes through these two places: `pull_lines` (live) and `attach_headless_prefix` (headless) both call `feed`.
- Both paths split the file with the same `tail::read_lines`, so N is the same: blank and unreadable lines are left out in both.

Who reads the number:

| Reader | Effect of the double count |
|---|---|
| `State::set_clock`, `State::settled` (`ShownClock.seen`) | compares with its own earlier value (`<=`, `==`); one step per line still invalidates the settled clock |
| `load::GitLines::{read, due}` | compares for a change only; the TUI calls only `read` |
| `load::Session::read_lines` (`--lines`) | the load path, already right |

No surface prints `lines_seen` (not the TUI, not `query`, `mcp` or the pane). So nothing on screen moves with this fix, and no snapshot, fixture or pin may change. If one does, stop and find out why.

## Riskiest assumption, already tested

That no test and no sink relies on `feed` counting. Tests and fix below were built in a scratch copy of the base:

- without the fix both tests fail: `a_fed_line_counts_once_as_in_a_load` with 2 against 1 on the first line, `pause_buffers_and_resume_applies` with 6 against 3;
- with it: `cargo test --workspace` 1227 passed, 0 failed (1226 on the base plus the new one), no snapshot or generated file moved, fmt and clippy clean.

One existing test did rely on it: `pause_buffers_and_resume_applies` has a sink that only counts calls and still asserts `lines_seen == 3`. Its sink must also apply the line, as the real one does. The other sinks that do not apply never look at the count above 0.

## Files

| File | Change |
|---|---|
| `src/app.rs` | two increments removed, three doc comments, one new test, one changed test |

No new function, no changed signature: `pub fn feed(&mut self, line: Line)` and `fn toggle_pause(&mut self)` stay. Not changed: `src/ui/state.rs`, `src/load.rs`, `plugin/`, generated files.

### Task 1: One place counts

- [ ] **Step 1, the failing tests.** In `mod tests` of `src/app.rs`.

In `pause_buffers_and_resume_applies`, replace the line that builds `a`; every assertion stays:

```rust
        let mut a = App::new(
            Vec::new(),
            Box::new(move |l, s: &mut State| {
                c2.set(c2.get() + 1);
                s.apply(l);
            }),
        );
```

After it, before `refresh_bounds_toast_and_quit`:

```rust
    /// #104: `State::apply` counts a line, the feed does not count it again,
    /// so `cctop run` has the count the query and the pane have.
    #[test]
    fn a_fed_line_counts_once_as_in_a_load() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let lines = crate::transcript::parse_file(&path).unwrap();
        let n = lines.len();
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let loaded = crate::load::state_from(&path, info).lines_seen;
        assert_eq!(loaded, n);
        let mut a = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
        for (i, line) in lines.into_iter().enumerate() {
            a.feed(line);
            assert_eq!(a.state.lines_seen, i + 1);
        }
        assert_eq!(a.state.lines_seen, loaded);
    }
```

- [ ] **Step 2, see them fail:** `cargo test --lib -- app::tests::pause app::tests::a_fed`. Expected: 2 failed, `left: 2, right: 1` and `left: 6, right: 3`.

- [ ] **Step 3, the fix.** Remove `self.state.lines_seen += 1;` from `feed` and from the loop in `toggle_pause`. The doc line of `feed` sits above `pull_lines` today; move it to `feed`:

```rust
    /// Feed one transcript line; buffered while paused. The sink counts it
    /// (`State::apply`).
    pub fn feed(&mut self, line: Line) {
        if self.state.paused {
            self.buffered.push(line);
            self.state.paused_pending = self.buffered.len();
        } else {
            (self.sink)(&line, &mut self.state);
        }
    }
```

and in `toggle_pause`:

```rust
            for line in std::mem::take(&mut self.buffered) {
                (self.sink)(&line, &mut self.state);
            }
```

The comment of the field `App::sink` becomes `/// Applies a transcript line to every collector, and counts it.`

- [ ] **Step 4, see them pass:** the command of step 2, 2 passed. `grep -rn "lines_seen += 1" src` names `src/ui/state.rs` alone.

- [ ] **Step 5, commit** `src/app.rs` only: `TUI: a transcript line counts once in lines_seen (#104)`, with the session's attribution lines.

### Task 2: The checks of every ticket

- [ ] `caffeinate -s -i make check`: expected 1227 passed, 0 failed.
- [ ] `caffeinate -s -i npm test` and `npm run typecheck`. The plugin is untouched: a failure here is not from this ticket. The 100 ms chart test and the team test (#45) are flaky under load; rerun them alone first.
- [ ] `cargo build --release`, then `caffeinate -s -i python3 scripts/pane_e2e.py check --only '140 cells'`: ok. One size is enough, the pane does not go through `App::feed`; this only shows that the build still serves it.
- [ ] `git status --short`: no tracked file changed after the commit, no `*.snap.new`.

## How each "Done when" line is proven

| Done when | Proof |
|---|---|
| Feeding N lines through `App::feed` gives `lines_seen == N` | `a_fed_line_counts_once_as_in_a_load`: the count is right after every one of fixture B's lines, and N at the end |
| the same as `load::state_from` on that file | the same test: `loaded == n` and `a.state.lines_seen == loaded` |
| (from "Do") the lines read while paused | `pause_buffers_and_resume_applies`: one line fed, two buffered, 3 after resuming |
| (from "Do") counted in one place | the grep of step 4 |

Live terminal: nothing visible changes, so there is no item for `docs/verification/pane.md`.
