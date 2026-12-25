# An Ended Session's Clock Stands at Its Last Line: Implementation Plan (issue #107)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development to implement this plan task by task. Every task writes its failing tests first.

**Goal:** `cctop run` on an ended session shows the clock of the transcript's last line, so its cache time, spend forecast and `ENDED` time are the ones `cctop query` answers.

**Architecture:** One rule in one place: `State::note_end()` sets `ended_at_ms` to the newest line read, for a session that is not alive. It is called after every read that may bring lines, not once. The three copies of the rule (liveness hook, headless attach, `load::Session::complete`) become calls to it.

**Tech stack:** Rust only. No dependency, no change under `plugin/`, no generated file moves.

**Spec:** issue #107; rules for every ticket in #66.

## Global constraints

- Worktree `/Users/tom/code/cctop/.claude/worktrees/fluid`, branch `fluid-0.12.0`, base `183c72991574e523a38efa7baa876f2fd174a4dc`. Local commits only: no push, no PR, nothing posted to GitHub.
- Never start Claude Code with a login or a model call; the harness is the only way to run it, at most two panes at once. Never touch `~/.claude` or `~/.cctop`. Kill only processes you started; remove temporary folders you made.
- No local paths, session ids or email in commits. Commit subjects in prose, ending with the session's attribution lines.
- Long and timing checks under `caffeinate -s -i`, one after the other.

## What the base does

- `run_loop` (`src/app.rs`) calls `pull_lines()`, then `collect()` every 250 ms. The tailer reads on its own thread, so a pass takes whatever is parsed so far.
- The liveness hook (`src/attach.rs`, in `attach`) sets `ended_at_ms = last_line_at_ms` only while it `is_none()`. The first collect that sees a line freezes the clock there.
- `load::Session::complete` (`src/load.rs`) sets it after the whole read, so `query`, `mcp`, `serve` and the pane are right.
- Seen in a pseudo-terminal, three runs of three, debug build, fixture T: run says `ENDED 11:53`, `warm 21h03 left of a 1h entry`; query says `ENDED 07:57`, `warm 59m`.
- A second way to the same difference: a session that ends **while watched** gets `ended_at_ms = now_ms` from `SessionInfo::refresh_alive`, never its last line. `query` answers with the last line. The same call fixes it. The header's `ENDED` time then is the last line's, not the moment the process was seen gone, as `query` says today.
- Lines read while paused (`p`) reach the state in `App::toggle_pause`, not in `pull_lines`.

## Riskiest assumption, already tested

About 40 tests set `ended_at_ms` by hand after a headless attach to choose a clock, so moving the rule into `State::apply` or `set_clock` could override them. Explicit calls do not. The whole change below was built in a scratch copy of the base: fmt and clippy clean, the whole test suite green except `this_repo_has_a_branch_and_nowhere_has_none`, which needs a git checkout and the copy was none. With the old behaviour put back, all four unit tests and the terminal test fail.

## Files

| File | Change |
|---|---|
| `src/ui/state.rs` | new `pub fn note_end(&mut self)`; comments of `ended_at_ms` and `refresh_alive` |
| `src/attach.rs` | liveness hook and `attach_headless_prefix` call it; four tests |
| `src/app.rs` | `pull_lines` calls it after its batch, `toggle_pause` after the buffered lines |
| `src/load.rs` | `Session::complete` calls it (same result as today) |
| `tests/tui_pty.rs` | `screen`, `query`, one end-to-end test |

Why also in `pull_lines`: a line is drawn on the next pass, up to 250 ms (2 s at the slowest setting) before the hook runs again, and the alerts and rules run on that frame.

### Task 1: The end follows the last line read

- [ ] **Tests first**, in `src/attach.rs`:

