# One Load per Round: Implementation Plan (issue #70)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The pane asks the binary once per round and the binary reads the session once for it. `cctop mcp` keeps the session between calls. A parent that is still being written is read at most once a minute. A transcript is applied line by line while it is read, not held whole.

**Architecture:** `cctop query round --verbs …` loads the state once and calls the verbs on it, each under `catch_unwind`. Loading moves into `load::Session`: it reads the transcript through a new `tail::Reader` (one line at a time, and it goes on where it stopped), keeps the state that the transcript's lines made, and builds the rest (agents, team, spools, account files) on a clone of it in the same order as before. `state_from_prefix` is `Session::open(..).into_state()`, so a one-shot query and a kept session cannot drift apart. `load::Kept` holds the last `Session` for `cctop mcp`. The pane learns `round` from `cctop query --help` and falls back to one process per verb.

**Tech Stack:** Rust (MSRV 1.85), serde_json, clap; TypeScript (pane), `node --test`. No new dependency.

**Spec:** issue #70 (rules for every ticket: #66). Builds on #67; #76 builds on `load::Session`.

## Global Constraints

- Branch `fluid-0.12.0`, base 8036c59. Local commits only: no push, no PR, nothing posted.
- Never start Claude Code with a login or a model call. The harness (`scripts/pane_e2e.py`) is the way to run it, at most two panes at once. Remove your own temporary folders.
- Tests never read or write the real `~/.claude` or `~/.cctop`: every integration test sets `HOME` to a temporary folder and removes `CCTOP_HOME`.
- No local paths, session ids or email in commits. Each commit builds and passes `make check`.
- Every verb prints the same bytes as before this ticket, for every fixture. No generated file changes (`tests/pane/fixtures`, snapshots, `docs/metrics.md`).
- No version change: 0.12.0 / plugin 0.14.0 is the release commit's.
- Timing checks run under `caffeinate -s -i`.

## What was found for this plan

The code below was built and tested in a scratch copy of the base, one commit per task. Each commit passed `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`. At the tip, `make check` passed (775 unit tests) and `npm test` passed (326). **Not run:** `make check-contract` (and with it `claude plugin validate --strict`), `make check-pane`, and the red step of each task. Only these were seen failing first: Task 1's binary test (the base prints a different overview after the parent grew) and Task 5's equality test, through four mutations (listed in Task 5).

**Where the time goes today (fixture B, 1.66 MB, release build, median of 15).** Every loading verb costs 54–56 ms of CPU and 131–134 ms of wall time. A pane round of nine verbs costs about 500 ms of CPU. The wall time is about 75 ms longer than the CPU time on every verb. That is `git rev-parse --show-toplevel` in `prefix::claude_md_paths`, run once per load. It waits and costs no CPU. Measured with timestamps on each step of the load. It is not in this ticket (see "Not in this ticket").

**After the change (same machine and method):**

| | Base | New |
|---|---|---|
| `query summary`, CPU / wall | 56.1 / 134.5 ms | 52.0–54.7 / 126–140 ms |
| `query round`, the 8 verbs of a round with the overview hidden | (8 processes, ≈ 440 ms CPU) | 60.9 ms CPU, 140.8 ms wall |
| `query round`, all 9 verbs | (9 processes, ≈ 500 ms CPU) | 55.2–63.7 ms CPU, 124.6–142.4 ms wall; 129,856 bytes |
| peak RSS, `query summary`, fixture B / fixture A | 10.4–11.8 MB / 12.8 MB | 7.7–8.4 MB / 6.2 MB |
| peak RSS and wall, `query summary`, a 66 MB transcript (fixture B 40 times) | 174 MB, 1.16 s | 14 MB, 0.75 s |
| `query round` of nine, the 66 MB transcript | | 18 MB, 0.78 s, 209,464 bytes |
| `cctop mcp`, 20 × `cctop_summary` on fixture B: own CPU per later call / wall / RSS | 26.3 ms / 104 ms / 32.6 MB | 2.6 ms / 78 ms / 8.7–9.1 MB |

A round costs 1.06–1.16 times one verb. The ticket allows twice. In the debug build that the test uses, three rounds cost 2.06 s of CPU and three single verbs 1.68 s (1.23 times).

**Same output.** The base and the new release binary, 14 verbs (`summary ledger dashboard overview coach tools files agents advice events prefix sources lineage baseline`) on every fixture, whole and with `--lines 700`: 280 outputs, byte-identical.

