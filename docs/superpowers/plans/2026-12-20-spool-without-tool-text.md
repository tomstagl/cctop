# Hook Spool Without Tool Text Implementation Plan (issue #68)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The hook spool holds only facts cctop reads, spools already on disk are cleaned once their session is over, and old spools are pruned without `cctop run`.

**Architecture:** One function, `hooks::facts`, builds the stored payload from an allowlist per event. It gives the same result for a raw payload and for one already stored, so the same function cleans old spools. A new module `spool_sweep` deletes old spools and rewrites those of ended sessions. `cctop hook` and `cctop run` start it detached, at most once a day. The spool reader recognises a rewritten file, so an open dashboard counts nothing twice.

**Tech Stack:** Rust (MSRV 1.85), serde_json, std. No new dependency.

**Spec:** issue #68 (rules for every ticket: #66).

## Global Constraints

- Branch `ticket-68-spool-text`, base 3ef6b37. Local commits only: no push, no PR.
- Never touch the real `~/.cctop` or `~/.claude`. Every test and script sets its own `HOME` and `CCTOP_HOME`, and removes its temporary folders.
- `cctop hook` always exits 0 and prints nothing.
- No change to `src/ui/state.rs` or to what any surface shows.
- `HookEvent::from_stdin(at: i64, v: Value) -> Option<HookEvent>` keeps its signature: about ten tests in other modules call it.
- Spool format stays: one JSON `HookEvent` per line. Old lines stay readable.
- No local paths, session ids or email in commits. Subjects: `Hooks: … (#68)`.
- Rust 1.85 clippy is older than CI's. Wait for CI before a merge.

## Decisions