```diff
@@ -607,5 +603,103 @@
         let mut state = busy_state();
         refresh_own_status(&mut state, &[], None);
         assert_eq!(state.session.status, SessionStatus::Busy);
+    }
+
+    /// A transcript read a part at a time, as a large one is by the tailer.
+    struct Parts(std::collections::VecDeque<Vec<crate::transcript::Line>>);
+    impl LineSource for Parts {
+        fn drain(&mut self) -> Vec<crate::transcript::Line> {
+            self.0.pop_front().unwrap_or_default()
+        }
+    }
+
+    fn in_parts(name: &str, parts: usize) -> (PathBuf, App) {
+        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
+            .join("fixtures")
+            .join(name);
+        let mut app = App::new(Vec::new(), Box::new(|l, s: &mut State| s.apply(l)));
+        attach(&mut app, &path, SessionInfo::from_fixture(&path), false);
+        let lines = crate::transcript::parse_file(&path).unwrap();
+        let size = lines.len().div_ceil(parts);
+        let parts = lines.chunks(size).map(<[_]>::to_vec).collect();
+        app.sources.push(Box::new(Parts(parts)));
+        (path, app)
+    }
+
+    #[test]
+    fn an_ended_session_read_in_parts_ends_at_its_last_line() {
+        let (path, mut app) = in_parts("session-b.jsonl", 4);
+        app.collect();
+        let mut ends = Vec::new();
+        while app.pull_lines() {
+            let s = &app.state;
+            assert_eq!(s.session.ended_at_ms, s.last_line_at_ms);
+            assert_eq!(s.clock_ms(), s.last_line_at_ms.unwrap());
+            ends.push(s.session.ended_at_ms);
+            app.collect();
+        }
+        assert_eq!(ends.len(), 4);
+        assert!(ends.windows(2).all(|w| w[0] < w[1]), "{ends:?}");
+        let query = crate::load::state_from(&path, SessionInfo::from_fixture(&path));
+        assert_eq!(app.state.session.ended_at_ms, query.session.ended_at_ms);
+    }
+
+    #[test]
+    fn an_ended_session_reads_as_the_query_does() {
+        for name in ["session-b.jsonl", "session-r.jsonl", "session-t.jsonl"] {
+            let (path, mut app) = in_parts(name, 3);
+            app.collect();
+            while app.pull_lines() {
+                app.collect();
+            }
+            let query = crate::load::state_from(&path, SessionInfo::from_fixture(&path));
+            let cache = |s: &State| {
+                let c = s.cache_clock().unwrap();
+                (c.remaining_ms, c.approx, s.cache_expires_at_ms())
+            };
+            assert!(cache(&query).0 > 0, "{name}: a cache time to compare");
+            assert_eq!(cache(&app.state), cache(&query), "{name}");
+            let spend = |s: &State| {
+                let v = crate::query::overview(s, 60);
+                (
+                    v["charts"][1]["figure"].clone(),
+                    v["charts"][1]["spec"]["forecast"].clone(),
+                )
+            };
+            assert!(spend(&query).1.is_object(), "{name}: a forecast to compare");
+            assert_eq!(spend(&app.state), spend(&query), "{name}");
+        }
     }
+
+    #[test]
+    fn a_session_that_ends_while_watched_ends_at_its_last_line() {
+        let (_, mut app) = in_parts("session-b.jsonl", 2);
+        app.state.session.alive = true;
+        app.state.session.pid = Some(4_194_000);
+        assert!(app.pull_lines());
+        assert_eq!(app.state.session.ended_at_ms, None, "still running");
+        app.collect();
+        assert!(!app.state.session.alive);
+        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
+        // What it wrote last is read after its process was seen gone.
+        let before = app.state.session.ended_at_ms;
+        assert!(app.pull_lines());
+        assert!(app.state.session.ended_at_ms > before);
+        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
+    }
+
+    #[test]
+    fn lines_read_while_paused_move_the_end_when_shown() {
+        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
+        let (_, mut app) = in_parts("session-b.jsonl", 2);
+        app.pull_lines();
+        let half = app.state.session.ended_at_ms;
+        let p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
+        app.handle_key(p);
+        assert!(app.pull_lines());
+        assert_eq!(app.state.session.ended_at_ms, half);
+        app.handle_key(p);
+        assert!(app.state.session.ended_at_ms > half);
+        assert_eq!(app.state.session.ended_at_ms, app.state.last_line_at_ms);
+    }
 }
```

  | Test | Asserts |
  |---|---|
  | `an_ended_session_read_in_parts_ends_at_its_last_line` | four parts: after each `pull_lines`, before the next collect, `ended_at_ms` and `clock_ms()` are the newest line's time; the end moves four times; the last one is `load::state_from`'s |
  | `an_ended_session_reads_as_the_query_does` | fixtures B, R, T in three parts: cache time left, its `≈`, its expiry, and the spend chart's figure and forecast equal the query's |
  | `a_session_that_ends_while_watched_ends_at_its_last_line` | alive: no end; process gone: the last line, not now; a line read afterwards moves it |
  | `lines_read_while_paused_move_the_end_when_shown` | paused: the end stays with what is shown; resumed: the last line at once, without a collect |

