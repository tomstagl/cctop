# Linear Hook-Spool Reader Implementation Plan (issue #67)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reading a session's hook spool takes time proportional to its size, and no event is read twice.

**Architecture:** `hooks::Watcher` keeps its shape: open, read everything after `offset`, keep the unfinished last line. The line splitting moves into one small function that walks the buffer and removes the consumed part once. The read moves into a function that takes the file and the length seen before the read, so the append race can be tested.

**Tech Stack:** Rust, serde_json. No new dependency.

**Spec:** issue #67 (parent #66).

## Global Constraints

- Branch `ticket-67-linear-spool`, cut from `ticket-87-image-budget` (499a2da), which is the base for every comparison. Local commits only: no push, no PR.
- Only `src/hooks.rs` changes, plus this plan. What is written to the spool (`record`, `from_stdin`, pruning) belongs to #68.
- `Watcher::new` and `Watcher::poll` keep their signatures. Callers: `src/load.rs`, `src/attach.rs`.
- "Output is identical to before on every fixture and on a synthetic 8,000-line spool."
- "8,000 lines take no more than about 2.5x the time of 4,000."
- No test may depend on absolute wall-clock time.
- Done = `make check && npm test` green. CI's clippy is newer than the local one, so wait for the CI check job too.
- Commit subjects are descriptive prose (`Hooks: …`).

## Review Focus

1. **Broken UTF-8 in the spool.** Today one bad byte makes `read_to_string` fail on every poll, so the reader goes silent for good. Expected: only the affected line can be lost.
2. **A multi-byte character split across two polls.** Expected: the event arrives whole on the second poll.
3. **An append between the length check and the read.** Expected: each event once.
4. **A spool cut short while half a line is pending.** Expected: the half line is forgotten, the new content is read from the start.
5. **Blank or garbage lines between good ones.** Expected: skipped, their neighbours kept.

Each has a test in Task 1.

## Left alone

- `record` writes the line and its newline in two calls, so two hooks running at once could mix their lines. Pre-existing, and it belongs with #68.
- `src/tail.rs` and `src/history.rs` already read in linear time and advance the offset by what they read.

---

### Task 1: The linear reader