1. **Old spools are rewritten, not dropped.** The events of an ended session still give exact tool timings in `cctop query --session <old id>`.
2. **When a session counts as ended:** no live process in a session registry names its id, and either the last event in the spool is `SessionEnd` or the spool has been still for 10 minutes. A live registry entry always wins, because two processes can resume one id. The 10 minutes protect a session cctop cannot see, for example one under another `CLAUDE_CONFIG_DIR`. A session that crashed less than 10 minutes before a sweep waits for the next one.
3. **Running sessions are cleaned by the first daily sweep after they end**, so at most a day later if hooks keep firing. Running spools are not pruned either.
4. **`command` stays only where something reads it:** `PermissionRequest` (the coach's rule) and `PreSkillShellCommand` (the event row), up to 200 characters. Today it is also kept for `PreToolUse`, `PostToolUse` and `PermissionDenied`, where nothing reads it.
5. **`error`, `reason` and a notification's `message` stay, cut to what the event row shows** (60, 60 and 80 characters). Dropping them would change `cctop query events`. For a failed tool, those 60 characters can be the tool's own words. Report this to the maintainer as open, and do not change it here.
6. **A permission suggestion's `ruleContent` is kept whole.** The coach offers it as a rule to apply, and a cut rule would be wrong.
7. The other prose that the old list missed goes too: `compact_summary`, `custom_instructions`, `task_subject`, `task_description`, `command_args`, `error_details`, `session_title`, `session_crons[].prompt`.

#43: `record` already refuses an unsafe id. The rest of #43 is not part of this ticket.

## Review Focus

1. A hook event name cctop does not know, with text nested anywhere, also under a key cctop does know (`"prompt_id": {"x": "text"}`).
2. A rewrite while a dashboard has the spool open: no event twice, none lost, also with half a line pending.
3. A hook that appends between the sweep's read and its rename: the sweep gives up on that file.
4. Two hooks at once: no mixed lines. Two sweeps at once: no harm.
5. `CCTOP_FAKE_NOW` set to a future date must not delete real spools.

## Files

| File | Change |
|---|---|
| `src/hooks.rs` | allowlist, single write, daily trigger in `run_hook`, rewrite-aware `Watcher`; `prune` goes away, `prune_dir` stays |
| `src/spool_sweep.rs` (new), `src/lib.rs` | `sweep`, `cleaned`, `if_due`, `start_daily`, `run` |
| `src/registry.rs` | `live_ids` |
| `src/main.rs` | hidden `spool-sweep` subcommand; `cctop run` calls `start_daily` instead of the two prune calls |
| `tests/spool_sweep.rs` (new) | the real binary end to end |
| `README.md` | the hooks line under "How it works" |

---

### Task 1: One write per event

`record` writes a line and its newline in two calls, so two hooks at once can mix their lines.

- [ ] **Step 1: Failing test** in `hooks::tests`

```rust
#[test]
fn hooks_running_at_once_never_mix_their_lines() {
    let (home, _, mut w) = spool("parallel");
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for i in 0..250 {
                    record(&home, i, &stdin("PreToolUse", Some("t"))).unwrap();
                }
            });
        }
    });
    assert_eq!(w.poll().len(), 2000);
    let _ = std::fs::remove_dir_all(&home);
}
```

Run `cargo test --lib hooks::tests::hooks_running_at_once`. Expected: FAIL with fewer than 2000. Run it five times: if it ever passes on the old code, raise the number of threads.

- [ ] **Step 2: Implement.** In `record`: `let mut line = serde_json::to_string(&ev).ok()?; line.push('\n'); f.write_all(line.as_bytes()).ok()?;`
- [ ] **Step 3:** `cargo test --lib hooks::` passes. Commit `Hooks: an event reaches the spool in one write (#68)`, together with this plan.

### Task 2: An allowlist per event

**Interfaces, private to `hooks` unless marked:**

```rust
/// What cctop keeps of a hook's payload. Built from what is known, never by
/// removing: an event or a field added later is dropped until it is listed here.
/// `facts(facts(x)) == facts(x)`: the sweep runs it over stored payloads.
fn facts(event: &str, tool_name: Option<&str>, raw: &Map<String, Value>) -> Map<String, Value>
/// The fields of `event` copied as they are, when they are scalars.
fn kept(event: &str) -> &'static [&'static str]
/// The free text an event row shows, and how much of it.
fn clipped(event: &str) -> &'static [(&'static str, usize)]
impl HookEvent { pub(crate) fn cleaned(&self) -> HookEvent }  // same event, payload through `facts`
```

- [ ] **Step 1: Failing tests** in `hooks::tests`

```rust
/// Text in every field the contract has text in, and in some it does not have.
fn noisy(event: &str) -> Value {
    let s = "SECRET text";
    serde_json::json!({
        "session_id": "s1", "hook_event_name": event, "tool_name": "Bash", "tool_use_id": "t1",
        "transcript_path": s, "session_title": s, "title": s,
        "tool_input": {"content": s, "deep": [{"x": s}]},
        "tool_response": {"content": s, "stdout": s, "usage": {"input_tokens": 1, "note": s}, "toolStats": {"Read": 4, "x": s}},
        "tool_calls": [
            {"tool_name": "Bash", "tool_use_id": "a", "tool_input": {"command": s}, "tool_response": s},
            {"tool_name": "Read", "tool_use_id": "b", "tool_input": {"file_path": s}, "tool_response": [{"text": s}]},
        ],
        "prompt": s, "last_assistant_message": s, "command_args": s, "error_details": s,
        "task_subject": s, "task_description": s, "custom_instructions": s, "compact_summary": s,
        "requested_schema": {"properties": {"a": {"description": s}}}, "content": {"a": s}, "url": s,
        "attachments": [{"name": s}], "session_crons": [{"id": "c1", "prompt": s}],
        "plugin_notification": {"plugin": s},
        "something_new": {"nested": [{"text": s}]}, "another": s,
        // Known names, wrong shape.
        "prompt_id": {"x": s}, "agent_type": [s], "effort": {"level": {"x": s}}, "source": {"x": s}, "duration_ms": [s],
    })
}

#[test]
fn a_tool_batch_leaves_only_its_number_of_calls() {
    let (home, path, mut w) = spool("batch");
    record(&home, 1, &serde_json::to_vec(&noisy("PostToolBatch")).unwrap()).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
    assert_eq!(w.poll()[0].payload, serde_json::json!({"tool_calls": 2}));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn an_unknown_event_keeps_its_name_and_none_of_its_text() {
    let (home, path, mut w) = spool("unknown");
    let mut v = noisy("SomethingNew");
    v["permission_mode"] = "plan".into();
    record(&home, 1, &serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("SECRET"));
    let ev = &w.poll()[0];
    assert_eq!(ev.event, "SomethingNew");
    assert_eq!(ev.payload, serde_json::json!({"permission_mode": "plan"}));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn no_event_spools_text_and_cleaning_twice_changes_nothing() {
    for event in EVENTS.iter().chain(&["SomethingNew"]) {
        for tool in ["Bash", "Agent"] {
            let mut v = noisy(event);
            v["tool_name"] = tool.into();
            let ev = HookEvent::from_stdin(1, v).unwrap();
            assert!(!serde_json::to_string(&ev).unwrap().contains("SECRET"), "{event}: {ev:?}");
            assert_eq!(ev.cleaned(), ev, "{event}");
        }
    }
}

#[test]
fn a_shown_text_is_kept_as_long_as_its_row() {
    for (event, key, max) in [
        ("PostToolUseFailure", "error", 60),
        ("StopFailure", "error", 60),
        ("PermissionDenied", "reason", 60),
        ("Notification", "message", 80),
    ] {
        let long = "é".repeat(500);
        let mut v = serde_json::json!({"session_id": "s", "hook_event_name": event});
        v[key] = long.clone().into();
        let ev = HookEvent::from_stdin(1, v).unwrap();
        assert_eq!(ev.payload[key], crate::ui::fmt::clip(&long, max).as_str(), "{event}");
    }
}

#[test]
fn a_command_is_kept_only_where_it_is_read() {
    let has = |event: &str| HookEvent::from_stdin(1, serde_json::json!({
        "session_id": "s", "hook_event_name": event, "tool_name": "Bash", "tool_input": {"command": "ls"}
    })).unwrap().payload.get("command").is_some();
    assert!(has("PermissionRequest"));
    for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure", "PermissionDenied", "SomethingNew"] {
        assert!(!has(event), "{event}");
    }
}
```

Add the test that proves "query output unchanged". `old_events(t0)` returns `Vec<HookEvent>` as v0.11.0 wrote them, as literal JSON: the payload with `hook_event_name`, `session_id` and `cwd` in it. One line each for:

- `SessionStart` (source `resume`, `context_tokens`, `seconds_since_last_response`, `estimated_cache_write_usd`) and `UserPromptSubmit` with `prompt_chars`
- `PreToolUse` and `PostToolUse` with `command` and `duration_ms`, and an `Agent` `PostToolUse` with the response facts
- `PermissionRequest` with `command` and `permission_suggestions` (a `setMode` before an `addRules`), then its `PostToolUse`
- `PostToolUseFailure` with a 300-character `error`, `PermissionDenied` with a 300-character `reason`, and `StopFailure`
- `PostToolBatch` with two full `tool_calls`
- `Notification` twice: a 300-character `message`, and one with `plugin_notification` as an object
- `Elicitation`, `ElicitationResult`, `ConfigChange`, `CwdChanged`, `DirectoryAdded`, `TeammateIdle`
- `PreSkillShellCommand` with `tool_input.command`, `UserPromptExpansion`, `InstructionsLoaded`, `TaskCreated` with a subject
- `PreCompact` with `custom_instructions`, `PostCompact` with a summary, `PreModelSwitch`, `PostModelSwitch`
- a subagent's `PreToolUse` and `PostToolUse` (`agent_id`), `SubagentStart`, `SubagentStop`
- `Stop` with one background task that has only a `command` of 300 characters, one with a `description`, and two crons with prompts
- `SessionEnd`

```rust
#[test]
fn every_fixture_answers_the_same_from_a_cleaned_spool() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "jsonl") { continue; }
        n += 1;
        let lines = crate::transcript::parse_file(&path).unwrap();
        let answer = |clean: bool| {
            let mut s = crate::ui::State::new(crate::metrics::Pricing::bundled());
            for l in &lines { s.apply(l); }
            let t0 = s.last_line_at_ms.unwrap();
            for ev in old_events(t0) { s.apply_hook(&if clean { ev.cleaned() } else { ev }); }
            s.now_ms = t0 + 60_000;
            [crate::query::dashboard(&s), crate::query::summary(&s), crate::query::tools(&s),
             crate::query::coach(&s, None), crate::query::events(&s, None)]
        };
        assert_eq!(answer(true), answer(false), "{}", path.display());
    }
    assert!(n >= 10, "{n}");
}
```

Expected before the implementation (add `cleaned` as `self.clone()` so it compiles): the first, second, third, fourth and fifth test FAIL. `every_fixture_…` passes trivially: to see it bite, change one width in `clipped` after Step 2, watch it fail, and change it back. `state.rs::refresh_tasks` and any clock a verb reads must not make the two runs differ. If one does, fix the clock in the test, not the comparison.

- [ ] **Step 2: Implement `facts`**

Rules: a copied value must be a string, number or bool. Nothing nested is ever cloned. `hook_event_name`, `session_id`, `tool_name` and `tool_use_id` are fields of `HookEvent` already and leave the payload.

```rust
const COMMON: &[&str] = &["permission_mode", "prompt_id", "agent_id", "agent_type"]; // plus effort.level

match event { // kept
    "SessionStart" => &["source", "model", "seconds_since_last_response", "context_tokens", "prompt_cache_likely_expired", "estimated_cache_write_usd"],
    "UserPromptSubmit" => &["source"],
    "UserPromptExpansion" => &["expansion_type", "command_name", "command_source"],
    "PostToolUse" => &["duration_ms"],
    "PostToolUseFailure" => &["duration_ms", "is_interrupt"],
    "Notification" => &["notification_type"],
    "Stop" | "SubagentStop" => &["stop_hook_active"],
    "SessionEnd" => &["reason"],
    "PreCompact" | "PostCompact" => &["trigger"],
    "PreModelSwitch" | "PostModelSwitch" => &["from_model", "to_model", "requested_model", "source", "context_tokens", "prompt_cache_warm", "cache_ttl", "estimated_cache_write_usd", "pricing"],
    "InstructionsLoaded" => &["memory_type", "load_reason", "file_path"],
    "TaskCreated" | "TaskCompleted" => &["task_id", "teammate_name", "team_name"],
    "Elicitation" => &["mcp_server_name", "mode", "elicitation_id"],
    "ElicitationResult" => &["mcp_server_name", "mode", "elicitation_id", "action"],
    "ConfigChange" => &["source", "file_path"],
    "CwdChanged" => &["old_cwd", "new_cwd"],
    "DirectoryAdded" => &["directory", "source"],
    "TeammateIdle" => &["teammate_name", "team_name"],
    "PreSkillShellCommand" => &["command_name", "command_source", "invoked_by"],
    _ => &[],
}
```

Derived values. Each one copies the stored key when the raw key is absent, which is what makes `facts` repeatable:

| Event | Stored |
|---|---|
| `UserPromptSubmit`, `UserPromptExpansion` | `prompt_chars`, `prompt_ends_with_question` |
| `Stop`, `SubagentStop`, `StopFailure` | `last_assistant_message_chars`, `last_assistant_message_ends_with_question` |
| `PostToolBatch` | `tool_calls`: the length of the array, or the number already stored |
| `PermissionRequest` | `command` (200) from `tool_input.command` or the stored `command`; `permission_suggestions`: only `addRules`, as `{type, rules: [{toolName, ruleContent}]}`, strings only |
| `PreSkillShellCommand` | `tool_input: {command}` (200) |
| `PostToolUse` of `Agent` | `tool_response`: `resolvedModel`, `status`, `agentId`, `totalToolUseCount` as scalars; `usage` and `toolStats` reduced to their numbers at any depth |
| `Notification` | `plugin_notification: true` when the raw value is not null |
| `Stop` | `background_tasks[]`: `id`, `type`, `status`, `description` (60), `command` (200); `session_crons[]`: `id`, `recurring`. Both stay arrays, because `state.rs` reads them as arrays |
| `Elicitation` | `message_chars`, `schema_fields`, `has_url` |
| `ElicitationResult` | `content_fields` (0 without content) |

Use `crate::ui::fmt::clip` for every cut and delete `bounded`: both do the same. Clipping twice at one width gives the same text, so the rows do not change. `from_stdin` becomes: read the four top-level fields, then `payload: Value::Object(facts(..))`.

Existing tests `new_events_are_spooled_as_facts`, `only_elicitation_loses_its_message` and `spool_keeps_facts_and_never_text` must stay green unchanged.

- [ ] **Step 3:** `cargo test --lib` passes. Commit `Hooks: the spool keeps listed facts per event, never tool text (#68)`.

### Task 3: The reader survives a rewritten spool

A rewrite keeps the number and order of lines, so a reader that meets a new file skips as many lines as it has already read.

- [ ] **Step 1: Failing tests** in `hooks::tests`

```rust
/// As the sweep does it: a new file renamed over the old one.
fn replace(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp0");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

#[test]
fn a_rewritten_spool_is_not_read_twice() {
    let (home, path, mut w) = spool("rewritten");
    let half = ev_line(3, "c");
    std::fs::write(&path, ev_line(1, &"a".repeat(500)) + "broken\n" + &ev_line(2, "b") + &half[..9]).unwrap();
    assert_eq!(ats(&w.poll()), [1, 2]);
    // Shorter, the broken line now blank, the half line gone.
    replace(&path, &(ev_line(1, "a") + "\n" + &ev_line(2, "b")));
    assert!(w.poll().is_empty());
    // And longer than before the rewrite at the next poll.
    replace(&path, &(ev_line(1, "a") + "\n" + &ev_line(2, "b") + &ev_line(4, &"d".repeat(900))));
    assert_eq!(ats(&w.poll()), [4]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_spool_deleted_and_started_again_is_read_from_the_start() {
    let (home, path, mut w) = spool("again");
    std::fs::write(&path, ev_line(1, "a") + &ev_line(2, "b")).unwrap();
    assert_eq!(w.poll().len(), 2);
    std::fs::remove_file(&path).unwrap();
    assert!(w.poll().is_empty());
    std::fs::write(&path, ev_line(3, "c")).unwrap();
    assert_eq!(ats(&w.poll()), [3]);
    let _ = std::fs::remove_dir_all(&home);
}
```

- [ ] **Step 2: Implement.** `Watcher` gets `file: Option<(u64, u64)>` (device and inode from `std::os::unix::fs::MetadataExt`), `lines: usize` (complete lines read, blank and broken ones included) and `skip: usize`. `read_new` keeps its signature.
  - `poll`, open fails with `NotFound`: reset everything to the state of `new`. Other errors: return nothing, as today.
  - `poll`, the identity differs from a known one: `skip = lines; lines = 0; offset = 0; partial.clear()`.
  - `read_new`, `len < offset` on the same file: as today, plus `lines = 0; skip = 0`.
  - Per complete line: `lines += 1`; while `skip > 0`, count it down and do not parse.
  - Move "lossy UTF-8, trim, parse" into `pub(crate) fn parse_line(line: &[u8]) -> Option<HookEvent>`. Make `take_lines` `pub(crate)`. The sweep uses both.
- [ ] **Step 3:** `cargo test --lib hooks::` passes, #67's tests included. Commit `Hooks: a rewritten spool is not read twice (#68)`.

### Task 4: The sweep

**Interfaces, `src/spool_sweep.rs`:**

```rust
pub const EVERY: Duration = Duration::from_secs(24 * 3600);
const QUIET_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Default, PartialEq)]
pub struct Swept { pub pruned: usize, pub cleaned: usize }

/// Delete what is older than `hooks::PRUNE_AFTER_MS`, clean the spools of ended
/// sessions, leave those in `live` alone. Also prunes the pane's context spools.
pub fn sweep(home: &Path, now_ms: i64, live: &HashSet<String>) -> Swept
/// The spool through `HookEvent::cleaned`, line for line; `None` when nothing changes.
fn cleaned(spool: &[u8]) -> Option<Vec<u8>>
```

`src/registry.rs`: `pub fn live_ids_in(dirs: &[PathBuf]) -> HashSet<String>` and `pub fn live_ids() -> HashSet<String>`. The latter reads `default_dir()` and `$CLAUDE_CONFIG_DIR/sessions`: hooks inherit that variable, and without it a session under another config folder would look ended.

- [ ] **Step 1: Failing tests** in `spool_sweep::tests`. Helper: `dirty(event)` gives a line as v0.11.0 wrote it, a `PostToolBatch` with `SECRET` in inputs and responses, then `event`. `age(path, d)` sets the file's mtime back with `File::set_modified`.

| Test | Asserts |
|---|---|
| `an_ended_session_is_cleaned_at_once` | dirty spool ending in `SessionEnd`, mtime now, not live: `Swept { pruned: 0, cleaned: 1 }`; no `SECRET` in the file; a fresh `Watcher` gives the old events, each `.cleaned()`, in the same order |
| `a_running_session_is_left_alone_until_it_ends` | id in `live`: file byte-identical, also when its last line is `SessionEnd` and when it is 8 days old; then the same spool with an empty `live`: cleaned |
| `a_session_without_an_end_waits_until_it_is_quiet` | last event `Stop`: mtime now is untouched, mtime 11 minutes ago is cleaned |
| `old_spools_are_pruned` | replaces `hooks::tests::prune_removes_old_spools`: 8 days old is deleted, 6 days old stays; a left-over `s1.tmp7` and a file in `context/` of 8 days go too |
| `a_clean_spool_is_not_rewritten` | a spool written by `record`: `cleaned: 0`, same inode. After one cleaning, a second sweep also gives `cleaned: 0` |
| `cleaning_keeps_the_age_and_the_number_of_lines` | mtime is the one from before, so pruning still happens after 7 days; blank and unreadable lines become blank lines, and an unfinished last line is gone |
| `a_spool_that_grows_during_the_sweep_is_left_alone` | `replace_spool(&path, read_len, modified, &new)` with a `read_len` smaller than the file: returns false, file unchanged, no `.tmp` left |
| `registry::tests::live_ids_reads_every_folder_and_skips_the_dead` | own pid in a second folder is in, the fixture with the dead pid is not, a missing folder is no error |

- [ ] **Step 2: Implement**

`sweep`, per file in `events/`:
1. The file stem is in `live`: skip it, also for pruning.
2. Older than `PRUNE_AFTER_MS`: delete it, whatever its extension.
3. Not `.jsonl`: skip. Read the whole file. Not ended by decision 2: skip. A modification time in the future is not quiet.
4. `cleaned(&bytes)`: for each line, `parse_line`. An event equal to its `cleaned()` keeps its original bytes, otherwise write the cleaned one. Do not compare bytes: JSON floats may print differently. A line that does not parse becomes a blank line, so a reader's line count still fits. The unfinished rest is dropped.
5. `replace_spool`: write `<id>.tmp<pid>` next to it, set the old mtime on it, check that the spool's length is still the one read, rename. On any failure remove the temporary file.

`context_spool::prune` is called from here. Delete `hooks::prune` with its test and point the doc comment of `context_spool::prune` at the sweep.

- [ ] **Step 3:** `cargo test --lib` passes. Commit `Hooks: spools of ended sessions are cleaned of tool text (#68)`.

### Task 5: Once a day, from the hook and from `cctop run`

**Interfaces, `src/spool_sweep.rs`:**

```rust
/// True at most once per `EVERY`: `<home>/spool-sweep` carries the time of the last
/// start. Costs one `stat` when not due. False when the stamp cannot be written,
/// or every hook would start a sweep.
pub fn if_due(home: &Path, now: SystemTime) -> bool
/// Starts `cctop spool-sweep` detached when it is due. Never waits for it.
pub fn start_daily(home: &Path)
/// `cctop spool-sweep`.
pub fn run()
```

- [ ] **Step 1: Failing unit test**

```rust
#[test]
fn a_sweep_is_due_once_a_day() {
    let home = tmp("due");
    let now = SystemTime::now();
    assert!(if_due(&home, now), "never swept");
    assert!(!if_due(&home, now + EVERY / 2));
    assert!(if_due(&home, now + EVERY));
    assert!(!if_due(&home, now + EVERY));
    // A stamp from a clock that was far ahead does not block it for good.
    assert!(if_due(&home, now - EVERY * 2));
    assert!(!if_due(&home.join("missing"), now), "no stamp, no sweep");
}
```

- [ ] **Step 2: Failing integration tests** in `tests/spool_sweep.rs`, in the shape of `tests/baseline_refresh.rs`. Each has its own `HOME`, with `CCTOP_HOME`, `CLAUDE_CONFIG_DIR` and `CCTOP_FAKE_NOW` removed from the environment. Wait up to 30 s for the detached sweep by polling.

  - `the_first_hook_cleans_ended_sessions_and_leaves_running_ones`: three dirty spools: one ended (last event `SessionEnd`), one running (registry entry with the test's own pid), one 8 days old. Pipe one `PreToolUse` of a fourth session into `cctop hook`. Assert: exit 0, empty stdout, its event is in the spool; then the ended one has no `SECRET`, the old one is gone, the running one is byte-identical. Then delete the registry entry, set the running spool's mtime back 11 minutes and the stamp's 25 hours, and send a second event. Assert: that spool has no `SECRET` either.
  - `a_second_hook_on_the_same_day_starts_no_sweep`: after the first sweep put in a new dirty ended spool and send another event. The stamp's mtime is unchanged at once, and after 2 s the spool still has `SECRET`.
  - `a_fixed_clock_never_sweeps`: `CCTOP_FAKE_NOW` a year ahead, an 8-day-old spool. After the hook there is no stamp, and after 2 s the spool is still there.

- [ ] **Step 3: Implement**
  - `if_due`: modification time of the stamp. Due when it is missing or at least `EVERY` away from `now` in either direction. Then create the stamp and `set_modified(now)`.
  - `start_daily`: return when `CCTOP_FAKE_NOW` is set, when the executable is not named `cctop` (a test binary), or when not due. Then spawn as `load.rs::spawn_baseline_refresh` does: null stdio, `process_group(0)`. Move that spawn into one shared helper `pub(crate) fn spawn_detached(arg: &str) -> Option<u32>` in `src/load.rs` and use it in both places.
  - `run`: `sweep(&cctop_dir(), real clock, &registry::live_ids())`. Return without doing anything when `CCTOP_FAKE_NOW` is set.
  - `hooks::run_hook`: after `record`, call `start_daily(&home)`. `record` returns `Option<HookEvent>` instead of the path, which no caller uses. Use it for the `SessionEnd` check, so that the payload is parsed once and not twice, and a refused id starts no report.
  - `main.rs`: hidden `SpoolSweep` beside `BaselineRefresh`. In `run`, remove the two prune calls and call `start_daily` after the `--once` return, where the dashboard starts.
- [ ] **Step 4:** `cargo test` passes. Commit `Hooks: old spools are pruned and cleaned once a day, without cctop run too (#68)`.

### Task 6: Say it

- [ ] `README.md`, the hooks bullet under "How it works": `hooks (optional) — exact tool timings, permission prompts, compactions; kept as facts without prompts or tool results in ~/.cctop/events, deleted 7 days after the session's last event`. This line is outside the generated blocks.
- [ ] The module comment of `src/hooks.rs` says that the spool is an allowlist, and that a new field must be added to `facts`.
- [ ] Put the release note in the commit body, so that the 0.12.0 release commit can take it over: "Hook spools no longer contain tool inputs or results. Spools already on disk are rewritten without them, once their session has ended. A running session's spool is cleaned within a day of its end. Spools older than 7 days are now deleted without `cctop run` too."
- [ ] Commit `Docs: what the hook spool keeps, and for how long (#68)`.

### Task 7: Prove it on the real binaries

Scripts stay outside the repo. Figures go into the final report.

- [ ] **Both binaries:** base 3ef6b37 in a temporary worktree with its own `target`, and the branch. `cargo build --release` each.
- [ ] **Query output.** For each `fixtures/session-*.jsonl`: a temporary `HOME` with a copy at `.claude/projects/-work/<id>.jsonl` (plus the folder of the same name beside the fixture, if there is one), `<id>` a made-up UUID, so that the spool joins the session. `CCTOP_FAKE_NOW` fixed. Pipe one payload per event through `cctop hook`, with `CCTOP_FAKE_NOW` as each event's time and `SessionEnd` last. Verbs: summary, ledger, tools, files, agents, advice, dashboard, overview, coach, prefix, sources, lineage, events. Compare four answers:
  1. base binary, spool written by the base hook
  2. branch binary, the same spool
  3. branch binary, the same spool after `cctop spool-sweep` (run without `CCTOP_FAKE_NOW`), which must have removed every marker
  4. branch binary, spool written by the branch hook

  Repeat 1 and 2 without any spool. Expected: no difference. A value that also differs between two runs of the base binary is noise: name it and leave it out.
- [ ] **Hook time.** 200 runs per binary, alternating base and branch in one loop, under `caffeinate -s -i`, with the stamp fresh. Three payloads: a small `PreToolUse`, a `PostToolUse` with a 50 KB response, a `PostToolBatch` with four of them. Expected: branch median at most 1.10 times the base median for each. For scale: on the base build, the small event took 8.6 ms and 8.7 ms in two series, and a 200 KB batch took 9.6 ms.
- [ ] **Full checks** under `caffeinate -s -i`: `make check`, `npm run typecheck`, `npm test`, then a release build in the worktree. Nothing under `plugin/` changes.
- [ ] Remove the temporary worktree and folders.

## How each "Done when" line is proven

| Line | Proof |
|---|---|
| A `PostToolBatch` with marker text leaves none in the spool | `a_tool_batch_leaves_only_its_number_of_calls` |
| An unknown event's nested text is dropped | `an_unknown_event_keeps_its_name_and_none_of_its_text`, and for every event `no_event_spools_text_and_cleaning_twice_changes_nothing` |
| Query output unchanged for every fixture | `every_fixture_answers_the_same_from_a_cleaned_spool`; Task 7, 13 verbs on both binaries |
| Ended spools clean after the first cleanup | `an_ended_session_is_cleaned_at_once`; `the_first_hook_cleans_ended_sessions_and_leaves_running_ones` |
| Running spools cleaned once they end | `a_running_session_is_left_alone_until_it_ends`; the second half of the same integration test |
| `cctop hook` at most 10 % longer | Task 7, 200 alternating runs. No test in the repo: it would depend on the machine |

## Left open, for the maintainer

- The 60 characters of a failed tool's `error` stay in the spool, because the event list shows them (decision 5).
- A dashboard of an older cctop version that is open on an ended session while the new version cleans its spool can count events twice until it is restarted.