- [ ] Run `cargo test --lib attach::`. Expected: these four fail. The first with `left: None`; the second with about 37 million ms of cache left instead of 3596352.
- [ ] **Then the code.** `src/ui/state.rs`:

```diff
@@ -2207,6 +2207,15 @@
         .max()
     }
 
+    /// An ended session's clock stands at its last line, however many were
+    /// read so far: called again after every read that may bring more.
+    /// Without a line that has a time, the end stays where it was.
+    pub fn note_end(&mut self) {
+        if !self.session.alive && self.last_line_at_ms.is_some() {
+            self.session.ended_at_ms = self.last_line_at_ms;
+        }
+    }
+
     /// Whether the clock moves: a live session, or a fixture read at a
     /// chosen moment (`clock_override`).
     pub fn clock_moves(&self) -> bool {
```

  `src/attach.rs`:

```diff
@@ -48,9 +48,7 @@
     app.tick_hooks.push(Box::new(move |state: &mut State| {
         let before = (state.session.alive, state.session.ended_at_ms);
         state.session.refresh_alive(state.now_ms);
-        if !state.session.alive && state.session.ended_at_ms.is_none() {
-            state.session.ended_at_ms = state.last_line_at_ms;
-        }
+        state.note_end();
         let mut changed = before != (state.session.alive, state.session.ended_at_ms);
         // Every 5 s, and at once for a file edited for the first time.
         let is_due =
@@ -457,9 +455,7 @@
         &app.state.workflow_journals,
         &[],
     );
-    if app.state.session.ended_at_ms.is_none() && !app.state.session.alive {
-        app.state.session.ended_at_ms = app.state.last_line_at_ms;
-    }
+    app.state.note_end();
     app.state.team = crate::load::load_team(transcript, &app.state);
     if let Some(t) = app.state.team.as_mut() {
         t.note_idle_from_spools(
```

  `src/app.rs`:

```diff
@@ -539,6 +539,7 @@
         for line in batch {
             self.feed(line);
         }
+        self.state.note_end();
         any
     }
 
@@ -560,6 +561,7 @@
                 self.state.lines_seen += 1;
             }
             self.state.paused_pending = 0;
+            self.state.note_end();
         }
     }
 
```

  `src/load.rs`:

```diff
@@ -361,9 +361,7 @@
         if let Some(teams) = crate::agents::teams_dir() {
             state.teammates = crate::agents::teammates(&teams, &state.session.session_id);
         }
-        if !state.session.alive {
-            state.session.ended_at_ms = state.last_line_at_ms;
-        }
+        state.note_end();
         state.team = read_team(&mut self.team, &transcript, &state);
         if let Some(t) = state.team.as_mut() {
             t.note_idle_from_spools(
```

- [ ] Comments in `src/ui/state.rs`: the field `ended_at_ms` is "The time of the last line read, once the session is not alive (`State::note_end`); when it was seen ended, for a transcript without a timed line." `refresh_alive`: "on the first miss, stop the clock at `now_ms` until `State::note_end` puts it at the last line."
- [ ] `cargo test --lib` passes. Commit: `TUI: an ended session's clock stands at its last line (#107)`. Say in the body that a session ending while watched now shows its last line's time as well.