**Files:**
- Modify: `src/hooks.rs` (`struct Watcher` and its `impl`; tests in the same file's `mod tests`)

**Interfaces:**
- Produces, private to the module:
  - `fn take_lines(buf: &mut Vec<u8>, mut each: impl FnMut(&[u8]))` calls `each` once per complete line, without the newline, and leaves the unfinished rest in `buf`.
  - `fn read_new(&mut self, src: &mut (impl Read + std::io::Seek), len: u64) -> Vec<HookEvent>` on `Watcher`. `len` is the file length seen before the read.
  - `Watcher.partial` becomes `Vec<u8>`.

- [ ] **Step 1: Write the tests** in `mod tests`

```rust
fn ev_line(i: i64, note: &str) -> String {
    let ev = HookEvent {
        at: i,
        event: "PreToolUse".into(),
        session_id: "s1".into(),
        tool_use_id: Some(format!("t{i}")),
        tool_name: Some("Bash".into()),
        payload: serde_json::json!({ "note": note }),
    };
    serde_json::to_string(&ev).unwrap() + "\n"
}

/// A watcher on a fresh, empty spool of its own.
fn spool(name: &str) -> (PathBuf, PathBuf, Watcher) {
    let home = std::env::temp_dir().join(format!("cctop-spool-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(spool_dir(&home)).unwrap();
    let w = Watcher::new(&home, "s1");
    (home.clone(), spool_path(&home, "s1"), w)
}

fn ats(evs: &[HookEvent]) -> Vec<i64> {
    evs.iter().map(|e| e.at).collect()
}

#[test]
fn a_large_spool_reads_like_line_by_line() {
    let (home, path, mut w) = spool("large");
    let text: String = (0..8000).map(|i| ev_line(i, "x")).collect();
    std::fs::write(&path, &text).unwrap();
    let expected: Vec<HookEvent> =
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(w.poll(), expected);
    assert!(w.poll().is_empty());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_line_split_inside_a_character_arrives_whole() {
    let (home, path, mut w) = spool("split");
    let line = ev_line(1, "grün").into_bytes();
    let cut = line.iter().position(|&b| b == 0xC3).unwrap() + 1;
    std::fs::write(&path, &line[..cut]).unwrap();
    assert!(w.poll().is_empty());
    std::fs::write(&path, &line).unwrap();
    let evs = w.poll();
    assert_eq!(ats(&evs), [1]);
    assert_eq!(evs[0].payload["note"], "grün");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn an_append_during_the_read_is_not_read_twice() {
    let (home, path, mut w) = spool("race");
    let first = ev_line(1, "a");
    std::fs::write(&path, first.clone() + &ev_line(2, "b")).unwrap();
    // The length was taken before the second line landed.
    let mut f = std::fs::File::open(&path).unwrap();
    assert_eq!(ats(&w.read_new(&mut f, first.len() as u64)), [1, 2]);
    assert!(w.poll().is_empty());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_truncated_spool_starts_over_without_the_pending_half_line() {
    let (home, path, mut w) = spool("cut");
    let pending = ev_line(2, "b");
    std::fs::write(&path, ev_line(1, "a") + &pending[..20]).unwrap();
    assert_eq!(ats(&w.poll()), [1]);
    std::fs::write(&path, ev_line(3, "c")).unwrap();
    assert_eq!(ats(&w.poll()), [3]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_bad_line_costs_only_itself() {
    let (home, path, mut w) = spool("bad");
    let mut bytes = ev_line(1, "a").into_bytes();
    bytes.extend_from_slice(b"\n  \nnot json\n\xff\xfe\n");
    bytes.extend_from_slice(ev_line(2, "b").as_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(ats(&w.poll()), [1, 2]);
    let _ = std::fs::remove_dir_all(&home);
}

/// The same 8,000 lines, once in one buffer and once in 80 small ones.
/// When the work is linear both take as long; removing every line from
/// the front made the one buffer about 30 times slower. Both sides run
/// about equally long, so a busy machine slows both.
#[test]
fn splitting_lines_scales_with_the_size() {
    let line = [vec![b'x'; 1023], vec![b'\n']].concat();
    let time = |lines: usize, buffers: usize| {
        let mut bufs = vec![line.repeat(lines); buffers];
        let mut n = 0;
        let start = std::time::Instant::now();
        for buf in &mut bufs {
            take_lines(buf, |_| n += 1);
        }
        let took = start.elapsed();
        assert_eq!(n, lines * buffers);
        took
    };
    let (mut small, mut large) = (std::time::Duration::MAX, std::time::Duration::MAX);
    for _ in 0..3 {
        small = small.min(time(100, 80));
        large = large.min(time(8000, 1));
    }
    assert!(
        large < small * 6,
        "{small:?} in small buffers, {large:?} in one"
    );
}
```

- [ ] **Step 2: Put today's behaviour behind the new names, and see the tests fail for the right reasons**

Split `poll` into `poll` + `read_new` + `take_lines` with today's logic inside (`read_to_string`, `offset = len`, one `drain` per line).

Run: `cargo test --lib hooks::`
Expected: `a_line_split_inside_a_character_arrives_whole` may pass, because a failed read does not move the offset. These FAIL: `an_append_during_the_read_is_not_read_twice`, `a_bad_line_costs_only_itself`, `splitting_lines_scales_with_the_size`.

- [ ] **Step 3: Implement**

- `take_lines`: walk with a `start` index as `tail.rs::read_new` does, then a single `buf.drain(..start)` after the loop.
- `read_new`: the existing truncation, nothing-new and seek checks stay in this order. Read with `read_to_end` into `Vec<u8>`, then `self.offset += buf.len() as u64`.
- Decode each line with `String::from_utf8_lossy`, trim it, parse it, and skip it when it does not parse.
- `poll`: open the file, take its length, call `read_new`.

- [ ] **Step 4: Run the tests**

Run: `cargo test --lib hooks::`
Expected: all pass, including the existing `record_and_watch_roundtrip_under_five_ms`.

- [ ] **Step 5: Commit**

```bash
git add src/hooks.rs docs/superpowers/plans/2026-12-19-linear-spool-reader.md
git commit -m "Hooks: the spool reader is linear and reads every event once (#67)"
```

### Task 2: Prove it on the real binary

**Files:** none. The script stays outside the repo, the figures go into the PR text.

- [ ] **Step 1: Build both binaries.** The base commit (499a2da) in a temporary worktree with its own `target`, and the branch. `cargo build --release` each.

- [ ] **Step 2: Compare the output.** With `CCTOP_HOME` set to a temporary folder and `CCTOP_FAKE_NOW` fixed, run `summary`, `dashboard`, `coach` and `overview` through both binaries for every `fixtures/session-*.jsonl`. Repeat for `session-b.jsonl` with a synthetic 8,000-line spool at `$CCTOP_HOME/events/<session id>.jsonl`, the session id as `cctop query summary` reports it.

Expected: `diff` is empty for every pair. A process or machine reading that differs between two runs of the *old* binary as well is noise: name it in the PR and leave it out of the comparison.

- [ ] **Step 3: Measure the growth.** `cctop query summary --session fixtures/session-b.jsonl` with synthetic spools of 1,000, 2,000, 4,000 and 8,000 lines of about 2.8 KB, fastest of five, both binaries. Take off the time with an empty spool.

Expected for the branch: 8,000 lines at most 2.5x of 4,000. For comparison, the research measured 7.35 s before and 0.15 s with a patched reader.

- [ ] **Step 4: Run the full checks**

Run: `make check` and `npm test`
Expected: both green.

- [ ] **Step 5: Report** the before and after table. Pushing and the PR wait for the maintainer.