**Real pane (harness, 180 columns, cells, fixture B, no login).** Three pairings ran: new plugin with new binary, new plugin with the base binary, base plugin with the new binary. In all three, every view (Coach, Overview, Tools, Agents, Files, Events, Advisor) showed the same rows. The only difference was a clock minute (`2324h44 ago` against `2324h45 ago`). The debug log had no failure line and nothing was written to the transcript. The new pairing called `query round` twice and `query overview` twice (the overview's own `queryNow`). The other two called each verb on its own. With a stand-in binary that answered `tools` as an error inside the round, the Tools view kept "no tool calls yet" (no earlier data), the other six views were filled, and the log had one line: `cctop: query tools failed: panicked`.

**Measured limits.** `$.process.run` cuts stdout at 4,194,304 bytes (`isStdoutTruncated`) and times out at 30 s by default (d.ts). A round prints compact JSON for that reason. Fixture B's round is 130 kB, and the 66 MB transcript's is 209 kB.

## Decisions

1. **`round` takes only verbs without arguments**, plus `--max-turns` for the overview. The pane needs nothing else. `ledger --last`, `events --since` and the coach's options stay single verbs. An unknown name is an entry in `errors`, not an exit. A newer pane can ask for a verb that an older binary with `round` lacks.
2. **Output:** `{"schema":1,"answers":{verb: …},"errors":{verb: "…"}}` on one line. Each answer is the value that the verb prints on its own (`query::answer` calls the same functions). A panicking verb reports `"panicked"`. No session gives exit 2, as today.
3. **Lineage only when `overview` is asked.** It runs inside the overview's own closure, so it is under `catch_unwind` too. Only `overview` reads `ancestors_usd`.
4. **The pane applies a round in one action** (`{type: 'round', answers}`): one model change, one redraw, one `placeNotes`. One sequence number covers the whole round. The checks for generation, rotation and older answers stay as they are. A round that fails as a whole is not retried verb by verb. Only a cut-off answer (`isStdoutTruncated`) switches the pane to single verbs, until the module loads again.
5. **`ROUND_TIMEOUT_MS = 20000`.** A round loads the session once and, for the overview, its parent once. That is two of the loads that 5 s was chosen for, with room for a slow machine. It stays under the 30 s after which the pane turns stale, and under the engine's default. `QUERY_TIMEOUT_MS` (5 s) stays for single verbs and `--help`.
6. **Lineage cache:** `Entry.read_at_ms` (`#[serde(default)]`, so an older cache file still hits on an unchanged file) and `Cache.now_ms` (set at `open`). An entry hits when the file is unchanged, or when it was read less than `LINEAGE_RECHECK_MS` (60 s) ago. The parent is still loaded in full, subagents included. The ticket rules out reading only its usage lines.
7. **The streaming reader skips what `parse_file` skipped:** blank and unparsable lines. A last line without its newline counts once it is whole JSON. Bytes are kept until the newline, so a character cut in two is joined first. A file that got shorter gives `Err(Rewound)` and starts over. `parse_file` stays (tests and `attach_headless_prefix` use it) but streams too.
8. **`cctop mcp` keeps one session, rebuilt by hand, not with `attach.rs`.** The ticket says to use the collectors of `src/attach.rs`. They are not used, because:
   - they add facts that `cctop query` never prints (git, the process tree, the registry, tasks);
   - their threads and watchers cost CPU while the server is idle;
   - the order in which the App feeds them is not the order of `load.rs`, so the numbers could differ from `cctop query`.

   Instead, `load::Session` keeps what grows only by appending and reads only the new part: the transcript, each subagent file, each team member's transcripts, the hook spool and `history.jsonl`. It rebuilds everything else on each call exactly as a fresh load does: the status sample (a kept `status::Watcher` would collect a series that a fresh query does not have), prefix files, journals, account files and the baseline. Insights and workflow records go through the caches they already have. A session is opened again when the resolved transcript or registry entry changed (apart from name, status and alive), the transcript was replaced or got shorter, or the price table changed. Reuse it for #76.
9. **`State` derives `Clone`** (with `tools::Stats`, `files::Files` + `PendingRead`, `events::Log`, `prefix::Prefix`). A clone of fixture B's state costs about 2 ms. `SessionInfo` derives `PartialEq`.
10. **The harness waits for `query round` or `query events`.** Either one ends a round, with any pairing of plugin and binary.

## Not in this ticket

Report these as open; do not fix them here.

- **`git rev-parse` costs about 75 ms of wall time per load** (`prefix::claude_md_paths`). A round now pays it once, not nine times. A kept MCP session still pays it on every call (78 ms wall for 2.6 ms of CPU). Candidates: cache the root per cwd in `Session`, or walk up to `.git` without a process. Belongs with #84 or #73.
- The single-pass typed parse (the ticket says to measure it in #84 first).
- `docs/mcp.md` lists ten tools and leaves out `cctop_overview`. This was already wrong before this ticket.
- `cargo test --lib tail` alone fails `ui::picker::tests::switching_sessions_rebuilds_collectors_without_leaking_tailers`, at the base as well. The tailer count is global, and the filter runs that test beside the tail tests. A full `cargo test` passes.
- A binary swapped for an older one while the pane runs: the pane read `--help` once, so every round then fails until the module reloads. The same is true today for a verb that disappears.

## Review Focus

- `Session::complete` must build the rest of the state in the order of the old `state_from_prefix`. Diff the old body against `complete` line by line. The 280-output comparison and `mcp_kept` cover it.
- `team::Collector::continues`: a member's transcripts can be read on only while the earlier files have not grown. Otherwise the lines would arrive out of order. A mutation that dropped this check was caught.
- The lineage window also applies to the `lineage` verb (the same cache), so a chain cost can be up to 60 s old. That is accepted.
- The pane: one dispatch per round, per-verb `failing`, the truncation fallback, no fallback after a timeout.

## Files

| File | Change |
|---|---|
| `src/lineage.rs` | `Entry.read_at_ms`, `Cache.now_ms`, `open_at(file, prices, now_ms)`; the hit rule |
| `src/query.rs` | `take_advice`, `answer(state, verb, max_turns)`, `round(verbs, answer)` |
| `src/main.rs` | `QueryWhat::Round { verbs, max_turns }` |
| `src/tail.rs` | `Reader`, `Rewound`, `read_lines`; `Tailer` and `parse_file` stream through it |
| `src/agents.rs` | `agents::Collector` (`load` = a fresh one) |
| `src/team.rs` | `team::Collector` (`load` = a fresh one), `Teammate::take_lines` |
| `src/load.rs` | `Session` (open, read_on, state, into_state, complete), `Kept`, `read_team` |
| `src/mcp.rs` | `Server { kept }`; `call`, `handle`, `serve` become methods |
| `src/ui/state.rs`, `src/tools.rs`, `src/files.rs`, `src/events.rs`, `src/prefix.rs` | `Clone`; `SessionInfo: PartialEq` |
| `plugin/hooks/model.ts`, `plugin/hooks/poller.ts` | `isRoundSupported`, the `round` action, `hasRound`, `queryRound`, `ROUND_TIMEOUT_MS` |
| `scripts/pane_e2e.py` | the wait for a full round |
| `tests/query_round.rs` (new), `tests/mcp_kept.rs` (new), `tests/query_overview.rs`, `tests/pane/poller.test.ts`, `tests/pane/{reducer,overview}.test.ts` | tests |
| `docs/query.md`, `docs/mcp.md`, `CLAUDE.md` | words |

**Interfaces**

```rust
// src/query.rs
pub fn take_advice(state: &mut State);
pub fn answer(state: &State, verb: &str, max_turns: usize) -> Result<Value, String>;
pub fn round(verbs: &[String], answer: impl FnMut(&str) -> Result<Value, String>) -> Value;

// src/tail.rs
pub struct Rewound;                       // Debug, PartialEq, Eq
pub struct Reader { .. }
impl Reader {
    pub fn new(path: impl AsRef<Path>) -> Reader;
    pub fn is_replaced(&self) -> bool;    // another inode under the path
    pub fn is_behind(&self) -> bool;      // the file's length != what was read
    pub fn read(&mut self, each: impl FnMut(Line) -> ControlFlow<()>) -> Result<(), Rewound>;
}

// src/agents.rs, src/team.rs
#[derive(Debug, Default)] pub struct Collector { .. }
impl agents::Collector { pub fn read(&mut self, session_dir: &Path) -> BTreeMap<String, Agent>; }
impl team::Collector { pub fn read(&mut self, lead: &Lead, layout: &Layout, spawns: &[AgentSpawn],
    projects: Option<&Path>, pricing: &Pricing, now_ms: i64) -> Option<Team>; }

// src/load.rs
pub struct Session { .. }
impl Session {
    pub fn open(transcript: &Path, info: SessionInfo, n: usize) -> Session;
    pub fn read_on(&mut self, transcript: &Path, info: &SessionInfo) -> bool;
    pub fn state(&mut self) -> State;
    pub fn into_state(self) -> State;
}
#[derive(Default)] pub struct Kept(Option<Session>);
impl Kept { pub fn state(&mut self, t: &Target) -> Result<State, DiscoverError>; }

// src/mcp.rs
#[derive(Default)] pub struct Server { kept: Kept }
impl Server { pub fn call(&mut self, ..); pub fn handle(&mut self, ..); pub fn serve(&mut self, ..); }
```

```ts
// plugin/hooks/model.ts
Model.isRoundSupported: boolean                                 // false until --help is read
Action: { type: 'verbs'; verbs: readonly QueryVerb[]; isRoundSupported: boolean }
      | { type: 'round'; answers: QueryData }
// plugin/hooks/poller.ts
export const ROUND_TIMEOUT_MS = 20000;
export function hasRound(help: string): boolean;
```

---

### Task 1: A parent that is still written is read at most once a minute

**Files:** `src/lineage.rs`, `tests/query_overview.rs`, `docs/query.md`.

- [ ] **Step 1: Failing test, binary level.** Add to `tests/query_overview.rs`:

```diff
--- a/tests/query_overview.rs
+++ b/tests/query_overview.rs
@@ -62,3 +62,61 @@ fn query_overview_prints_the_five_charts() {
         2
     );
 }
+
+/// A session continued from a parent that is still being written: the second
+/// overview within a minute takes the parent's cost from the cache.
+#[test]
+fn a_growing_parent_is_not_read_again_within_a_minute() {
+    const PARENT: &str = "0b6f1c52-7a7e-4c1e-9a55-3d7f0a1b2c3d";
+    const CHILD: &str = "5d2e8f10-1c3b-4a6d-8e7f-9a0b1c2d3e4f";
+    let home = std::env::temp_dir().join(format!("cctop-it-parent-{}", std::process::id()));
+    let _ = std::fs::remove_dir_all(&home);
+    let project = home.join(".claude/projects/-work");
+    std::fs::create_dir_all(&project).unwrap();
+    let response = |session: &str, n: u32| {
+        format!(
+            r#"{{"type":"assistant","sessionId":"{session}","timestamp":"2026-01-01T00:00:0{n}Z","message":{{"id":"m{n}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1000000}}}}}}"#
+        ) + "\n"
+    };
+    let parent = project.join(format!("{PARENT}.jsonl"));
+    std::fs::write(&parent, response(PARENT, 1)).unwrap();
+    let child = project.join(format!("{CHILD}.jsonl"));
+    let derived = format!(
+        r#"{{"type":"derived-from","sessionId":"{CHILD}","sessions":[{{"type":"claude_code_session","id":"{PARENT}","via":"clear"}}]}}"#
+    );
+    std::fs::write(&child, derived + "\n" + &response(CHILD, 3)).unwrap();
+    let overview = || -> serde_json::Value {
+        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
+            .args(["query", "overview", "--session", child.to_str().unwrap()])
+            .env("HOME", &home)
+            .env_remove("CCTOP_HOME")
+            .env_remove("CCTOP_FAKE_NOW")
+            .output()
+            .unwrap();
+        assert!(
+            out.status.success(),
+            "{}",
+            String::from_utf8_lossy(&out.stderr)
+        );
+        serde_json::from_slice(&out.stdout).unwrap()
+    };
+    let first = overview();
+    let cache = home.join(".cctop/lineage-cache.json");
+    let read = std::fs::read_to_string(&cache).expect("the parent was read");
+    let grown = std::fs::read_to_string(&parent).unwrap() + &response(PARENT, 2);
+    std::fs::write(&parent, grown).unwrap();
+    assert_eq!(overview(), first);
+    assert_eq!(
+        std::fs::read_to_string(&cache).unwrap(),
+        read,
+        "not read again"
+    );
+    // A minute later it is.
+    let mut old: serde_json::Value = serde_json::from_str(&read).unwrap();
+    for e in old["entries"].as_object_mut().unwrap().values_mut() {
+        e["read_at_ms"] = (e["read_at_ms"].as_i64().unwrap() - 60_000).into();
+    }
+    std::fs::write(&cache, old.to_string()).unwrap();
+    assert_ne!(overview(), first);
+    let _ = std::fs::remove_dir_all(&home);
+}
```

- [ ] **Step 2: Run it:** `cargo test --test query_overview a_growing_parent`. It is expected to FAIL at `assert_eq!(overview(), first)`, because the base reads the grown parent again (seen in the scratch copy).
- [ ] **Step 3: Unit test.** In `lineage::tests::ancestors_are_read_once_per_file_version_through_the_cache`, give the cache a clock (`Cache::open_at(file, "p".into(), now_ms)`). Assert that a grown parent is not loaded at `1_000 + LINEAGE_RECHECK_MS - 1` and gives the same sum, and that it is loaded at `1_000 + LINEAGE_RECHECK_MS`. See the test hunk below. `other_prices_drop_the_cached_costs` gets the extra `0` argument.
- [ ] **Step 4: Implement:**

```diff
--- a/src/lineage.rs
+++ b/src/lineage.rs
@@ -21,7 +21,7 @@ use std::path::{Path, PathBuf};
 
 use serde::{Deserialize, Serialize};
 
-use crate::ui::state::State;
+use crate::ui::state::{State, LINEAGE_RECHECK_MS};
 
 /// The walk stops after this many hops in either direction.
 pub const MAX_DEPTH: usize = 10;
@@ -94,14 +94,20 @@ fn scan(path: &Path) -> Scan {
 struct Entry {
     size: u64,
     mtime_ns: u64,
+    /// When the read began, epoch ms (0 in a file written before 0.12.0).
+    #[serde(default)]
+    read_at_ms: i64,
     scan: Scan,
 }
 
 /// What each relative said, by transcript path, at the size and mtime it
-/// was read at. A changed file is read again.
+/// was read at. A changed file is read again once the last read is
+/// [`LINEAGE_RECHECK_MS`] old: a parent that is still being written would
+/// otherwise be loaded for every question.
 #[derive(Debug, Default)]
 pub struct Cache {
     file: Option<PathBuf>,
+    now_ms: i64,
     entries: BTreeMap<String, Entry>,
     /// The prices the entries' costs were read at.
     prices: String,
@@ -145,11 +151,11 @@ impl Cache {
     /// The cache kept in `file` (empty when it is missing, unreadable, or
     /// was read at other prices).
     pub fn open(file: PathBuf) -> Cache {
-        Cache::open_at(file, prices_now())
+        Cache::open_at(file, prices_now(), crate::app::now_ms())
     }
 
-    /// [`Cache::open`] with the prices fingerprint given.
-    fn open_at(file: PathBuf, prices: String) -> Cache {
+    /// [`Cache::open`] with the prices fingerprint and the clock given.
+    fn open_at(file: PathBuf, prices: String, now_ms: i64) -> Cache {
         let entries = std::fs::read(&file)
             .ok()
             .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
@@ -158,6 +164,7 @@ impl Cache {
             .unwrap_or_default();
         Cache {
             file: Some(file),
+            now_ms,
             entries,
             prices,
             dirty: false,
@@ -174,11 +181,10 @@ impl Cache {
         let Some((size, mtime_ns)) = stamp(path) else {
             return scan(path);
         };
-        if let Some(e) = self
-            .entries
-            .get(&key)
-            .filter(|e| e.size == size && e.mtime_ns == mtime_ns)
-        {
+        if let Some(e) = self.entries.get(&key).filter(|e| {
+            (e.size == size && e.mtime_ns == mtime_ns)
+                || (0..LINEAGE_RECHECK_MS).contains(&(self.now_ms - e.read_at_ms))
+        }) {
             return e.scan.clone();
         }
         let s = scan(path);
@@ -187,6 +193,7 @@ impl Cache {
             Entry {
                 size,
                 mtime_ns,
+                read_at_ms: self.now_ms,
                 scan: s.clone(),
             },
         );
@@ -618,16 +625,16 @@ mod tests {
         assert_eq!(ask.parent.as_deref(), Some("bbb"));
         let _ = loads();
         // Miss: each ancestor loaded once, the session itself never.
-        let usd = ancestors_usd(&ask, &root, &mut Cache::open(file.clone())).unwrap();
+        let cache = |now_ms| Cache::open_at(file.clone(), "p".into(), now_ms);
+        let usd = ancestors_usd(&ask, &root, &mut cache(1_000)).unwrap();
         assert_eq!(loads(), [p.join("bbb.jsonl"), p.join("aaa.jsonl")]);
         assert!(file.is_file(), "the cache is written under the cctop dir");
         let each = state.cost_combined().unwrap().usd;
         assert!((usd - 2.0 * each).abs() < 1e-9);
         // Hit: a new process (a fresh `Cache::open`) loads nothing.
-        let again = ancestors_usd(&ask, &root, &mut Cache::open(file.clone()));
-        assert!(loads().is_empty());
+        let again = ancestors_usd(&ask, &root, &mut cache(1_000 + 10 * LINEAGE_RECHECK_MS));
+        assert!(loads().is_empty(), "an unchanged file stays read");
         assert_eq!(again, Some(usd));
-        // A changed file is a miss for that file only.
         let mut f = std::fs::OpenOptions::new()
             .append(true)
             .open(p.join("aaa.jsonl"))
@@ -638,11 +645,16 @@ mod tests {
         )
         .unwrap();
         drop(f);
-        let grown = ancestors_usd(&ask, &root, &mut Cache::open(file.clone())).unwrap();
+        // Grown: not read again within a minute of the last read, then that file only.
+        let young = ancestors_usd(&ask, &root, &mut cache(1_000 + LINEAGE_RECHECK_MS - 1));
+        assert!(loads().is_empty());
+        assert_eq!(young, Some(usd));
+        let due = 1_000 + LINEAGE_RECHECK_MS;
+        let grown = ancestors_usd(&ask, &root, &mut cache(due)).unwrap();
         assert_eq!(loads(), [p.join("aaa.jsonl")]);
         assert!((grown - 3.0 * each).abs() < 1e-9);
         // The lineage verb's chain reads the session from the state too.
-        let l = chain(&state, &root, &mut Cache::open(file));
+        let l = chain(&state, &root, &mut cache(due));
         assert!(loads().is_empty());
         assert_eq!(l.ancestors.len(), 2);
         assert!((l.chain_cost_usd - 4.0 * each).abs() < 1e-9);
@@ -678,11 +690,19 @@ mod tests {
         let ask = Ask::of(&state);
         let file = root.join("home/lineage-cache.json");
         let _ = loads();
-        ancestors_usd(&ask, &root, &mut Cache::open_at(file.clone(), "p1".into()));
+        ancestors_usd(
+            &ask,
+            &root,
+            &mut Cache::open_at(file.clone(), "p1".into(), 0),
+        );
         assert_eq!(loads(), [p.join("aaa.jsonl")]);
-        ancestors_usd(&ask, &root, &mut Cache::open_at(file.clone(), "p1".into()));
+        ancestors_usd(
+            &ask,
+            &root,
+            &mut Cache::open_at(file.clone(), "p1".into(), 0),
+        );
         assert!(loads().is_empty(), "same prices: a hit");
-        ancestors_usd(&ask, &root, &mut Cache::open_at(file, "p2".into()));
+        ancestors_usd(&ask, &root, &mut Cache::open_at(file, "p2".into(), 0));
         assert_eq!(loads(), [p.join("aaa.jsonl")], "new prices: read again");
         let _ = std::fs::remove_dir_all(&root);
     }
```

- [ ] **Step 5:** In `docs/query.md`, add one sentence at the end of the `lineage` row (and of the `overview` row's chain cost): "an ancestor that changed is read again at most once a minute (`~/.cctop/lineage-cache.json`)".
- [ ] **Step 6:** `cargo test lineage && cargo test --test query_overview && make check`. Commit: `Lineage: a parent that is still written is read at most once a minute (#70)`.

### Task 2: `cctop query round`

**Files:** `src/query.rs`, `src/main.rs`, `src/mcp.rs` (it uses `take_advice`), `tests/query_round.rs` (new).

- [ ] **Step 1: Failing tests.** Create `tests/query_round.rs`. Its last test (the CPU budget) is the proof of "Done when" 2. It counts CPU with the shell's `times` (portable, `LC_ALL=C`), and three runs each keep the 10 ms resolution small.

```rust
//! `cctop query round` end to end: what each verb answers in a round is what
//! it prints on its own, for every fixture, and one load serves them all.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const VERBS: [&str; 14] = [
    "summary",
    "ledger",
    "dashboard",
    "overview",
    "coach",
    "tools",
    "files",
    "agents",
    "advice",
    "events",
    "prefix",
    "sources",
    "lineage",
    "baseline",
];

struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("cctop-it-round-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    fn query(&self, args: &[&str], session: &Path) -> Output {
        let now = std::fs::read_to_string(session.with_extension("now")).ok();
        let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
        c.arg("query")
            .args(args)
            .arg("--session")
            .arg(session)
            .env("HOME", &self.0)
            .env_remove("CCTOP_HOME")
            .env_remove("CCTOP_FAKE_NOW");
        if let Some(now) = now {
            c.env("CCTOP_FAKE_NOW", now.trim());
        }
        c.output().unwrap()
    }

    fn json(&self, args: &[&str], session: &Path) -> Value {
        let out = self.query(args, session);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    all.sort();
    assert!(all.len() >= 10, "{all:?}");
    all
}

#[test]
fn a_round_answers_what_each_verb_prints_for_every_fixture() {
    std::thread::scope(|s| {
        for fixture in fixtures() {
            s.spawn(move || {
                let name = fixture.file_stem().unwrap().to_string_lossy().into_owned();
                let home = Home::new(&name);
                let round = home.json(&["round", "--verbs", &VERBS.join(",")], &fixture);
                assert_eq!(round["schema"], 1);
                assert_eq!(round["errors"], serde_json::json!({}), "{name}");
                assert_eq!(round["answers"].as_object().unwrap().len(), VERBS.len());
                for verb in VERBS {
                    assert_eq!(
                        round["answers"][verb],
                        home.json(&[verb], &fixture),
                        "{name} {verb}"
                    );
                }
            });
        }
    });
}

#[test]
fn max_turns_reaches_the_overview_and_only_the_asked_verbs_answer() {
    let home = Home::new("turns");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let round = home.json(
        &["round", "--verbs", "overview,tools", "--max-turns", "2"],
        &b,
    );
    assert_eq!(
        round["answers"]["overview"],
        home.json(&["overview", "--max-turns", "2"], &b)
    );
    let mut asked: Vec<&String> = round["answers"].as_object().unwrap().keys().collect();
    asked.sort();
    assert_eq!(asked, ["overview", "tools"]);
}

#[test]
fn a_verb_this_version_lacks_reports_its_error_and_the_others_answer() {
    let home = Home::new("unknown");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let round = home.json(&["round", "--verbs", "later,files"], &b);
    assert!(round["errors"]["later"]
        .as_str()
        .unwrap()
        .contains("no such verb"));
    assert_eq!(round["answers"]["files"], home.json(&["files"], &b));
}

/// CPU seconds of three runs, children included, as the shell counts them.
fn cpu(home: &Home, args: &[&str], session: &Path) -> f64 {
    let script = r#"for i in 1 2 3; do "$@" >/dev/null || exit 1; done; times"#;
    let out = Command::new("bash")
        .args(["-c", script, "bash", env!("CARGO_BIN_EXE_cctop"), "query"])
        .args(args)
        .arg("--session")
        .arg(session)
        .env("HOME", &home.0)
        .env("LC_ALL", "C")
        .env_remove("CCTOP_HOME")
        .env_remove("CCTOP_FAKE_NOW")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    // The second line: user and system time of the children, `0m1.234s`.
    let times = text.lines().nth(1).unwrap().split_whitespace();
    times
        .map(|t| {
            let (m, s) = t.trim_end_matches('s').split_once('m').unwrap();
            m.parse::<f64>().unwrap() * 60.0 + s.parse::<f64>().unwrap()
        })
        .sum()
}

#[test]
fn a_round_of_the_panes_verbs_costs_at_most_two_single_verbs() {
    let home = Home::new("cost");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let pane = "summary,dashboard,overview,coach,tools,files,agents,advice,events";
    let one = cpu(&home, &["summary"], &b);
    let round = cpu(&home, &["round", "--verbs", pane], &b);
    println!("one verb {one:.2} s, a round {round:.2} s (three runs each)");
    assert!(
        round <= 2.0 * one,
        "one verb {one:.2} s, a round {round:.2} s"
    );
}
```

Unit test in `query::tests`:

```rust
    #[test]
    fn a_verb_that_panics_or_fails_costs_only_itself() {
        let verbs = ["tools", "files", "agents"].map(String::from);
        let mut asked = Vec::new();
        let r = round(&verbs, |verb| {
            asked.push(verb.to_string());
            match verb {
                "tools" => panic!("a bug in one verb"),
                "files" => Err("no files".into()),
                _ => Ok(json!({"n": 1})),
            }
        });
        assert_eq!(asked, verbs);
        assert_eq!(
            r,
            json!({"schema": 1, "answers": {"agents": {"n": 1}},
                "errors": {"tools": "panicked", "files": "no files"}})
        );
    }
```

- [ ] **Step 2: Run:** `cargo test --test query_round` FAILS (clap: unrecognized subcommand `round`).
- [ ] **Step 3: Implement.** `query::round` is a pure function of a closure, so a panicking verb can be tested. `main.rs` refreshes the lineage inside the overview's closure.

```diff
--- a/src/main.rs
+++ b/src/main.rs
@@ -142,6 +142,16 @@ enum QueryWhat {
               value_parser = clap::value_parser!(u64).range(1..))]
         max_turns: u64,
     },
+    /// Several verbs over one load, in one object: `answers` and `errors`.
+    Round {
+        /// The verbs, comma separated (those that need no argument).
+        #[arg(long, value_delimiter = ',', required = true)]
+        verbs: Vec<String>,
+        /// The overview's per-turn charts keep this many of the latest turns.
+        #[arg(long, default_value_t = cctop::overview::DEFAULT_MAX_TURNS as u64,
+              value_parser = clap::value_parser!(u64).range(1..))]
+        max_turns: u64,
+    },
     /// The coach object: state line, four lights, the nudge, next, snoozed.
     Coach {
         /// Print the one-line status form instead of JSON.
@@ -742,10 +752,19 @@ fn query(q: QueryArgs) {
         }
         what => {
             let mut state = load_state_lines(&q.attach, q.lines);
-            let engine = cctop::advisor::Engine::for_state(&state);
-            state.advice = engine.current.clone();
-            state.advice_view.has_occupant = engine.occupant.is_some();
+            qy::take_advice(&mut state);
             match what {
+                QueryWhat::Round { verbs, max_turns } => {
+                    let round = qy::round(verbs, |verb| {
+                        if verb == "overview" {
+                            state.refresh_lineage();
+                        }
+                        qy::answer(&state, verb, *max_turns as usize)
+                    });
+                    // Not indented: the pane takes at most 4 MiB from a process.
+                    emit(&format!("{round}\n"));
+                    return;
+                }
                 QueryWhat::Summary => qy::summary(&state),
                 QueryWhat::Ledger { last } => qy::ledger_json(&state, *last),
                 QueryWhat::Tools => qy::tools(&state),
--- a/src/mcp.rs
+++ b/src/mcp.rs
@@ -57,9 +57,7 @@ fn target_of(args: &Value) -> Target {
 
 fn state_for(args: &Value) -> Result<crate::ui::State, String> {
     let mut state = crate::load::state(&target_of(args)).map_err(|e| e.to_string())?;
-    let engine = crate::advisor::Engine::for_state(&state);
-    state.advice = engine.current.clone();
-    state.advice_view.has_occupant = engine.occupant.is_some();
+    query::take_advice(&mut state);
     Ok(state)
 }
 
--- a/src/query.rs
+++ b/src/query.rs
@@ -791,6 +791,50 @@ pub fn overview(state: &State, max_turns: usize) -> Value {
     serde_json::to_value(o).unwrap_or(Value::Null)
 }
 
+/// The engine's word on the state, as `summary` counts it.
+pub fn take_advice(state: &mut State) {
+    let engine = advisor::Engine::for_state(state);
+    state.advice = engine.current.clone();
+    state.advice_view.has_occupant = engine.occupant.is_some();
+}
+
+/// What a verb without arguments answers. The overview shows the chain's cost
+/// only when its ancestors were read ([`State::refresh_lineage`]).
+pub fn answer(state: &State, verb: &str, max_turns: usize) -> Result<Value, String> {
+    Ok(match verb {
+        "summary" => summary(state),
+        "ledger" => ledger_json(state, None),
+        "tools" => tools(state),
+        "files" => files(state),
+        "agents" => agents(state),
+        "advice" => advice(state),
+        "dashboard" => dashboard(state),
+        "overview" => overview(state, max_turns),
+        "coach" => coach(state, None),
+        "prefix" => prefix(state),
+        "sources" => sources(state),
+        "lineage" => lineage(state),
+        "events" => events(state, None),
+        "baseline" => baseline(state.baseline.as_ref()),
+        _ => return Err(format!("{verb}: no such verb in this cctop version")),
+    })
+}
+
+/// `cctop query round`: several verbs over one load. `answers` holds what each
+/// verb prints on its own, `errors` why one did not answer.
+pub fn round(verbs: &[String], mut answer: impl FnMut(&str) -> Result<Value, String>) -> Value {
+    let (mut answers, mut errors) = (serde_json::Map::new(), serde_json::Map::new());
+    for verb in verbs {
+        // A verb that panics costs only itself, as when it ran on its own.
+        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(verb))) {
+            Ok(Ok(v)) => answers.insert(verb.clone(), v),
+            Ok(Err(e)) => errors.insert(verb.clone(), json!(e)),
+            Err(_) => errors.insert(verb.clone(), json!("panicked")),
+        };
+    }
+    json!({"schema": 1, "answers": answers, "errors": errors})
+}
+
 /// The `--max-budget-usd` budget with its ratio and halt ETA (`null` without one).
 fn budget_value(state: &State) -> Value {
     let (Some((used, total, remaining)), Some((text, ratio, eta))) =
@@ -991,6 +1035,26 @@ mod tests {
     /// The no-prose rule (mod-pane US-001): a session whose prompt and tool
     /// output carry distinctive text; none of it reaches `cctop query coach`
     /// or `cctop query advice`, while the full words do.
+    #[test]
+    fn a_verb_that_panics_or_fails_costs_only_itself() {
+        let verbs = ["tools", "files", "agents"].map(String::from);
+        let mut asked = Vec::new();
+        let r = round(&verbs, |verb| {
+            asked.push(verb.to_string());
+            match verb {
+                "tools" => panic!("a bug in one verb"),
+                "files" => Err("no files".into()),
+                _ => Ok(json!({"n": 1})),
+            }
+        });
+        assert_eq!(asked, verbs);
+        assert_eq!(
+            r,
+            json!({"schema": 1, "answers": {"agents": {"n": 1}},
+                "errors": {"tools": "panicked", "files": "no files"}})
+        );
+    }
+
     #[test]
     fn coach_and_advice_carry_no_prose() {
         use crate::transcript::Line;
```

- [ ] **Step 4:** `cargo test --test query_round -- --nocapture` (prints the two CPU figures), `cargo test query::tests`, `make check`. Commit: `Query: round answers several verbs over one load (#70)`.

### Task 3: The transcript is applied while it is read

**Files:** `src/tail.rs`.

- [ ] **Step 1: Failing tests** (in `tail::tests`; included in the diff below):
  - `a_line_is_given_out_before_the_rest_of_the_file_is_read`: a counting `Read` behind a `BufReader` serves 20,000 lines. At every callback it has served at most `lines × line length + 64 KiB`. All lines arrive, and the byte count equals the input.
  - `a_reader_goes_on_where_it_ended`: no file gives nothing; a whole line comes out while a line cut inside `é` waits; nothing new gives nothing; the rest of the cut line, without its newline, comes out once; the next line comes out; a shorter file gives `Err(Rewound)`, then its line; a file renamed over the path makes `is_replaced()` true.
  - `a_reader_that_is_stopped_reads_on_from_the_next_line`: a `Break` after two lines, then the next read gives line 3.
- [ ] **Step 2: Run:** `cargo test --lib tail::` FAILS to compile (`Reader` missing). Note the unrelated picker failure in "Not in this ticket" when you filter.
- [ ] **Step 3: Implement.** `Worker::read_new` is replaced by the `Reader`. `ReadStop::ReceiverGone` becomes a flag set by the callback. `parse_file` streams.

```diff
--- a/src/tail.rs
+++ b/src/tail.rs
@@ -5,7 +5,8 @@
 //! do not deliver events. Truncation or rotation restarts from byte 0.
 
 use std::fs::File;
-use std::io::{Read, Seek, SeekFrom};
+use std::io::{BufRead, BufReader, Seek, SeekFrom};
+use std::ops::ControlFlow;
 use std::path::{Path, PathBuf};
 use std::sync::atomic::{AtomicBool, Ordering};
 use std::sync::{mpsc as std_mpsc, Arc};
@@ -84,10 +85,92 @@ impl Drop for Tailer {
     }
 }
 
-enum ReadStop {
-    /// File shrank: offset reset to 0, caller should re-read immediately.
-    Rewound,
-    ReceiverGone,
+/// The file shrank: the [`Reader`] is back at byte 0 and gave out nothing.
+#[derive(Debug, PartialEq, Eq)]
+pub struct Rewound;
+
+/// Reads a JSONL file from where the last read ended, one parsed line at a
+/// time: only the line being parsed is held in memory.
+#[derive(Debug)]
+pub struct Reader {
+    path: PathBuf,
+    offset: u64,
+    /// The last line, while its newline is not there yet.
+    partial: Vec<u8>,
+    /// Device and inode of the file first read.
+    file: Option<(u64, u64)>,
+}
+
+impl Reader {
+    pub fn new(path: impl AsRef<Path>) -> Reader {
+        Reader {
+            path: path.as_ref().to_path_buf(),
+            offset: 0,
+            partial: Vec::new(),
+            file: None,
+        }
+    }
+
+    /// Whether another file took the place of the one being read.
+    pub fn is_replaced(&self) -> bool {
+        self.file.is_some() && file_id(std::fs::metadata(&self.path)) != self.file
+    }
+
+    /// Whether the file has something this reader did not read yet.
+    pub fn is_behind(&self) -> bool {
+        std::fs::metadata(&self.path).is_ok_and(|m| m.len() != self.offset)
+    }
+
+    /// Calls `each` for every line since the last read, blank and unreadable
+    /// ones left out, until it breaks. A last line without its newline counts
+    /// once it is whole JSON. A missing file has no lines.
+    pub fn read(&mut self, each: impl FnMut(Line) -> ControlFlow<()>) -> Result<(), Rewound> {
+        let Ok(mut file) = File::open(&self.path) else {
+            return Ok(());
+        };
+        let meta = file.metadata();
+        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
+        self.file = self.file.or(file_id(meta));
+        if len < self.offset {
+            self.offset = 0;
+            self.partial.clear();
+            return Err(Rewound);
+        }
+        if len == self.offset || file.seek(SeekFrom::Start(self.offset)).is_err() {
+            return Ok(());
+        }
+        self.offset += read_lines(&mut BufReader::new(file), &mut self.partial, each);
+        Ok(())
+    }
+}
+
+fn file_id(meta: std::io::Result<std::fs::Metadata>) -> Option<(u64, u64)> {
+    use std::os::unix::fs::MetadataExt;
+    meta.ok().map(|m| (m.dev(), m.ino()))
+}
+
+/// The lines of `input`, the first one continuing `partial`; what follows the
+/// last newline stays there. Returns the bytes read.
+fn read_lines(
+    input: &mut impl BufRead,
+    partial: &mut Vec<u8>,
+    mut each: impl FnMut(Line) -> ControlFlow<()>,
+) -> u64 {
+    let mut read = 0;
+    loop {
+        let before = partial.len();
+        // An error ends the read like the end of the file does.
+        let _ = input.read_until(b'\n', partial);
+        read += (partial.len() - before) as u64;
+        let is_whole = partial.last() == Some(&b'\n');
+        let line = Line::parse(String::from_utf8_lossy(partial).trim());
+        if is_whole || line.is_ok() {
+            partial.clear();
+        }
+        if line.is_ok_and(|l| each(l).is_break()) || !is_whole {
+            return read;
+        }
+    }
 }
 
 struct Worker {
@@ -113,8 +196,7 @@ impl Worker {
         // as soon as the file exists (and again after it is replaced).
         let mut file_watched = false;
 
-        let mut offset: u64 = 0;
-        let mut partial = Vec::new();
+        let mut reader = Reader::new(&self.path);
         loop {
             if self.stop.load(Ordering::Relaxed) {
                 return;
@@ -124,9 +206,18 @@ impl Worker {
                     file_watched = w.watch(&self.path, RecursiveMode::NonRecursive).is_ok();
                 }
             }
-            match self.read_new(&mut offset, &mut partial) {
+            let mut is_receiver_gone = false;
+            let read = reader.read(|line| match self.tx.send(line) {
+                Ok(()) => ControlFlow::Continue(()),
+                Err(_) => {
+                    is_receiver_gone = true;
+                    ControlFlow::Break(())
+                }
+            });
+            match read {
+                Ok(()) if is_receiver_gone => return,
                 Ok(()) => {}
-                Err(ReadStop::Rewound) => {
+                Err(Rewound) => {
                     // The inode may have changed; re-arm the file watch and
                     // read the new content right away.
                     if let Some(w) = watcher.as_mut() {
@@ -135,67 +226,27 @@ impl Worker {
                     file_watched = false;
                     continue;
                 }
-                Err(ReadStop::ReceiverGone) => return,
             }
             // Block until an event or the poll interval; drain bursts.
             let _ = ev_rx.recv_timeout(POLL_INTERVAL);
             while ev_rx.try_recv().is_ok() {}
         }
     }
-
-    /// Read everything after `offset`, emit complete lines, keep the tail.
-    fn read_new(&self, offset: &mut u64, partial: &mut Vec<u8>) -> Result<(), ReadStop> {
-        let Ok(mut file) = File::open(&self.path) else {
-            return Ok(());
-        };
-        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
-        if len < *offset {
-            // Truncated or rotated: start over.
-            *offset = 0;
-            partial.clear();
-            return Err(ReadStop::Rewound);
-        }
-        if len == *offset {
-            return Ok(());
-        }
-        if file.seek(SeekFrom::Start(*offset)).is_err() {
-            return Ok(());
-        }
-        let mut buf = Vec::with_capacity((len - *offset) as usize);
-        if file.read_to_end(&mut buf).is_err() {
-            return Ok(());
-        }
-        *offset += buf.len() as u64;
-        partial.extend_from_slice(&buf);
-
-        let mut start = 0;
-        while let Some(nl) = partial[start..].iter().position(|&b| b == b'\n') {
-            let end = start + nl;
-            let text = String::from_utf8_lossy(&partial[start..end]);
-            let text = text.trim();
-            if !text.is_empty() {
-                if let Ok(line) = Line::parse(text) {
-                    if self.tx.send(line).is_err() {
-                        return Err(ReadStop::ReceiverGone);
-                    }
-                }
-            }
-            start = end + 1;
-        }
-        partial.drain(..start);
-        Ok(())
-    }
 }
 
-/// Parse a whole file synchronously (used by `query` and benchmarks).
+/// Parse a whole file synchronously (benchmarks, and callers that need the
+/// lines more than once).
 pub fn parse_file(path: impl AsRef<Path>) -> std::io::Result<Vec<Line>> {
-    let text = std::fs::read_to_string(path)?;
-    Ok(text
-        .lines()
-        .map(str::trim)
-        .filter(|l| !l.is_empty())
-        .filter_map(|l| Line::parse(l).ok())
-        .collect())
+    let mut out = Vec::new();
+    read_lines(
+        &mut BufReader::new(File::open(path)?),
+        &mut Vec::new(),
+        |line| {
+            out.push(line);
+            ControlFlow::Continue(())
+        },
+    );
+    Ok(out)
 }
 
 #[cfg(test)]
@@ -222,6 +273,93 @@ mod tests {
             .expect("tailer alive")
     }
 
+    /// Hands out `data` and counts the bytes taken.
+    struct Counted<'a>(&'a [u8], &'a std::cell::Cell<usize>);
+
+    impl std::io::Read for Counted<'_> {
+        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
+            let n = std::io::Read::read(&mut self.0, buf)?;
+            self.1.set(self.1.get() + n);
+            Ok(n)
+        }
+    }
+
+    #[test]
+    fn a_line_is_given_out_before_the_rest_of_the_file_is_read() {
+        let text = (0..20_000).map(|n| line(n) + "\n").collect::<String>();
+        let taken = std::cell::Cell::new(0);
+        let mut lines = 0;
+        let mut input = BufReader::new(Counted(text.as_bytes(), &taken));
+        let read = read_lines(&mut input, &mut Vec::new(), |_| {
+            lines += 1;
+            assert!(taken.get() <= lines * line(19_999).len() + 64 * 1024);
+            ControlFlow::Continue(())
+        });
+        assert_eq!((lines, read), (20_000, text.len() as u64));
+    }
+
+    /// What one read gives out, by timestamp.
+    fn read(r: &mut Reader) -> Result<Vec<String>, Rewound> {
+        let mut out = Vec::new();
+        r.read(|l| {
+            if let Line::QueueOperation(q) = l {
+                out.push(q.timestamp.unwrap());
+            }
+            ControlFlow::Continue(())
+        })?;
+        Ok(out)
+    }
+
+    #[test]
+    fn a_reader_goes_on_where_it_ended() {
+        let path = temp("reader");
+        let _ = std::fs::remove_file(&path);
+        let mut r = Reader::new(&path);
+        assert_eq!(read(&mut r).unwrap(), [""; 0], "no file yet");
+        // Line 1 whole, line 2 cut in the middle of a character.
+        let two = line(2).replace('2', "é2");
+        let cut = two.find('é').unwrap() + 1;
+        let mut f = File::create(&path).unwrap();
+        f.write_all(format!("{}\nnot json\n\n", line(1)).as_bytes())
+            .unwrap();
+        f.write_all(&two.as_bytes()[..cut]).unwrap();
+        assert_eq!(read(&mut r).unwrap(), ["1"]);
+        assert_eq!(read(&mut r).unwrap(), [""; 0], "nothing new");
+        // The rest of it, without its newline: whole JSON counts, once.
+        f.write_all(&two.as_bytes()[cut..]).unwrap();
+        assert_eq!(read(&mut r).unwrap(), ["é2"]);
+        f.write_all(format!("\n{}\n", line(3)).as_bytes()).unwrap();
+        assert_eq!(read(&mut r).unwrap(), ["3"]);
+        assert!(!r.is_behind() && !r.is_replaced());
+        // Shorter: said once, then from the start.
+        std::fs::write(&path, line(4)).unwrap();
+        assert!(r.is_behind());
+        assert_eq!(read(&mut r), Err(Rewound));
+        assert_eq!(read(&mut r).unwrap(), ["4"]);
+        std::fs::write(path.with_extension("new"), line(5)).unwrap();
+        std::fs::rename(path.with_extension("new"), &path).unwrap();
+        assert!(r.is_replaced());
+    }
+
+    #[test]
+    fn a_reader_that_is_stopped_reads_on_from_the_next_line() {
+        let path = temp("reader-stop");
+        std::fs::write(&path, format!("{}\n{}\n{}\n", line(1), line(2), line(3))).unwrap();
+        let mut r = Reader::new(&path);
+        let mut seen = 0;
+        r.read(|_| {
+            seen += 1;
+            if seen == 2 {
+                ControlFlow::Break(())
+            } else {
+                ControlFlow::Continue(())
+            }
+        })
+        .unwrap();
+        assert_eq!(seen, 2);
+        assert_eq!(read(&mut r).unwrap(), ["3"]);
+    }
+
     #[tokio::test]
     async fn existing_content_then_fifty_appends_in_order() {
         let path = temp("append");
```

- [ ] **Step 4:** `cargo test tail && make check`. Commit: `Tail: a transcript is applied line by line while it is read (#70)`.

### Task 4: `load::Session`: the transcript's state kept, the rest built on a clone

**Files:** `src/agents.rs`, `src/team.rs`, `src/load.rs`, `src/ui/state.rs`, `src/tools.rs`, `src/files.rs`, `src/events.rs`, `src/prefix.rs`.

No new test. This task changes no output: the existing suite (it loads every fixture through `state_from_prefix`), `tests/query_round.rs` and the byte comparison below are its tests.

- [ ] **Step 1: `Clone`.** Add `Clone` to the derives of `State`, `tools::Stats`, `files::Files`, `files::PendingRead`, `events::Log` and `prefix::Prefix`. Add `PartialEq` to `SessionInfo`.
- [ ] **Step 2: Collectors.** `agents::load` and `team::load` become a fresh `Collector`'s `read`. An agent is built again when its meta file changed, because the meta can land after the transcript. A member's transcripts are read on only while the earlier ones did not grow.

```diff
--- a/src/agents.rs
+++ b/src/agents.rs
@@ -2,7 +2,9 @@
 //! `<projects>/<slug>/<sessionId>/subagents/agent-<id>.jsonl` with an
 //! `agent-<id>.meta.json` describing type, model and description.
 
+use std::collections::hash_map::Entry;
 use std::collections::{BTreeMap, HashMap, HashSet};
+use std::ops::ControlFlow;
 use std::path::{Path, PathBuf};
 use std::sync::mpsc as std_mpsc;
 
@@ -11,7 +13,7 @@ use serde::Deserialize;
 
 use crate::metrics::cost::parse_ts_ms;
 use crate::metrics::Usage;
-use crate::tail::{parse_file, Tailer};
+use crate::tail::Tailer;
 use crate::transcript::{AssistantBlock, Line, TaskNotification};
 
 /// After this long with no new lines, an agent whose last event was a
@@ -660,26 +662,82 @@ pub fn id_from_path(p: &Path) -> Option<String> {
     (p.extension().is_some_and(|e| e == "jsonl")).then(|| id.to_string())
 }
 
+fn meta_path(dir: &Path, id: &str) -> PathBuf {
+    dir.join(format!("agent-{id}.meta.json"))
+}
+
 fn read_meta(dir: &Path, id: &str) -> Meta {
-    std::fs::read_to_string(dir.join(format!("agent-{id}.meta.json")))
-        .ok()
-        .and_then(|t| serde_json::from_str(&t).ok())
+    parse_meta(std::fs::read_to_string(meta_path(dir, id)).ok().as_deref())
+}
+
+fn parse_meta(text: Option<&str>) -> Meta {
+    text.and_then(|t| serde_json::from_str(t).ok())
         .unwrap_or_default()
 }
 
 /// Read all agents under `session_dir/subagents` once (no following),
 /// workflow agents included.
 pub fn load(session_dir: &Path) -> BTreeMap<String, Agent> {
-    let dir = session_dir.join("subagents");
-    let mut out = BTreeMap::new();
-    for (p, id, run) in agent_files(&dir) {
-        let lines = parse_file(&p).unwrap_or_default();
-        let meta_dir = p.parent().unwrap_or(&dir);
-        let mut a = Agent::from_lines(&id, read_meta(meta_dir, &id), &lines);
-        a.workflow = run;
-        out.insert(id, a);
+    Collector::default().read(session_dir)
+}
+
+/// Reads the agents of one session again and again: of a transcript it has
+/// read before, only what is new.
+#[derive(Debug, Default)]
+pub struct Collector {
+    files: HashMap<PathBuf, Followed>,
+}
+
+#[derive(Debug)]
+struct Followed {
+    lines: crate::tail::Reader,
+    /// The meta file the agent was made with: it can land after the transcript.
+    meta: Option<String>,
+    agent: Agent,
+}
+
+impl Followed {
+    fn new(path: &Path, id: &str, meta: Option<String>) -> Followed {
+        Followed {
+            lines: crate::tail::Reader::new(path),
+            agent: Agent::new(id, parse_meta(meta.as_deref())),
+            meta,
+        }
+    }
+
+    fn read(&mut self) -> Result<(), crate::tail::Rewound> {
+        let agent = &mut self.agent;
+        self.lines.read(|line| {
+            agent.push(&line);
+            ControlFlow::Continue(())
+        })
+    }
+}
+
+impl Collector {
+    pub fn read(&mut self, session_dir: &Path) -> BTreeMap<String, Agent> {
+        let dir = session_dir.join("subagents");
+        let mut out = BTreeMap::new();
+        for (path, id, run) in agent_files(&dir) {
+            let meta = std::fs::read_to_string(meta_path(path.parent().unwrap_or(&dir), &id)).ok();
+            let file = match self.files.entry(path.clone()) {
+                Entry::Occupied(e) if e.get().meta == meta && !e.get().lines.is_replaced() => {
+                    e.into_mut()
+                }
+                e => e
+                    .insert_entry(Followed::new(&path, &id, meta.clone()))
+                    .into_mut(),
+            };
+            if file.read().is_err() {
+                *file = Followed::new(&path, &id, meta);
+                let _ = file.read();
+            }
+            let mut a = file.agent.clone();
+            a.workflow = run;
+            out.insert(id, a);
+        }
+        out
     }
-    out
 }
 
 /// Live view of `session_dir/subagents`: discovers new agent transcripts and
```

```diff
--- a/src/team.rs
+++ b/src/team.rs
@@ -28,7 +28,7 @@ use crate::agents::{FAILED_AFTER_MS, IDLE_MS};
 use crate::harness_facts::teams as facts;
 use crate::metrics::cost::{parse_ts_ms, Cost, CostTracker, Pricing};
 use crate::metrics::Aggregate;
-use crate::tail::{parse_file, Tailer};
+use crate::tail::Tailer;
 use crate::tools::AgentSpawn;
 use crate::transcript::{AssistantBlock, Line};
 
@@ -228,6 +228,22 @@ impl Teammate {
         }
     }
 
+    /// Everything [`Teammate::push`] takes from lines, from a member that was
+    /// told only the lines.
+    fn take_lines(&mut self, told: Teammate) {
+        self.agg = told.agg;
+        self.cost = told.cost;
+        self.first_line_at = told.first_line_at;
+        self.last_line_at = told.last_line_at;
+        self.known_at = self.known_at.into_iter().chain(told.known_at).min();
+        self.ended_by_ledger = told.ended_by_ledger;
+        self.pending_tool_uses = told.pending_tool_uses;
+        self.last_api_error_at = told.last_api_error_at;
+        if let Some(m) = &self.agg.model {
+            self.model = m.clone();
+        }
+    }
+
     /// Its money: Claude Code's own `cost-state` where one exists, priced
     /// after it (or throughout, while it runs); `None` without a
     /// transcript or a priceable call.
@@ -756,45 +772,140 @@ pub fn load(
     pricing: &Pricing,
     now_ms: i64,
 ) -> Option<Team> {
-    let name = team_name(&lead.session_id)?;
-    let mut team = Team {
-        name: name.clone(),
-        source: Source::Transcripts,
-        members: BTreeMap::new(),
-        looked_in: Vec::new(),
-        dir_seen: false,
-    };
-    let cfg = layout.config.as_deref().and_then(Config::read);
-    if let Some(cfg) = &cfg {
-        if cfg.name == name || cfg.lead_session_id == lead.session_id || cfg.name.is_empty() {
-            team.apply_config(cfg, pricing, now_ms);
+    Collector::default().read(lead, layout, spawns, projects, pricing, now_ms)
+}
+
+/// Builds the team again and again: of a transcript it has read before, only
+/// what is new. The members' other facts (config, spawns) are taken afresh.
+#[derive(Debug, Default)]
+pub struct Collector {
+    /// Transcripts whose head settles whose they are; a shorter one without
+    /// a team key is looked at again.
+    heads: HashMap<PathBuf, Option<Head>>,
+    /// What a member's transcripts say, by member name.
+    members: HashMap<String, Followed>,
+}
+
+/// One member's transcripts, in the order they were read, and a member that
+/// was told nothing but their lines.
+#[derive(Debug)]
+struct Followed {
+    files: Vec<(PathBuf, crate::tail::Reader)>,
+    told: Teammate,
+}
+
+impl Followed {
+    /// Whether `paths` can be read on from here with every line in order:
+    /// only the last file grew, or files came after it.
+    fn continues(&self, paths: &[PathBuf]) -> bool {
+        self.files.len() <= paths.len()
+            && self.files.iter().zip(paths).all(|((p, _), q)| p == q)
+            && self.files.iter().all(|(_, r)| !r.is_replaced())
+            && self
+                .files
+                .iter()
+                .take(paths.len() - 1)
+                .all(|(_, r)| !r.is_behind())
+    }
+
+    /// Reads what is new; false when a file shrank under the reader.
+    fn read(&mut self, paths: &[PathBuf]) -> bool {
+        for path in &paths[self.files.len()..] {
+            self.files
+                .push((path.clone(), crate::tail::Reader::new(path)));
         }
+        let told = &mut self.told;
+        self.files.iter_mut().all(|(_, r)| {
+            r.read(|line| {
+                told.push(&line);
+                std::ops::ControlFlow::Continue(())
+            })
+            .is_ok()
+        })
     }
-    team.apply_spawns(spawns, pricing, now_ms);
-    // The one-shot read always scans (FR-7: a finished session's team is
-    // in the transcripts alone); the files older than the lead's first
-    // line are skipped by `candidates`, and the heads are ten lines each.
-    for dir in layout.scan_dirs_with(cfg.as_ref(), projects) {
-        if !dir.is_dir() {
-            continue;
+}
+
+impl Collector {
+    fn head(&mut self, path: &Path) -> Option<Head> {
+        if let Some(head) = self.heads.get(path) {
+            return head.clone();
         }
-        team.looked_in.push(dir.clone());
-        for (path, _) in candidates(&dir, lead) {
-            let Ok(head) = read_head(&path) else {
-                continue;
-            };
-            if head.team != name {
+        let head = read_head(path);
+        if !matches!(head, Err(lines) if lines < facts::HEAD_SCAN_LINES) {
+            self.heads.insert(path.to_path_buf(), head.clone().ok());
+        }
+        head.ok()
+    }
+
+    /// What the transcripts of `name` say, read on from the last time.
+    fn told(&mut self, name: &str, paths: &[PathBuf], pricing: &Pricing) -> Teammate {
+        let fresh = || Followed {
+            files: Vec::new(),
+            told: Teammate::new(name, pricing.clone()),
+        };
+        let mut f = match self.members.remove(name) {
+            Some(f) if f.continues(paths) => f,
+            _ => fresh(),
+        };
+        if !f.read(paths) {
+            f = fresh();
+            f.read(paths);
+        }
+        let told = f.told.clone();
+        self.members.insert(name.to_string(), f);
+        told
+    }
+
+    pub fn read(
+        &mut self,
+        lead: &Lead,
+        layout: &Layout,
+        spawns: &[AgentSpawn],
+        projects: Option<&Path>,
+        pricing: &Pricing,
+        now_ms: i64,
+    ) -> Option<Team> {
+        let name = team_name(&lead.session_id)?;
+        let mut team = Team {
+            name: name.clone(),
+            source: Source::Transcripts,
+            members: BTreeMap::new(),
+            looked_in: Vec::new(),
+            dir_seen: false,
+        };
+        let cfg = layout.config.as_deref().and_then(Config::read);
+        if let Some(cfg) = &cfg {
+            if cfg.name == name || cfg.lead_session_id == lead.session_id || cfg.name.is_empty() {
+                team.apply_config(cfg, pricing, now_ms);
+            }
+        }
+        team.apply_spawns(spawns, pricing, now_ms);
+        // Each member's transcripts, in the order they are found.
+        let mut transcripts: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
+        // The one-shot read always scans (FR-7: a finished session's team is
+        // in the transcripts alone); the files older than the lead's first
+        // line are skipped by `candidates`, and the heads are ten lines each.
+        for dir in layout.scan_dirs_with(cfg.as_ref(), projects) {
+            if !dir.is_dir() {
                 continue;
             }
-            let t = team.member(&head.agent, pricing);
-            t.session_id = head.session_id.clone();
-            t.path = Some(path.clone());
-            for line in parse_file(&path).unwrap_or_default() {
-                t.push(&line);
+            team.looked_in.push(dir.clone());
+            for (path, _) in candidates(&dir, lead) {
+                let Some(head) = self.head(&path).filter(|h| h.team == name) else {
+                    continue;
+                };
+                let t = team.member(&head.agent, pricing);
+                t.session_id = head.session_id;
+                t.path = Some(path.clone());
+                transcripts.entry(head.agent).or_default().push(path);
             }
         }
+        for (member, paths) in transcripts {
+            let told = self.told(&member, &paths, pricing);
+            team.member(&member, pricing).take_lines(told);
+        }
+        (!team.members.is_empty()).then_some(team)
     }
-    (!team.members.is_empty()).then_some(team)
 }
 
 /// Live view of a team: a notify watch on the team directory (membership,
@@ -1072,6 +1183,7 @@ impl TeamWatcher {
 #[cfg(test)]
 mod tests {
     use super::*;
+    use crate::tail::parse_file;
 
     fn fixture(name: &str) -> PathBuf {
         Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{name}.jsonl"))
```

- [ ] **Step 3: `Session`.** The body of `state_from_prefix` moves into `Session::open` (Pricing, info, the transcript through the `Reader`, stopping at `n` lines) and `Session::complete` (everything after the transcript, unchanged, in the same order). The hook spool, history, insights and workflow records keep their reader in the `Session`. Shown with `git diff -w`. The `info` field and `read_on` come in Task 5.

```diff
--- a/src/load.rs
+++ b/src/load.rs
@@ -2,6 +2,7 @@
 //! TUI start-up, `cctop query` and `cctop advise`, so every number comes from
 //! the same collectors.
 
+use std::ops::ControlFlow;
 use std::path::{Path, PathBuf};
 
 use crate::discover::{self, DiscoverError, Query};
@@ -162,35 +163,100 @@ pub fn state_from(transcript: &Path, info: SessionInfo) -> State {
 /// `CCTOP_FAKE_NOW` (epoch ms) moves the clock of a dead session past its
 /// last line, for renders of an idle moment.
 pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> State {
-    let mut state = State::new(crate::metrics::Pricing::load());
-    state.session = info;
-    state.now_ms = crate::app::now_ms();
-    state.clock_override = std::env::var_os("CCTOP_FAKE_NOW").is_some();
-    state.transcript = Some(transcript.to_path_buf());
+    Session::open(transcript, info, n).into_state()
+}
+
+/// One session, read so far: what was read is kept, so the next state costs
+/// only what is new. Every state is put together in one order (the
+/// transcript, the agents, the team, the spools), so it equals a fresh load
+/// of the same files.
+pub struct Session {
+    transcript: PathBuf,
+    /// The lines asked for: all, or a point in time.
+    n: usize,
+    /// What the transcript's lines say, and nothing else.
+    told: State,
+    lines: crate::tail::Reader,
+    agents: crate::agents::Collector,
+    team: crate::team::Collector,
+    hooks: crate::hooks::Watcher,
+    hook_events: Vec<crate::hooks::HookEvent>,
+    /// `~/.claude/history.jsonl` and what it said so far; live sessions only.
+    history: Option<(crate::history::Tailer, crate::history::History)>,
+    /// Read again only when their files change.
+    insights: (Option<crate::insights::Insights>, Option<i64>),
+    workflow_records: Vec<crate::workflow_runs::WorkflowRecord>,
+}
+
+impl Session {
+    /// Reads the transcript's first `n` lines.
+    pub fn open(transcript: &Path, info: SessionInfo, n: usize) -> Session {
         #[cfg(test)]
-    tests::LOADS.with(|n| n.borrow_mut().push(transcript.to_path_buf()));
-    for line in crate::transcript::parse_file(transcript)
-        .unwrap_or_default()
-        .into_iter()
-        .take(n)
-    {
-        state.apply(&line);
+        tests::LOADS.with(|l| l.borrow_mut().push(transcript.to_path_buf()));
+        let mut told = State::new(crate::metrics::Pricing::load());
+        told.session = info.clone();
+        told.transcript = Some(transcript.to_path_buf());
+        let mut session = Session {
+            transcript: transcript.to_path_buf(),
+            n,
+            told,
+            lines: crate::tail::Reader::new(transcript),
+            agents: Default::default(),
+            team: Default::default(),
+            hooks: crate::hooks::Watcher::new(&crate::status::cctop_dir(), &info.session_id),
+            hook_events: Vec::new(),
+            history: crate::history::default_path()
+                .filter(|_| info.pid.is_some())
+                .map(|p| (crate::history::Tailer::new(&p), Default::default())),
+            insights: Default::default(),
+            workflow_records: Vec::new(),
+        };
+        let _ = session.read_lines();
+        session
+    }
+
+    fn read_lines(&mut self) -> Result<(), crate::tail::Rewound> {
+        let (told, n) = (&mut self.told, self.n);
+        if told.lines_seen >= n {
+            return Ok(());
+        }
+        self.lines.read(|line| {
+            told.apply(&line);
+            if told.lines_seen < n {
+                ControlFlow::Continue(())
+            } else {
+                ControlFlow::Break(())
             }
-    state.merge_agents(&crate::agents::load(&transcript.with_extension("")));
-    state.workflow_journals =
-        crate::agents::workflow_journals(&transcript.with_extension("").join("subagents"));
-    state.workflow_records = crate::workflow_runs::read_records(
-        &transcript.with_extension(""),
+        })
+    }
+
+    pub fn into_state(mut self) -> State {
+        let told = std::mem::take(&mut self.told);
+        self.complete(told)
+    }
+
+    /// What stands beside the transcript: subagents, prefix files, the
+    /// status-line sample, the spools and the account's files.
+    fn complete(&mut self, mut state: State) -> State {
+        let transcript = self.transcript.clone();
+        let session_dir = transcript.with_extension("");
+        state.now_ms = crate::app::now_ms();
+        state.clock_override = std::env::var_os("CCTOP_FAKE_NOW").is_some();
+        state.merge_agents(&self.agents.read(&session_dir));
+        state.workflow_journals = crate::agents::workflow_journals(&session_dir.join("subagents"));
+        self.workflow_records = crate::workflow_runs::read_records(
+            &session_dir,
             &state.workflow_journals,
-        &[],
+            &self.workflow_records,
         );
+        state.workflow_records = self.workflow_records.clone();
         if let Some(teams) = crate::agents::teams_dir() {
             state.teammates = crate::agents::teammates(&teams, &state.session.session_id);
         }
         if !state.session.alive {
             state.session.ended_at_ms = state.last_line_at_ms;
         }
-    state.team = load_team(transcript, &state);
+        state.team = read_team(&mut self.team, &transcript, &state);
         if let Some(t) = state.team.as_mut() {
             t.note_idle_from_spools(
                 &crate::hooks::spool_dir(&crate::status::cctop_dir()),
@@ -207,7 +273,7 @@ pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> Stat
         }
         // The pane's spool describes the window now: never for a point in time
         // (`--lines`) or a fixture file (no session id).
-    if n == usize::MAX && !state.session.session_id.is_empty() {
+        if self.n == usize::MAX && !state.session.session_id.is_empty() {
             if let Some(s) = crate::context_spool::read(&state.session.session_id) {
                 state.apply_context_spool(s);
             }
@@ -221,27 +287,26 @@ pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> Stat
             state.load_autocompact();
             state.load_hooks_missing();
             if let Some(dir) = crate::insights::default_dir() {
+                (state.insights, state.insights_mtime) = self.insights.clone();
                 state.refresh_insights(&dir);
+                self.insights = (state.insights.clone(), state.insights_mtime);
             }
         }
         state.load_pane_facts();
-    let mut hooks =
-        crate::hooks::Watcher::new(&crate::status::cctop_dir(), &state.session.session_id);
-    for ev in hooks.poll() {
-        state.apply_hook(&ev);
+        self.hook_events.extend(self.hooks.poll());
+        for ev in &self.hook_events {
+            state.apply_hook(ev);
         }
         // The person's slash commands and paste sizes for a live session.
-    if state.session.pid.is_some() {
-        if let Some(path) = crate::history::default_path() {
-            let rows = crate::history::Tailer::new(&path).poll();
-            let (id, cwd) = (state.session.session_id.clone(), state.session.cwd.clone());
-            state.history.absorb(&rows, &id, &cwd);
-        }
+        if let Some((rows, history)) = &mut self.history {
+            let (id, cwd) = (&state.session.session_id, &state.session.cwd);
+            history.absorb(&rows.poll(), id, cwd);
+            state.history = history.clone();
         }
         // Your last-7-days medians are an account fact too: never beside a
         // fixture file, so its query output is the same on every machine. Read
         // from the cache as it is; a stale one is recomputed behind us, since a
-    // compute inline outlasts the pane's 5 s timeout (issue #15).
+        // compute inline outlasts the pane's timeout (issue #15).
         if state.session.pid.is_some() {
             state.baseline =
                 crate::baseline::load_or_refresh(&crate::status::cctop_dir(), state.now_ms, || {
@@ -250,6 +315,7 @@ pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> Stat
         }
         state
     }
+}
 
 /// The running binary, when it is `cctop` itself: a test binary is not.
 pub(crate) fn own_exe() -> Option<PathBuf> {
@@ -299,12 +365,20 @@ pub fn team_lead(transcript: &Path, state: &State) -> crate::team::Lead {
 /// and `<stem>.team.json` beside a fixture, the team directory and the
 /// project directories for a live or archived session.
 pub fn load_team(transcript: &Path, state: &State) -> Option<crate::team::Team> {
+    read_team(&mut Default::default(), transcript, state)
+}
+
+fn read_team(
+    team: &mut crate::team::Collector,
+    transcript: &Path,
+    state: &State,
+) -> Option<crate::team::Team> {
     let lead = team_lead(transcript, state);
     let name = crate::team::team_name(&lead.session_id)?;
     let teams = crate::agents::teams_dir();
     let layout = crate::team::Layout::for_transcript(transcript, Some(&name), teams.as_deref());
     let projects = crate::baseline::default_projects_dir();
-    crate::team::load(
+    team.read(
         &lead,
         &layout,
         &state.tools.agent_spawns,
```

- [ ] **Step 4: Same bytes.** Build the base binary first (`git stash` is shared: use `git worktree add <tmp> 8036c59 && cargo build --release` there, or copy `target/release/cctop` aside before building). Then compare the 14 verbs on every fixture, whole and with `--lines 700`, with an empty `HOME` and, for `session-w-live`, `CCTOP_FAKE_NOW=$(cat fixtures/session-w-live.now)`. Expect 280 identical outputs. Compare peak RSS of `query summary` on fixture B (`/usr/bin/time -l`): expect less than the base, which measured 10.4–11.8 MB.
- [ ] **Step 5:** `make check`. Commit: `Load: a session keeps what its transcript said and builds the rest on a copy (#70)`.

### Task 5: `cctop mcp` keeps the session

**Files:** `src/load.rs`, `src/mcp.rs`, `tests/mcp_kept.rs` (new), `docs/mcp.md`.

- [ ] **Step 1: Failing unit test** (`load::tests`, in the diff below): `a_kept_session_is_opened_once_and_reads_on_until_its_file_is_replaced`. Four appends are each seen (`lines_seen` 1…4) with one entry in `LOADS`. A shorter file and then a file renamed over the path are each opened again (`LOADS` grows to 3), and `lines_seen` is right after each.
- [ ] **Step 2: The equality test.** Create `tests/mcp_kept.rs`. It runs one `cctop mcp` over a live session in a temporary `HOME` (a registry entry with the test's own pid) that grows in four steps. Each step adds:
  - the lead's transcript (fixture D), with a line cut in half and finished after the first comparison;
  - two transcripts for each team member;
  - subagent files, with the meta file landing one step late;
  - hook events in `~/.cctop/events`;
  - the team config at step 2.

  At every step, each of nine tools must equal a fresh `cctop query round` at that moment. At the end it checks that the team (2 read) and the four `settings changed` events were really there. Then a longer transcript is renamed over the path.

```rust
//! `cctop mcp` keeps the session between two calls. Over a live session that
//! grows in every way it can, each tool still answers what a fresh
//! `cctop query` prints at the same moment.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

const SESSION: &str = "afd065d3-054a-5984-b05e-c46a3fa0a9ca";
const TOOLS: [&str; 9] = [
    "summary", "ledger", "tools", "agents", "advice", "coach", "overview", "lineage", "events",
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

struct Live {
    home: PathBuf,
    now: String,
}

impl Live {
    /// A home with one live session: the registry names this test's own pid.
    fn new(now: i64) -> Live {
        let home = std::env::temp_dir().join(format!("cctop-it-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let live = Live {
            home,
            now: now.to_string(),
        };
        let pid = std::process::id();
        let entry = json!({"pid": pid, "sessionId": SESSION, "cwd": live.home.join("work"),
            "startedAt": 0, "status": "busy", "updatedAt": 0});
        live.append(
            &live.home.join(format!(".claude/sessions/{pid}.json")),
            &entry.to_string(),
        );
        // Fresh, so no call starts a detached refresh.
        let medians = json!({"computed_at_ms": now, "days": 7, "sessions": 3, "cost_per_turn": null,
            "tokens_per_turn": null, "cache_hit_ratio": null, "tool_error_rate": null, "model_mix": {}});
        live.append(
            &live.home.join(".cctop/baseline.json"),
            &medians.to_string(),
        );
        live
    }

    fn project(&self) -> PathBuf {
        self.home
            .join(".claude/projects")
            .join(cctop::slug(&self.home.join("work")))
    }

    fn append(&self, path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn cctop(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
        c.env("HOME", &self.home)
            .env_remove("CCTOP_HOME")
            .env("CCTOP_FAKE_NOW", &self.now);
        c
    }

    /// What a fresh process answers for every tool compared.
    fn fresh(&self) -> Value {
        let out = self
            .cctop()
            .args([
                "query",
                "round",
                "--verbs",
                &TOOLS.join(","),
                "--session",
                SESSION,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let round: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(round["errors"], json!({}));
        round["answers"].clone()
    }
}

struct Server(Child, ChildStdin, BufReader<ChildStdout>);

impl Server {
    fn call(&mut self, tool: &str) -> Value {
        let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": format!("cctop_{tool}"), "arguments": {"session": SESSION}}});
        writeln!(self.1, "{req}").unwrap();
        let mut line = String::new();
        self.2.read_line(&mut line).unwrap();
        let resp: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(resp["result"]["isError"], false, "{tool}: {resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The `i`-th of `n` even cuts of a file's lines.
fn part(path: &Path, i: usize, n: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    lines[lines.len() * i / n..lines.len() * (i + 1) / n].concat()
}

fn hook(at: i64, event: &str, payload: Value) -> String {
    json!({"at": at, "event": event, "session_id": SESSION, "tool_use_id": null, "tool_name": null,
        "payload": payload})
    .to_string()
        + "\n"
}

#[test]
fn a_kept_session_answers_what_a_fresh_query_prints_while_it_grows() {
    const STEPS: usize = 4;
    let now = 1_789_300_000_000;
    let live = Live::new(now);
    let transcript = live.project().join(format!("{SESSION}.jsonl"));
    let agents = transcript.with_extension("").join("subagents");
    let spool = live.home.join(format!(".cctop/events/{SESSION}.jsonl"));
    let mut child = live
        .cctop()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let mut server = Server(child, stdin, BufReader::new(stdout));
    let same = |server: &mut Server, when: &str| {
        let fresh = live.fresh();
        for tool in TOOLS {
            assert_eq!(server.call(tool), fresh[tool], "{tool} {when}");
        }
    };
    for step in 0..STEPS {
        // A line that is only half there, then the rest of it.
        let lines = part(&fixture("session-d.jsonl"), step, STEPS);
        let half = lines.trim_end().rfind('\n').unwrap() + 40;
        live.append(&transcript, &lines[..half]);
        for mate in std::fs::read_dir(fixture("session-d/teammates"))
            .unwrap()
            .flatten()
        {
            // Two transcripts each: a member that was started again.
            let name = mate.file_name().into_string().unwrap();
            for to in [name.clone(), name.replace("-", "-0")] {
                live.append(&live.project().join(to), &part(&mate.path(), step, STEPS));
            }
        }
        for f in std::fs::read_dir(fixture("session-c/subagents"))
            .unwrap()
            .flatten()
        {
            let to = agents.join(f.file_name());
            match f.path().extension().unwrap().to_str() {
                // The meta file lands after the transcript.
                Some("json") if step == 1 => live.append(&to, &part(&f.path(), 0, 1)),
                Some("jsonl") => live.append(&to, &part(&f.path(), step, STEPS)),
                _ => {}
            }
        }
        same(&mut server, &format!("with half a line at step {step}"));
        live.append(&transcript, &lines[half..]);
        let at = now - 60_000 + step as i64 * 1_000;
        live.append(
            &spool,
            &hook(at, "ConfigChange", json!({"source": "user_settings"})),
        );
        live.append(
            &spool,
            &hook(at + 1, "UserPromptSubmit", json!({"prompt_chars": 12})),
        );
        if step == 2 {
            let team = live.home.join(".claude/teams/session-afd065d3/config.json");
            live.append(&team, &part(&fixture("session-d.team.json"), 0, 1));
        }
        same(&mut server, &format!("at step {step}"));
    }
    let fresh = live.fresh();
    assert_eq!(fresh["agents"]["team"]["read"], 2, "the team was there");
    let events = fresh["events"].to_string();
    assert_eq!(events.matches("settings changed").count(), STEPS);
    // Another, longer transcript under the same name is read from its start.
    let next = transcript.with_extension("next");
    std::fs::copy(fixture("session-b.jsonl"), &next).unwrap();
    std::fs::rename(&next, &transcript).unwrap();
    same(&mut server, "after the transcript was replaced");
    let _ = std::fs::remove_dir_all(&live.home);
}
```

In the scratch copy it passed against a server that does not keep the session, as it should, since it checks equality. These four mutations of the keeping code each made it fail, each at the comparison named:

| Mutation | Failed at |
|---|---|
| no meta check in `agents::Collector::read` | `agents with half a line at step 1` |
| no `is_replaced()` in `read_on` | `summary after the transcript was replaced` |
| hook events of the last poll only | `events at step 0` |
| `continues` ignores earlier files that grew | `agents at step 2` |

A fifth mutation, dropping the history read, did not fail it. No MCP tool shows history.

- [ ] **Step 3: Implement.** `Session` gets `info` and `read_on`, and `Kept` holds one session:

```diff
--- a/src/load.rs
+++ b/src/load.rs
@@ -172,6 +172,8 @@ pub fn state_from_prefix(transcript: &Path, info: SessionInfo, n: usize) -> Stat
 /// of the same files.
 pub struct Session {
     transcript: PathBuf,
+    /// The registry's word when the session was opened.
+    info: SessionInfo,
     /// The lines asked for: all, or a point in time.
     n: usize,
     /// What the transcript's lines say, and nothing else.
@@ -210,6 +212,7 @@ impl Session {
                 .map(|p| (crate::history::Tailer::new(&p), Default::default())),
             insights: Default::default(),
             workflow_records: Vec::new(),
+            info,
         };
         let _ = session.read_lines();
         session
@@ -230,6 +233,37 @@ impl Session {
         })
     }
 
+    /// Reads on, for the session as the registry lists it now. False when
+    /// what was read no longer holds and the session has to be opened again:
+    /// another session, a transcript that was rewritten, other prices.
+    pub fn read_on(&mut self, transcript: &Path, info: &SessionInfo) -> bool {
+        let same = SessionInfo {
+            name: info.name.clone(),
+            status: info.status,
+            alive: info.alive,
+            ..self.info.clone()
+        };
+        if self.transcript != transcript
+            || same != *info
+            || self.lines.is_replaced()
+            || self.told.cost.pricing().fingerprint()
+                != crate::metrics::Pricing::load().fingerprint()
+            || self.read_lines().is_err()
+        {
+            return false;
+        }
+        self.told.session.name = info.name.clone();
+        self.told.session.status = info.status;
+        self.told.session.alive = info.alive;
+        true
+    }
+
+    /// The state now, with everything read so far kept.
+    pub fn state(&mut self) -> State {
+        let told = self.told.clone();
+        self.complete(told)
+    }
+
     pub fn into_state(mut self) -> State {
         let told = std::mem::take(&mut self.told);
         self.complete(told)
@@ -317,6 +351,29 @@ impl Session {
     }
 }
 
+/// The whole session last asked for, kept between two questions (`cctop mcp`).
+#[derive(Default)]
+pub struct Kept(Option<Session>);
+
+impl Kept {
+    /// What [`state`] answers for a whole session, reading only what is new
+    /// when it is the session asked for last.
+    pub fn state(&mut self, t: &Target) -> Result<State, DiscoverError> {
+        let (transcript, info) = resolve(t)?;
+        if !self
+            .0
+            .as_mut()
+            .is_some_and(|s| s.read_on(&transcript, &info))
+        {
+            self.0 = None;
+        }
+        let session = self
+            .0
+            .get_or_insert_with(|| Session::open(&transcript, info, usize::MAX));
+        Ok(session.state())
+    }
+}
+
 /// The running binary, when it is `cctop` itself: a test binary is not.
 pub(crate) fn own_exe() -> Option<PathBuf> {
     let exe = std::env::current_exe().ok()?;
@@ -401,6 +458,37 @@ pub(crate) mod tests {
             const { std::cell::RefCell::new(Vec::new()) };
     }
 
+    #[test]
+    fn a_kept_session_is_opened_once_and_reads_on_until_its_file_is_replaced() {
+        let dir = std::env::temp_dir().join(format!("cctop-load-kept-{}", std::process::id()));
+        fs::create_dir_all(&dir).unwrap();
+        let path = dir.join("s.jsonl");
+        let line = |n: usize| format!("{{\"type\":\"custom-title\",\"customTitle\":\"{n}\"}}\n");
+        fs::write(&path, line(1)).unwrap();
+        let target = Target {
+            session: Some(path.to_string_lossy().into_owned()),
+            ..Target::default()
+        };
+        let loads = || LOADS.with(|l| l.borrow().len());
+        let before = loads();
+        let mut kept = Kept::default();
+        assert_eq!(kept.state(&target).unwrap().lines_seen, 1);
+        for n in 2..5 {
+            let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
+            std::io::Write::write_all(&mut f, line(n).as_bytes()).unwrap();
+            assert_eq!(kept.state(&target).unwrap().lines_seen, n);
+        }
+        assert_eq!(loads() - before, 1);
+        // Shorter in place, then another file under the same name: read again.
+        fs::write(&path, line(9)).unwrap();
+        assert_eq!(kept.state(&target).unwrap().lines_seen, 1);
+        fs::write(dir.join("next"), [line(1), line(2), line(3)].concat()).unwrap();
+        fs::rename(dir.join("next"), &path).unwrap();
+        assert_eq!(kept.state(&target).unwrap().lines_seen, 3);
+        assert_eq!(loads() - before, 3);
+        let _ = fs::remove_dir_all(&dir);
+    }
+
     #[test]
     fn a_transcript_path_under_projects_keeps_its_session_id() {
         let root = projects("path");
```

`src/mcp.rs` (shown with `-w`): the free functions `call`, `handle` and `serve` become methods of `Server` that take `&mut self`. `state_for` takes the state from `self.kept`, and `run_stdio` serves `Server::default()`. The tests in `mcp::tests` call `Server::default().…`.

```diff
--- a/src/mcp.rs
+++ b/src/mcp.rs
@@ -55,14 +55,25 @@ fn target_of(args: &Value) -> Target {
     }
 }
 
-fn state_for(args: &Value) -> Result<crate::ui::State, String> {
-    let mut state = crate::load::state(&target_of(args)).map_err(|e| e.to_string())?;
+/// The server: it keeps the session last asked for, so the next tool call
+/// reads only what is new.
+#[derive(Default)]
+pub struct Server {
+    kept: crate::load::Kept,
+}
+
+impl Server {
+    fn state_for(&mut self, args: &Value) -> Result<crate::ui::State, String> {
+        let mut state = self
+            .kept
+            .state(&target_of(args))
+            .map_err(|e| e.to_string())?;
         query::take_advice(&mut state);
         Ok(state)
     }
 
     /// Run one tool. Errors become MCP `isError` results, not protocol errors.
-pub fn call(name: &str, args: &Value) -> Result<Value, String> {
+    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
         match name {
             "cctop_explain_metric" => {
                 let id = args
@@ -75,15 +86,15 @@ pub fn call(name: &str, args: &Value) -> Result<Value, String> {
                     None => Ok(v),
                 }
             }
-        "cctop_summary" => Ok(query::summary(&state_for(args)?)),
+            "cctop_summary" => Ok(query::summary(&self.state_for(args)?)),
             "cctop_ledger" => {
                 let last = args.get("last").and_then(Value::as_u64).map(|n| n as usize);
-            Ok(query::ledger_json(&state_for(args)?, last))
+                Ok(query::ledger_json(&self.state_for(args)?, last))
             }
-        "cctop_tools" => Ok(query::tools(&state_for(args)?)),
-        "cctop_agents" => Ok(query::agents(&state_for(args)?)),
-        "cctop_advice" => Ok(query::advice(&state_for(args)?)),
-        "cctop_coach" => Ok(query::coach(&state_for(args)?, None)),
+            "cctop_tools" => Ok(query::tools(&self.state_for(args)?)),
+            "cctop_agents" => Ok(query::agents(&self.state_for(args)?)),
+            "cctop_advice" => Ok(query::advice(&self.state_for(args)?)),
+            "cctop_coach" => Ok(query::coach(&self.state_for(args)?, None)),
             "cctop_overview" => {
                 let max_turns = match args.get("max_turns") {
                     None => crate::overview::DEFAULT_MAX_TURNS,
@@ -93,17 +104,17 @@ pub fn call(name: &str, args: &Value) -> Result<Value, String> {
                         .ok_or_else(|| format!("max_turns {v}: expected a positive integer"))?
                         as usize,
                 };
-            let mut state = state_for(args)?;
+                let mut state = self.state_for(args)?;
                 state.refresh_lineage();
                 Ok(query::overview(&state, max_turns))
             }
             "cctop_prefix" => {
-            let state = state_for(args)?;
+                let state = self.state_for(args)?;
                 let mut v = query::prefix(&state);
                 v["sources"] = query::sources(&state);
                 Ok(v)
             }
-        "cctop_lineage" => Ok(query::lineage(&state_for(args)?)),
+            "cctop_lineage" => Ok(query::lineage(&self.state_for(args)?)),
             "cctop_events" => {
                 let since = match args.get("since").and_then(Value::as_str) {
                     Some(s) => Some(
@@ -112,14 +123,14 @@ pub fn call(name: &str, args: &Value) -> Result<Value, String> {
                     ),
                     None => None,
                 };
-            Ok(query::events(&state_for(args)?, since))
+                Ok(query::events(&self.state_for(args)?, since))
             }
             other => Err(format!("unknown tool {other}")),
         }
     }
 
     /// Handle one JSON-RPC request; `None` for notifications.
-pub fn handle(req: &Value) -> Option<Value> {
+    pub fn handle(&mut self, req: &Value) -> Option<Value> {
         let id = req.get("id").cloned();
         let method = req.get("method").and_then(Value::as_str).unwrap_or("");
         let params = req.get("params").cloned().unwrap_or(json!({}));
@@ -135,7 +146,7 @@ pub fn handle(req: &Value) -> Option<Value> {
             "tools/call" => {
                 let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                 let args = params.get("arguments").cloned().unwrap_or(json!({}));
-            match call(name, &args) {
+                match self.call(name, &args) {
                     Ok(v) => {
                         json!({"content":[{"type":"text","text":serde_json::to_string_pretty(&v).unwrap_or_default()}],"isError":false})
                     }
@@ -150,32 +161,32 @@ pub fn handle(req: &Value) -> Option<Value> {
     }
 
     /// Serve newline-delimited JSON-RPC on the given reader/writer until EOF.
-pub fn serve<R: BufRead, W: Write>(input: R, mut output: W) -> std::io::Result<()> {
+    pub fn serve<R: BufRead, W: Write>(&mut self, input: R, mut output: W) -> std::io::Result<()> {
         for line in input.lines() {
             let line = line?;
             if line.trim().is_empty() {
                 continue;
             }
             let Ok(req) = serde_json::from_str::<Value>(&line) else {
-            let err =
-                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}});
+                let err = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}});
                 writeln!(output, "{err}")?;
                 output.flush()?;
                 continue;
             };
-        if let Some(resp) = handle(&req) {
+            if let Some(resp) = self.handle(&req) {
                 writeln!(output, "{resp}")?;
                 output.flush()?;
             }
         }
         Ok(())
     }
+}
 
 /// `cctop mcp`: stdio transport.
 pub fn run_stdio() -> std::io::Result<()> {
     let stdin = std::io::stdin();
     let stdout = std::io::stdout();
-    serve(stdin.lock(), stdout.lock())
+    Server::default().serve(stdin.lock(), stdout.lock())
 }
 
 /// Rough token size of the tool schemas as a client would see them.
@@ -226,7 +237,9 @@ mod tests {
         .join("\n")
             + "\n{not json}\n";
         let mut out = Vec::new();
-        serve(Cursor::new(input), &mut out).unwrap();
+        Server::default()
+            .serve(Cursor::new(input), &mut out)
+            .unwrap();
         let lines: Vec<Value> = String::from_utf8(out)
             .unwrap()
             .lines()
@@ -266,7 +279,9 @@ mod tests {
     #[test]
     fn overview_tool_matches_the_query() {
         let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/session-b.jsonl");
-        let v = call("cctop_overview", &json!({"session":fixture,"max_turns":3})).unwrap();
+        let v = Server::default()
+            .call("cctop_overview", &json!({"session":fixture,"max_turns":3}))
+            .unwrap();
         let ids: Vec<&str> = v["charts"]
             .as_array()
             .unwrap()
@@ -285,19 +300,29 @@ mod tests {
                 .len(),
             3
         );
-        let state = state_for(&json!({"session":fixture})).unwrap();
+        let state = Server::default()
+            .state_for(&json!({"session":fixture}))
+            .unwrap();
         assert_eq!(v, query::overview(&state, 3));
-        let e = call("cctop_overview", &json!({"session":fixture,"max_turns":0})).unwrap_err();
+        let e = Server::default()
+            .call("cctop_overview", &json!({"session":fixture,"max_turns":0}))
+            .unwrap_err();
         assert!(e.contains("max_turns"), "{e}");
     }
 
     #[test]
     fn bad_arguments_are_tool_errors_not_silent_defaults() {
         let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/session-a.jsonl");
-        let e = call("cctop_explain_metric", &json!({"metric_id":"nope"})).unwrap_err();
+        let e = Server::default()
+            .call("cctop_explain_metric", &json!({"metric_id":"nope"}))
+            .unwrap_err();
         assert!(e.contains("unknown metric nope") && e.contains("cache_hit_ratio"));
-        let e = call("cctop_events", &json!({"session":fixture,"since":"10min"})).unwrap_err();
+        let e = Server::default()
+            .call("cctop_events", &json!({"session":fixture,"since":"10min"}))
+            .unwrap_err();
         assert!(e.contains("10min"), "{e}");
-        assert!(call("cctop_events", &json!({"session":fixture,"since":"10m"})).is_ok());
+        assert!(Server::default()
+            .call("cctop_events", &json!({"session":fixture,"since":"10m"}))
+            .is_ok());
     }
 }
```

- [ ] **Step 4:** `cargo test --test mcp_kept` (about 6 s in debug) and `make check`. Measure as in "What was found": 20 calls of `cctop_summary` on fixture B. Own CPU per later call should drop from about 26 ms to about 3 ms. Commit: `MCP: the server keeps the session and reads only what is new (#70)`.

### Task 6: The pane asks one round per tick

**Files:** `plugin/hooks/model.ts`, `plugin/hooks/poller.ts`, `tests/pane/poller.test.ts`, `tests/pane/reducer.test.ts`, `tests/pane/overview.test.ts`, `CLAUDE.md`, `docs/query.md`.

- [ ] **Step 1: Failing tests** in `tests/pane/poller.test.ts`. The existing tests keep `HELP` without `round`, so they go on covering the fallback.

```diff
--- a/tests/pane/poller.test.ts
+++ b/tests/pane/poller.test.ts
@@ -7,7 +7,7 @@ const SURFACE = { columns: 160, bodyColumns: 72 };
 import { renderToText } from './render';
 import { QUERY_FIXTURES, fixture } from './fixture';
 import { initialModel, reduce, QUERY_VERBS, type Model } from '../../plugin/hooks/model';
-import { createPoller, parseQueryVerbs, writeMarker, type PollerEngine } from '../../plugin/hooks/poller';
+import { createPoller, hasRound, parseQueryVerbs, verbArgs, writeMarker, type PollerEngine } from '../../plugin/hooks/poller';
 import { register } from '../../plugin/hooks/pane';
 
 const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
@@ -157,6 +157,114 @@ test('cadence: 2 s while busy, 10 s idle, re-evaluated on each turn change', asy
   assert.equal(queries($, 'summary').length, 7);
 });
 
+// The 0.12 binary: the same verbs and `round`.
+const HELP_ROUND = HELP.replace('  coach ', '  round     Several verbs over one load, in one object\n  coach ');
+
+const roundKey = (verbs: readonly string[]) => `cctop query round --verbs ${verbs.join(',')} --session ${SESSION} --surface pane`;
+
+// A round's answer from the fixtures, `errors` taking the place of some.
+function roundAnswer(verbs: readonly (typeof QUERY_FIXTURES)[number][], errors: Record<string, string> = {}): ProcessRunResult {
+  const answers = Object.fromEntries(verbs.filter((v) => !(v in errors)).map((v) => [v, fixture(v)]));
+  return ok(JSON.stringify({ schema: 1, answers, errors }));
+}
+
+function roundScripts(): Record<string, ProcessScript> {
+  return { ...binaryScripts(HELP_ROUND), [roundKey(POLLED)]: roundAnswer(POLLED) };
+}
+
+test('hasRound: only a binary that lists the round has it', () => {
+  assert.equal(hasRound(HELP_ROUND), true);
+  assert.equal(hasRound(HELP), false);
+  assert.deepEqual(parseQueryVerbs(HELP_ROUND), [...QUERY_VERBS], 'the round is not a verb of the pane');
+});
+
+test('with a binary that has it, a tick is one `query round` and the model equals the single verbs\'', async () => {
+  const one = bootPoller(roundScripts());
+  await one.poller.tick();
+  assert.deepEqual(queries(one.$), [roundKey(POLLED).split(' ')]);
+  const each = bootPoller();
+  await each.poller.tick();
+  assert.equal(queries(each.$).length, POLLED.length);
+  assert.deepEqual(one.model().query, each.model().query);
+  assert.equal(one.model().queryAt, T0);
+  await one.poller.tick();
+  assert.equal(queries(one.$).length, 2, 'one process a tick');
+});
+
+test('a round asks no advice during a turn, and the overview with its turns only while shown', async () => {
+  const { $, poller, busy, model } = bootPoller(roundScripts());
+  await busy();
+  await poller.tick();
+  assert.deepEqual(queries($).at(-1), roundKey(POLLED.filter((v) => v !== 'advice')).split(' '));
+
+  const shown: Model = { ...reduce(initialModel(), { type: 'binary', binary: 'present' }), open: true, view: 'overview', placement: 'dock', bodyColumns: 72 };
+  const pane = bootPoller(roundScripts(), shown);
+  await pane.poller.tick();
+  const argv = queries(pane.$)[0] ?? [];
+  assert.equal(argv[4], QUERY_VERBS.join(','));
+  assert.deepEqual(argv.slice(-2), verbArgs('overview', shown));
+  assert.equal(argv.at(-2), '--max-turns');
+  assert.ok(model().query.summary === undefined, 'no answer was scripted for the busy round');
+});
+
+test('one failing verb keeps its previous data; the others of the round are applied', async () => {
+  const { $, poller, model, advance } = bootPoller(roundScripts());
+  await poller.tick();
+  const tools = model().query.tools;
+  const files = model().query.files;
+  $.process.script[roundKey(POLLED)] = roundAnswer(POLLED, { tools: 'panicked' });
+  await advance(5000);
+  await poller.tick();
+  await poller.tick();
+  assert.equal(model().query.tools, tools, 'the same object: not replaced');
+  assert.notEqual(model().query.files, files, 'a new answer');
+  assert.equal(model().queryAt, T0, 'a round with a failure is not a successful one');
+  assert.deepEqual($.ui.logs.filter((l) => l.includes('failed')), ['cctop: query tools failed: panicked'], 'logged once');
+});
+
+test('a round that fails as a whole keeps every figure, is logged once and is not asked verb by verb', async () => {
+  const { $, poller, model } = bootPoller(roundScripts());
+  await poller.tick();
+  const before = model().query;
+  $.process.script[roundKey(POLLED)] = new Error('timed out');
+  await poller.tick();
+  await poller.tick();
+  assert.equal(model().query, before);
+  assert.ok(queries($).every((argv) => argv[2] === 'round'));
+  assert.equal($.ui.logs.filter((l) => l.includes('query round failed')).length, 1);
+});
+
+test('a round longer than the engine hands over: one process a verb from the next tick on', async () => {
+  const scripts = roundScripts();
+  scripts[roundKey(POLLED)] = { ...ok('{"schema":1,"ans'), isStdoutTruncated: true };
+  const { $, poller, model } = bootPoller(scripts);
+  await poller.tick();
+  assert.equal(model().isRoundSupported, false);
+  await poller.tick();
+  assert.deepEqual(queries($).map((argv) => argv[2]), ['round', ...POLLED]);
+  assert.deepEqual(model().query.summary, fixture('summary'));
+  assert.deepEqual(model().verbs, [...QUERY_VERBS]);
+});
+
+test('a round answered after the session rotated or the poller stopped is dropped', async () => {
+  for (const change of ['rotate', 'stop'] as const) {
+    let answer: (r: ProcessRunResult) => void = () => {};
+    const scripts = roundScripts();
+    scripts[roundKey(POLLED)] = () => new Promise<ProcessRunResult>((resolve) => { answer = resolve; });
+    const { $, poller, model } = bootPoller(scripts);
+    poller.start();
+    await settle();
+    if (change === 'rotate') {
+      $.session.scripted.id = 'next-session';
+      await poller.sync();
+    } else poller.stop();
+    answer(roundAnswer(POLLED));
+    await settle();
+    assert.deepEqual(model().query, {}, change);
+    poller.stop();
+  }
+});
+
 test('a slow summary blocks further ticks: one process at a time, no overlap', async () => {
   const scripts = binaryScripts();
   scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => new Promise<ProcessRunResult>(() => {});
```

In `reducer.test.ts` (line 252) and `overview.test.ts` (lines 56 and 163), the `verbs` actions get `isRoundSupported: false`.

- [ ] **Step 2: Run:** `npm run typecheck` FAILS (`hasRound` is not exported, and `isRoundSupported` is not in `Model`).
- [ ] **Step 3: Implement:**

```diff
--- a/plugin/hooks/model.ts
+++ b/plugin/hooks/model.ts
@@ -119,6 +119,8 @@ export type Model = {
   queryAt: number | null;
   /** The verbs `cctop query --help` lists; null until the poller has read it. */
   verbs: readonly QueryVerb[] | null;
+  /** Whether the binary answers several verbs over one load (`cctop query round`). */
+  isRoundSupported: boolean;
   view: View;
   open: boolean;
   /** When the pane was last opened (the marker's `openedAt`); null before the first open. */
@@ -199,8 +201,9 @@ export type Action =
   | { type: 'charts.info'; info: ChartsInfo }
   // A probe blit's answer; `fix` is `$.ui.blit`'s stable code when it was denied.
   | { type: 'charts.probe'; probe: Probe; fix?: string }
-  | { type: 'verbs'; verbs: readonly QueryVerb[] }
+  | { type: 'verbs'; verbs: readonly QueryVerb[]; isRoundSupported: boolean }
   | { type: 'query'; verb: QueryVerb; data: unknown }
+  | { type: 'round'; answers: QueryData }
   // One poller tick ended; `ok` when every verb it called parsed.
   | { type: 'tick'; at: number; ok: boolean }
   | { type: 'stale'; stale: boolean }
@@ -258,6 +261,7 @@ export function initialModel(): Model {
     query: {},
     queryAt: null,
     verbs: null,
+    isRoundSupported: false,
     view: 'overview',
     open: false,
     openedAt: null,
@@ -424,9 +428,11 @@ export function reduce(model: Model, action: Action): Model {
         viewedAgent: null,
       };
     case 'verbs':
-      return { ...model, verbs: action.verbs };
+      return { ...model, verbs: action.verbs, isRoundSupported: action.isRoundSupported };
     case 'query':
       return { ...model, query: { ...model.query, [action.verb]: action.data } };
+    case 'round':
+      return { ...model, query: { ...model.query, ...action.answers } };
     case 'tick':
       return action.ok ? { ...model, queryAt: action.at } : model;
     case 'stale':
--- a/plugin/hooks/poller.ts
+++ b/plugin/hooks/poller.ts
@@ -1,7 +1,7 @@
 // The query poller: pulls the deep metrics from the `cctop` binary with
-// `cctop query <verb> --session <id>`, one verb after another through a single
-// in-flight promise, every 2 s while busy and every 10 s otherwise. A verb
-// the binary lacks (per `cctop query --help`, read once) is never called; a
+// `cctop query round --verbs … --session <id>`, one process and one load of
+// the session a tick (a binary without `round` is asked one verb after
+// another), every 2 s while busy and every 10 s otherwise. A verb the binary lacks (per `cctop query --help`, read once) is never called; a
 // failed or unparsable call keeps the verb's previous JSON, and the model
 // turns `stale` once no tick has fully succeeded for 30 s. It also follows
 // the session id (`sync`): `/clear` rotates it under the running pane.
@@ -11,7 +11,7 @@
 // slice of `$` it uses, built there by a top-level function.
 import type { EngineInterface, Timer } from 'claude-code';
 import { chartsMarker } from './charts';
-import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, isSupported, overviewShown, reduce, turnRunning, type Action, type Model, type QueryVerb } from './model';
+import { IDLE_ONLY_VERBS, QUERY_VERBS, SHOWN_ONLY_VERBS, TESTED_WITH, isSupported, overviewShown, reduce, turnRunning, type Action, type Model, type QueryData, type QueryVerb } from './model';
 import { maxTurnsFor } from './views/overview-charts';
 
 export type PollerEngine = {
@@ -66,6 +66,8 @@ export const BUSY_POLL_MS = 2000;
 export const IDLE_POLL_MS = 10000;
 export const STALE_AFTER_MS = 30000;
 export const QUERY_TIMEOUT_MS = 5000;
+/** For `query round`: one load of the session and, for the overview, one of its parent. */
+export const ROUND_TIMEOUT_MS = 20000;
 
 /** How often to poll: every 2 s while the session is busy, every 10 s idle or waiting on the person. */
 export function pollInterval(model: Model): number {
@@ -73,21 +75,31 @@ export function pollInterval(model: Model): number {
 }
 
 // The `Commands:` block of `cctop query --help`: one verb per line up to the
-// blank line before `Options:`; only the verbs the pane knows are kept.
-export function parseQueryVerbs(help: string): QueryVerb[] {
+// blank line before `Options:`.
+function helpCommands(help: string): Set<string> {
   const lines = help.split('\n');
   const start = lines.findIndex((line) => line.trim() === 'Commands:');
-  if (start < 0) return [];
   const found = new Set<string>();
+  if (start < 0) return found;
   for (const line of lines.slice(start + 1)) {
     if (line.trim() === '') break;
-    const m = /^\s+([a-z][\w-]*)/.exec(line);
-    const verb = m?.[1];
+    const verb = /^\s+([a-z][\w-]*)/.exec(line)?.[1];
     if (verb) found.add(verb);
   }
+  return found;
+}
+
+/** The verbs the binary lists, of those the pane knows. */
+export function parseQueryVerbs(help: string): QueryVerb[] {
+  const found = helpCommands(help);
   return QUERY_VERBS.filter((verb) => found.has(verb));
 }
 
+/** Whether the binary answers several verbs over one load. */
+export function hasRound(help: string): boolean {
+  return helpCommands(help).has('round');
+}
+
 // The marker's `facts` (cctop's header badges read them), without the
 // transcript path: the binary is told that by the poller's argv, not the marker.
 // `dataRules` is what the engine says now: each marker write reflects the
@@ -182,7 +194,7 @@ export function createPoller($: PollerEngine, getModel: () => Model, setModel: (
       const result = await $.process.run(['cctop', 'query', '--help'], { timeoutMs: QUERY_TIMEOUT_MS });
       if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}`);
       const verbs = parseQueryVerbs(result.stdout);
-      dispatch({ type: 'verbs', verbs });
+      dispatch({ type: 'verbs', verbs, isRoundSupported: hasRound(result.stdout) });
       return verbs;
     } catch (err) {
       // Unknown until the next tick: every verb is tried meanwhile.
@@ -195,6 +207,13 @@ export function createPoller($: PollerEngine, getModel: () => Model, setModel: (
   // exactly which transcript to read, the id is looked up in the registry.
   const queryKey = (sessionId: string): string => getModel().sessionFacts?.transcriptPath || sessionId;
 
+  // Logs a failure once until `name` succeeds again.
+  const failed = (name: string, err: unknown): void => {
+    if (failing.has(name)) return;
+    failing.add(name);
+    $.ui.log(`cctop: query ${name} failed: ${err instanceof Error ? err.message : String(err)}`);
+  };
+
   // `gen`: the generation the round began in (a round's later queries are
   // judged by its start, not their own).
   const query = async (verb: QueryVerb, sessionId: string, gen = generation): Promise<boolean> => {
@@ -220,10 +239,49 @@ export function createPoller($: PollerEngine, getModel: () => Model, setModel: (
       failing.delete(verb);
       return true;
     } catch (err) {
-      if (!failing.has(verb)) {
-        failing.add(verb);
-        $.ui.log(`cctop: query ${verb} failed: ${err instanceof Error ? err.message : String(err)}`);
+      failed(verb, err);
+      return false;
+    }
+  };
+
+  // Every verb of a round from one process, so the binary loads the session
+  // once; the answers land together. A verb that failed keeps its previous
+  // JSON and leaves the others standing.
+  const queryRound = async (verbs: readonly QueryVerb[], sessionId: string): Promise<boolean> => {
+    asked += 1;
+    const seq = asked;
+    const gen = generation;
+    try {
+      const extra = verbs.flatMap((verb) => verbArgs(verb, getModel()));
+      const argv = ['cctop', 'query', 'round', '--verbs', verbs.join(','), '--session', queryKey(sessionId), '--surface', 'pane', ...extra];
+      const result = await $.process.run(argv, { timeoutMs: ROUND_TIMEOUT_MS });
+      // As for a single verb: the session rotated or the poller stopped meanwhile.
+      if (getModel().sessionId !== sessionId || generation !== gen) return false;
+      if (result.isStdoutTruncated) {
+        // More than the engine hands over from one process: one process a verb from here on.
+        dispatch({ type: 'verbs', verbs: getModel().verbs ?? verbs, isRoundSupported: false });
+        throw new Error('the answer was cut off, asking each verb on its own');
+      }
+      if (result.exitCode !== 0) throw new Error(`exit ${result.exitCode}: ${result.stderr.trim()}`);
+      const round = JSON.parse(result.stdout) as { answers: QueryData; errors: Partial<Record<QueryVerb, string>> };
+      const answers: QueryData = {};
+      let ok = true;
+      for (const verb of verbs) {
+        if (!(verb in round.answers)) {
+          ok = false;
+          failed(verb, round.errors[verb] ?? 'no answer');
+          continue;
+        }
+        failing.delete(verb);
+        if (seq < (applied.get(verb) ?? 0)) continue;
+        applied.set(verb, seq);
+        answers[verb] = round.answers[verb];
       }
+      dispatch({ type: 'round', answers });
+      failing.delete('round');
+      return ok;
+    } catch (err) {
+      failed('round', err);
       return false;
     }
   };
@@ -264,21 +322,26 @@ export function createPoller($: PollerEngine, getModel: () => Model, setModel: (
     // A stop (the pane closed) ends the round: no query after it, no tick,
     // no marker; the next start's first answers are the baseline.
     const gen = generation;
-    let ok = true;
-    let called = 0;
-    const running = turnRunning(getModel());
-    for (const verb of QUERY_VERBS) {
-      if (generation !== gen) return;
-      if (!isSupported(getModel(), verb)) continue;
-      // A tick during a turn is the coach's: the slow verbs wait for its end.
-      if (running && IDLE_ONLY_VERBS.includes(verb)) continue;
-      // The overview's charts are read only while body 1 shows them.
-      if (SHOWN_ONLY_VERBS.includes(verb) && !overviewShown(getModel())) continue;
-      called += 1;
-      if (!(await query(verb, sessionId, gen))) ok = false;
+    const model = getModel();
+    const running = turnRunning(model);
+    const wanted = QUERY_VERBS.filter(
+      (verb) =>
+        isSupported(model, verb) &&
+        // A tick during a turn is the coach's: the slow verbs wait for its end.
+        !(running && IDLE_ONLY_VERBS.includes(verb)) &&
+        // The overview's charts are read only while body 1 shows them.
+        (!SHOWN_ONLY_VERBS.includes(verb) || overviewShown(model)),
+    );
+    let ok = wanted.length > 0;
+    if (ok && model.isRoundSupported) ok = await queryRound(wanted, sessionId);
+    else {
+      for (const verb of wanted) {
+        if (generation !== gen) return;
+        if (!(await query(verb, sessionId, gen))) ok = false;
+      }
     }
     if (generation !== gen) return;
-    dispatch({ type: 'tick', at: await $.clock.now(), ok: ok && called > 0 });
+    dispatch({ type: 'tick', at: await $.clock.now(), ok });
     await updateStale();
     await writeMarker($, getModel());
   };
```

- [ ] **Step 4: Words.** In `CLAUDE.md` and `docs/query.md`:

```diff
--- a/docs/mcp.md
+++ b/docs/mcp.md
@@ -21,6 +21,9 @@ All session tools take an optional `session` argument (id, name, pid or a
 fixture path); without it the server attaches to the `claude` process that
 spawned it (its parent pid), falling back to the same discovery the TUI uses.
 
+The server keeps the session last asked for, so the next call reads only what
+was written since. It reads nothing between two calls.
+
 ## Cost of registering it
 
 Measured after `cctop_agents` was added (0.4.0+; the team in 0.5.0; lineage and events since): the ten tool schemas serialise to **3 503 bytes ≈ 875
```
```diff
--- a/CLAUDE.md
+++ b/CLAUDE.md
@@ -75,7 +75,7 @@ tail.rs (follow .jsonl) → transcript::Line (typed, tolerant; unknown types →
 - `metrics/registry.rs` declares every metric once (id, unit, formula, sources, caveats, estimate). `docs/metrics.md` and the README block are generated from it and `cctop query` tags values with these ids; a test fails when either is stale.
 - `harness_facts.rs` holds Claude Code's constants and the version each transcript field first appeared in, tagged with `READ_FROM`; parsers fall back on older transcripts from it. Bump it when you re-verify against a newer `claude`.
 - **The coach** (`advisor/`): rules in `rules/{token,events,outcome}.rs` implement the `Rule` trait (id, urgency class NOW › NEXT › LATER, `evaluate`, `acted`, TTL, cooldown). The engine in `advisor/mod.rs` keeps one nudge in the slot, persists fires/snoozes to `~/.cctop/<session>.advisor.json`, and runs an exposed/control arm. Rules fire only on structural evidence (a tool result, a denial kind, a git operation), never on prompt text. `coach.rs` and `dashboard.rs` cut text at fixed widths so the TUI and the pane show identical characters; `tests/pane` asserts the fixture-B moments row-identical on both sides.
-- **The pane** (`plugin/hooks/`): `pane.tsx` registers the hooks and owns module state; `model.ts` is a pure reducer; `poller.ts` runs `cctop query <verb> --session <id>` on a timer; `views/` are pure renderers over the query JSON. The native command is `/cctop-pane` (the engine reserves `/cctop` for the skill). The API contract is `plugin/.claude/types/claude-code.d.ts`, regenerated by `scripts/regen-dts.sh` (it sets `CLAUDE_CODE_TMPDIR`, the variable 2.1.332 reads, and has the model write the full file from the plugin-authoring skill, so it needs a logged-in `claude`) and stamped with the Claude Code version on line 1. CI cannot log in, so it diffs only the surface, read from the binary by `scripts/extract-dts.py` without credentials (`scripts/test-extract-dts.sh` tests the extractor); `TESTED_WITH` in `model.ts` is what the header badge shows. Function hooks are early access and change between releases — read the d.ts before writing against `$`, and regenerate it when `claude` moves.
+- **The pane** (`plugin/hooks/`): `pane.tsx` registers the hooks and owns module state; `model.ts` is a pure reducer; `poller.ts` runs `cctop query round --verbs … --session <id>` on a timer (one process per verb with a binary that has no `round`); `views/` are pure renderers over the query JSON. The native command is `/cctop-pane` (the engine reserves `/cctop` for the skill). The API contract is `plugin/.claude/types/claude-code.d.ts`, regenerated by `scripts/regen-dts.sh` (it sets `CLAUDE_CODE_TMPDIR`, the variable 2.1.332 reads, and has the model write the full file from the plugin-authoring skill, so it needs a logged-in `claude`) and stamped with the Claude Code version on line 1. CI cannot log in, so it diffs only the surface, read from the binary by `scripts/extract-dts.py` without credentials (`scripts/test-extract-dts.sh` tests the extractor); `TESTED_WITH` in `model.ts` is what the header badge shows. Function hooks are early access and change between releases — read the d.ts before writing against `$`, and regenerate it when `claude` moves.
 
 ## Rules that are easy to break
 
--- a/docs/query.md
+++ b/docs/query.md
@@ -48,6 +48,7 @@ An optional source that is not on disk is reported, never guessed:
 | `tools` | `tools[]` (tool, calls, errors, running, p50, p95, last_call_at_ms, tokens_to_ctx) sorted by calls, and `top_ctx[]` (the 5 largest single results) |
 | `files` | Per touched file: path, reads, edits, writes, touches, lines_added/removed (or missing outside git), reread_warning |
 | `agents` | `agents[]` sorted by spend (id, type, description, model, state — the notification's word where one arrived — `status` (completed / failed / killed, or null), elapsed, tokens, `cost` (USD, `approx`, `source`), `returned_tokens` (the result's length ÷ 4, or null), `waste` (`{usd, reason: failed | killed | no_ret | idle, idle_ms}` or null), `cold_start`, `launched_turn`, `workflow`, `inherited_context` (a fork's first own call's cache read, in tokens), `fork_context_messages` (Claude Code's `contextLength`, not tokens), depth), `totals` (cost, waste, waste_by_reason, classified, cold_starts, cold_start_usd, returned_ratio), `workflows[]` (run, launched, done, failed, empty_result, agents, cost, waste — unchanged — and the run's verdict: `name` (the latest launch's `workflowName`, else the record's, or null), `state` (live / stalled / completed / killed / failed), `failed_usd`, `waste_pct`, `overhead`, `cold_start_pct` (tagged `workflow_*` metrics; percentages 0–100 with unit `%`; the last three null when the run or the main thread has no priced spend), `phases[]` (title — `""` for the untitled phase — started, results, failed, failed_usd, waste_pct, `causes` {rate_limit_first | rate_limit_mid | overloaded | context_overflow | no_structured_output | killed | unknown: agents}, `pointer` {line, call: parallel / pipeline / phase_marker} or null, pointer_stale), `fixes[]` (the two causes with the most agents: cause, agents, `text` unwrapped, phase, pointer, pointer_stale, script_path), and the rows the surfaces draw verbatim, with no trailing spaces: `row` (the agents view's group row), `detail` (the run detail at 116 cells) and `detail_narrow` (at 52), fix and pointer lines word-wrapped, never clipped), `mcp[]` (name, pid, rss, restarts, calls) or missing for fixtures, `tasks[]`, `teammates[]` — when the session leads an agent team, one row per member sorted by spend (name, type, model, session_id, path or null, `state` active / recent / ended / gone / missing, elapsed, `context`, `tokens`, `cost` with `source` or null, `turns` {human, machine}, `waste` {usd, reason: idle | errored, idle_ms} or null, `status` word), else the team config's `{name, type}` list as before — and, only with a team, `team` (name, `source` config / transcripts, members, read, active, `missing[]` names, `looked_in[]` directories, cost with `source`, waste, waste_by_reason) |
+| `round --verbs A,B,… [--max-turns N]` | Several verbs over one load, on one line: `{schema: 1, answers: {verb: what the verb prints}, errors: {verb: why it did not answer}}`. One failing verb leaves the others standing, and an unknown one is an error of its own. It takes the verbs that need no argument (`--max-turns` is the overview's); the pane asks one round per tick |
 | `advice` | Schema 2: `schema`, `session_mode` (interactive / loop / machine / team / workflow / remote), `primary` (the coach's slot occupant, with `acting`), `next` (the queued nudge and what promotes it), `items[]` (occupant first, then the ranked queue: rule, name, family, class NOW/NEXT/LATER, headline, body, evidence, evidence_rows, fix_prompt, actions, foot, action, action_text, action_kind, saving, since_turn, window_turns, retires_on, doc_key, explain), `snoozed[]` (rule, until_turn or null for the session), `suppressed[]` (rule, why), `recent[]` (retired nudges). Snoozes, the slot occupant and the promotion budget persist in `~/.cctop/<session>.advisor.json` (the dashboard writes, everyone else reads), so the TUI, the pane and this query show the same nudge |
 | `coach [--line] [--columns N] [--snooze RULE] [--snooze-session RULE]` | The coach object ("Lights"), schema 2: `schema`, `state` (kind, line, tokens), `lights[4]` (id, level quiet/watch/act, glyph, number, figure, unit, text, source, approx, lines[3]), `agents`, `nudge` (id, family, class, line1, line2, line3, action_text, action_kind, since_turn, retires_on, acting, queued, saving, explain, and the full words: name, headline, body, evidence[], fix_prompt, actions[] of {kind prompt/slash/allow_rule/setting/key/read, label, payload}, foot — schema 2: `evidence` was one string in schema 1 and is now rows, the old string being `line3`; `actions[]` is new, and a reader of a schema 1 object falls back to `action_text`/`action_kind`), `next` (id, class, promotes, row and the same full words), `snoozed[]`, `recent[]`, `suppressed[]`, `session_mode`, `nudges_this_hour`, `footer` (the overview's `spent so far $X at API prices`, drawn under the pane's coach card). The one-line forms (line1–3, the rows, `lines.l0/l1/l2`) are cut at 52 cells so the TUI, the pane and this output show the same text; the full words are uncut and come from each rule's fixed wording and structural facts only (counts, sizes, prices, command shapes, fixed error-class labels), never from the prompt or tool output. `--line` prints the one-line form (L0 at ≥ 80 columns, L1 at ≥ 40, L2 below); `--snooze` applies a five-turn snooze first (queued for the dashboard while it runs), `--snooze-session` one for the session. `--lines N` (global) reads only the first N transcript lines of a fixture; `CCTOP_FAKE_NOW` (epoch ms) moves the clock; `--surface pane` (global) names the pane as the asker, so a fire this reader promotes itself (no dashboard running) is recorded as shown there. A running dashboard's slot, budget and exposure arm are what the reader shows |
 | `dashboard` | Console, schema 2 (`schema` was 1 before 0.6.0: `tiles`, `nudge` and `rows[9]` are gone, replaced by what follows; the pane reads `schema` and says which cctop it needs on a mismatch): `header` (session, model, version, turn, elapsed, cwd, pr, `team` — `<member>@<team>` only when the attached session is itself a teammate — `from` — `from <id8> · <via>` only when the transcript has a `derived-from` line, the first entry of its last one that names another session (on 2.1.332 a `compact` entry names the session itself and is skipped; a compact-only transcript has no `from`), `via` as written (`clear`, `compact`, `subprocess`), also in `line` after the team — phase {glyph, word, elapsed, tokens}, line, `workflow` — a segment line, the header's second row ` wf     ▸ <phase> <results>/<started> ✗<failed> <cause> $<run $> <overhead>×main  <name>` (`+n live` when more runs are), ` ✗<failed>` its own `crit` segment when the shown phase has failures, the rest `dim` when the run is stalled (else `fg`); only while a workflow run is live or stalled under 30 min, else absent), `cells[6]` (key `1`–`6`, id, opens, and three forms of the label as lines of `{text, tone}` segments: `label` for ≥ 80 body columns, `mid` for cells ≥ 28 wide, `short` below), `act` (key `a`, opens, line, short, tag, nudge or absent, blocked, acting — the coach's slot: a wait pre-empts the nudge, the nudge the state line's tokens, those the first turn's start line), `bodies[8]` (key `1`–`6`, `a`, `0`; id context / limits / cache / cost / work / tools / advisor / events; title; keys; `rows[]` of segment lines, full length — each surface cuts once at its own width; `slices[]` {label, tokens, step} for the two bodies with a bar, step ∈ 0/1/2 into the theme's series ramp, never a colour), tone ∈ fg/dim/accent/ok/warn/crit/bold/s0/s1/s2, `session_mode`, `lines` (the coach's L0/L1/L2, the inline strip), `cost_combined` (as in `summary`). The object does not know which body a surface has open: all eight are in it. Also `budget_usd` (as in `summary`, only with a budget) and `thinking_dropped` {blocks, turns, by_kind} (only after Claude Code dropped thinking, 2.1.308+), `elicitation_waits` {count, total_wait_ms, accept, decline, cancel, open} (only once an MCP server has asked the person something; needs `cctop install`), and `composition[]` {name, tokens}, `composition_source` (`per /context` / `per Claude Code`) and `composition_note` (the source and the capture's age, `per Claude Code, 12s ago`, the label the pane's context light opens with) while a capture of the current window exists |
```

- [ ] **Step 5:** `npm run typecheck && npm test && make check`. Commit: `Pane: one cctop process per round, single verbs with an older binary (#70)`.

### Task 7: The harness waits for a round of either kind, and the e2e

**Files:** `scripts/pane_e2e.py`.

- [ ] **Step 1:**

```diff
--- a/scripts/pane_e2e.py
+++ b/scripts/pane_e2e.py
@@ -114,8 +114,8 @@ class Pane:
         self._need("the typed command", self._typed("/cctop-pane"))
         self._tmux("send-keys", "Enter")
         self._need("the docked pane", lambda s: "│" in s)
-        # `query events` is the last call of a round: after it every view has data.
-        self._need("a full round of queries", lambda _: "query events" in self.calls())
+        # `query round` is a whole round; `query events` ends one of a binary or plugin without it.
+        self._need("a full round of queries", lambda _: re.search(r"^query (round|events)", self.calls(), re.M))
         self._settle()
         return self
 
```

- [ ] **Step 2: The e2e (no login, no model call).** Build the release binary of the base and of the tip (see Task 4 Step 4). Run this script with `caffeinate -s -i python3 pairs.py <tip tree> <base tree> <base binary>`. Keep it in your scratch folder, not in the repo. It runs at most two panes at once.

```python
# The e2e of #70: three pairings in the real pane, at most two at once. Run from the new tree:
#   python3 pairs.py <new tree> <base tree> <base binary>
import collections, sys
from concurrent.futures import ThreadPoolExecutor
new, base, base_bin = sys.argv[1:4]
sys.path.insert(0, new + "/scripts")
import pane_e2e as e

def run(name, tree, binary):
    with e.Pane(tree, binary, 180, 50, None, {"CCTOP_PANE_CHARTS": "cells"}) as p:
        views = {}
        for v in e.VIEWS:
            if p.click(v):
                p._settle()
                views[v] = p.body()
        calls = collections.Counter(" ".join(l.split()[:2]) for l in p.calls().splitlines())
        return name, dict(calls), views, p.broken(), p.said()

jobs = [("new plugin + new binary", new, new + "/target/release/cctop"),
        ("new plugin + base binary", new, base_bin),
        ("base plugin + new binary", base, new + "/target/release/cctop")]
with ThreadPoolExecutor(2) as pool:
    results = list(pool.map(lambda j: run(*j), jobs))
ref = results[0][2]
for name, calls, views, broken, said in results:
    print(name, calls, "broken:", broken, "said:", said)
    for v in e.VIEWS:
        rows = [(a, b) for a, b in zip(ref.get(v, "").split("\n"), views.get(v, "").split("\n")) if a != b]
        print(f"   {v}: {len(rows)} rows differ", rows[:2])
```

Expect:
- The first pairing calls `query round` (and `query overview` for the overview's `queryNow`). The other two call every verb on their own.
- No view has a different row apart from a clock minute.
- No `broken` lines and nothing `said`.

Then run a stand-in binary that removes `tools` from each round's `answers` and puts `"tools": "panicked"` into `errors`. Six views are filled, the Tools view keeps its earlier data (none at the start: "no tool calls yet"), and the log has one `cctop: query tools failed: panicked`. Then run `make check-pane`.
- [ ] **Step 3:** Remove the harness folders you made. Commit: `Pane e2e: a round of queries ends with query round or query events (#70)`.

## Done when: how each line is proven

| Done when | Proof |
|---|---|
| `query round` returns the same JSON per verb as the single verbs, for every fixture | `tests/query_round.rs::a_round_answers_what_each_verb_prints_for_every_fixture`: 14 verbs × every `fixtures/*.jsonl`, `w-live` with its clock, `errors` empty. `max_turns_reaches_the_overview_and_only_the_asked_verbs_answer` covers `--max-turns`. The base/new byte comparison (Task 4) shows the single verbs did not move. |
| On fixture B a round costs at most twice one single verb | `tests/query_round.rs::a_round_of_the_panes_verbs_costs_at_most_two_single_verbs` (CPU of children, all nine pane verbs against `summary`; 1.23 times in debug). Release measurement under `caffeinate`: 55–64 ms against 52–56 ms (1.06–1.16 times; today about nine times). |
| With a growing parent, a second `overview` within 60 s does not load the parent again | `tests/query_overview.rs::a_growing_parent_is_not_read_again_within_a_minute`: same overview and an unchanged cache file after the parent grew, and a different overview once the entry is 60 s old. `lineage::tests::ancestors_are_read_once_per_file_version_through_the_cache` checks with `LOADS` at `LINEAGE_RECHECK_MS - 1` and at `LINEAGE_RECHECK_MS`. |
| An old binary with the new plugin, and the reverse, both still work | Pane unit tests: `HELP` without `round` (all existing poller tests) and `HELP_ROUND` (the new ones, including the cut-off fallback). Task 7's e2e: new plugin with the base binary, and base plugin with the new binary, show the same rows as new with new. |
| (ticket: one failing verb reports its own error, the others still answer) | `query::tests::a_verb_that_panics_or_fails_costs_only_itself`; `tests/query_round.rs::a_verb_this_version_lacks_…`; the poller test `one failing verb keeps its previous data…`; the e2e stand-in. |
| (ticket: apply lines while reading) | `tail::tests::a_line_is_given_out_before_the_rest_of_the_file_is_read`. Peak RSS on a 66 MB transcript: 174 MB before, 14 MB after. |
| (ticket: `cctop mcp` keeps its state) | `load::tests::a_kept_session_is_opened_once_…` (one load for four appends) and `tests/mcp_kept.rs` (equal to a fresh query at every step; four mutations caught). Own CPU per call 26 → 2.6 ms. |
| #66: TUI, pane, query and MCP show the same numbers | One loading path (`state_from_prefix` = `Session::open(..).into_state()`), the 280-output comparison, `mcp_kept`, and the e2e's identical rows. |

No check needs a person at a terminal. Nothing goes into `docs/verification/pane.md`.