### Task 2: The same in a real terminal

- [ ] Add to the end of `tests/tui_pty.rs`:

```diff
@@ -425,4 +425,129 @@
     eprintln!("second draw at 2000 ms: {slow:?}, at 100 ms: {fast:?}");
     assert!(slow >= Duration::from_millis(1_500), "{slow:?}");
     assert!(fast <= Duration::from_millis(600), "{fast:?}");
+}
+
+/// The screen `bytes` leave behind, as text rows: cursor moves, whole-screen
+/// clears and printed characters, every one a cell wide.
+fn screen(bytes: &[u8], cols: usize, rows: usize) -> Vec<String> {
+    let mut cells = vec![vec![' '; cols]; rows];
+    let (mut x, mut y) = (0, 0);
+    let text = String::from_utf8_lossy(bytes);
+    let mut chars = text.chars();
+    while let Some(c) = chars.next() {
+        if c != '\x1b' {
+            if !c.is_control() && y < rows && x < cols {
+                cells[y][x] = c;
+                x += 1;
+            }
+            continue;
+        }
+        if chars.next() != Some('[') {
+            continue;
+        }
+        let mut params = String::new();
+        let end = loop {
+            match chars.next() {
+                Some(c) if c.is_ascii_alphabetic() => break c,
+                Some(c) => params.push(c),
+                None => return cells.iter().map(|r| r.iter().collect()).collect(),
+            }
+        };
+        match end {
+            'H' => {
+                let mut at = params.split(';').map(|p| p.parse::<usize>().unwrap_or(1));
+                y = at.next().unwrap_or(1) - 1;
+                x = at.next().unwrap_or(1) - 1;
+            }
+            'J' => cells = vec![vec![' '; cols]; rows],
+            _ => {}
+        }
+    }
+    cells.iter().map(|r| r.iter().collect()).collect()
 }
+
+/// `cctop query <verb>` on `session`, with the run's own HOME.
+fn query(home: &Path, verb: &str, session: &Path) -> serde_json::Value {
+    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
+        .args(["query", verb, "--session"])
+        .arg(session)
+        .env_clear()
+        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
+        .env("HOME", home)
+        .env("XDG_CONFIG_HOME", home)
+        .env("CLAUDE_CONFIG_DIR", home)
+        .output()
+        .unwrap();
+    assert!(
+        out.status.success(),
+        "{}",
+        String::from_utf8_lossy(&out.stderr)
+    );
+    serde_json::from_slice(&out.stdout).unwrap()
+}
+
+/// #107: an ended session large enough to be read in several steps shows
+/// the cache time and the forecast `cctop query` answers.
+#[test]
+fn an_ended_session_shows_the_querys_cache_time_and_forecast() {
+    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
+    const SIZE: (u16, u16) = (200, 100);
+    let session = fixture("session-t.jsonl");
+    let home = temp_home();
+    let row = |rows: &serde_json::Value, needle: &str| {
+        let text = |r: &serde_json::Value| -> String {
+            let segs = r.as_array().unwrap().iter();
+            segs.map(|s| s["text"].as_str().unwrap()).collect()
+        };
+        let rows: Vec<String> = rows.as_array().unwrap().iter().map(text).collect();
+        let found = rows.iter().find(|r| r.contains(needle));
+        found
+            .unwrap_or_else(|| panic!("no {needle}: {rows:?}"))
+            .trim()
+            .to_string()
+    };
+    let dashboard = query(&home, "dashboard", &session);
+    let bodies = dashboard["bodies"].as_array().unwrap();
+    let body = |id: &str| &bodies.iter().find(|b| b["id"] == id).unwrap()["rows"];
+    let ended = dashboard["header"]["line"].as_str().unwrap();
+    let ended = ended
+        .split(" · ")
+        .find(|p| p.starts_with("ENDED "))
+        .unwrap()
+        .to_string();
+    let cache = row(body("cache"), "left of a 1h entry");
+    let burn = row(body("cost"), "burn ");
+    let figure = query(&home, "overview", &session)["charts"][1]["figure"]
+        .as_str()
+        .unwrap()
+        .to_string();
+    assert!(figure.contains(" in an hour"), "{figure}");
+
+    let start = Instant::now();
+    let mut pty = Pty::spawn_with(
+        home,
+        &["run", "--session", session.to_str().unwrap()],
+        SIZE.0,
+        SIZE.1,
+        &[("LANG", "en_US.UTF-8")],
+    );
+    pty.settle(Duration::from_secs(5), Duration::from_secs(40));
+    let shown = |keys: &[u8]| {
+        let t = Instant::now();
+        pty.send(keys);
+        pty.wait_output(t, Duration::from_secs(5));
+        pty.settle(Duration::from_secs(1), Duration::from_secs(10));
+        screen(&pty.bytes_since(start), SIZE.0.into(), SIZE.1.into()).join("\n")
+    };
+    for (keys, wants) in [
+        (&b"3"[..], [&ended, &cache]),
+        (b"4", [&ended, &burn]),
+        (b"11", [&ended, &figure]),
+    ] {
+        let screen = shown(keys);
+        for want in wants {
+            assert!(screen.contains(want.as_str()), "no {want:?} in\n{screen}");
+        }
+    }
+    assert!(pty.quit().is_some_and(|s| s.success()));
+}
```

  It runs the real binary on fixture T (3.2 MB) in a pseudo-terminal with its own HOME, rebuilds the screen from the bytes, and looks for the texts `cctop query` gives: the `ENDED` time, body 3's `warm … left of a 1h entry`, body 4's `burn …` row, and the spend figure `… in an hour` of body 1's detail (`1` twice). `LANG` is set because without UTF-8 the TUI draws ASCII.
- [ ] Prove it can fail: put the old `is_none()` block back in the hook and take the two calls out of `src/app.rs`. Expected: `no "ENDED 07:57"`. Restore and run it three times. A fast release build may read the file before the first collect, so the debug build of `cargo test` is the one that shows the bug; the unit tests of Task 1 do not depend on speed.
- [ ] Add a line for it to the list at the top of the file. Commit: `Tests: an ended session in a terminal says what the query says (#107)`.

### Task 3: Prove the whole

Under `caffeinate -s -i`, one after the other:

```
make check
npm run typecheck && npm test
cargo build --release
claude plugin validate --strict ./plugin
python3 scripts/pane_e2e.py check
git status --short
```

- No snapshot, fixture, pin or generated document may change: one that does is a finding, not something to regenerate.
- The team test (#45) and the 100 ms chart test are flaky under load: run them alone before blaming a change.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| A test attaches to an ended session whose transcript is read in more than one step, and the end is the time of the last line | `an_ended_session_read_in_parts_ends_at_its_last_line` |
| `cctop run` and `cctop query` show the same cache time and forecast for an ended session | `an_ended_session_reads_as_the_query_does` (values, three fixtures), `an_ended_session_shows_the_querys_cache_time_and_forecast` (what is on screen, real binary) |

## Not in this ticket

- **The 5-hour limit's "exhausted in".** It is fitted over at least three status-line samples. `cctop query` reads one file once and never has three, so it gives no such projection for any session, ended or not. A TUI that watched the session may show one. That is a difference in the data collected, not in the clock.
- **Alerts and rules while a large file is still loading** run on the part read so far, for live and ended sessions alike. This change gives them the right clock for that part, not the whole file.
- **`CCTOP_FAKE_NOW` with `cctop run`** on an ended session: `query` moves its clock with it, `run` does not. It is a test setting; the tests here leave it unset.
- `lines_seen` counting twice in the TUI is #104. An ended session's clock does not read it.
- Not proven here: Linux and CI. No live-terminal item is added; nothing about the look changes.
