//! `cctop serve` end to end: the real binary over its own pipes. It says
//! hello before any load, answers only what changed, follows a growing
//! transcript, stays quiet while hidden, never writes the advisor file, and
//! exits when its input closes, its output breaks, its parent dies or its
//! lease runs out. A rising 5-hour limit gives it the tip to slow down (#109).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const VERBS: [&str; 19] = [
    "summary",
    "ledger",
    "dashboard",
    "overview",
    "coach",
    "tools-page",
    "tools",
    "files",
    "files-page",
    "agents-page",
    "agents",
    "advisor-page",
    "advice",
    "events-page",
    "events",
    "prefix",
    "sources",
    "lineage",
    "baseline",
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

/// A temporary HOME, removed on drop.
struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("cctop-it-serve-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    fn cctop(&self, session: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
        c.env("HOME", &self.0)
            .env_remove("CCTOP_HOME")
            .env_remove("CCTOP_FAKE_NOW")
            .env_remove("CCTOP_SERVE_LEASE_MS");
        if let Ok(now) = std::fs::read_to_string(Path::new(session).with_extension("now")) {
            c.env("CCTOP_FAKE_NOW", now.trim());
        }
        c
    }

    fn serve(&self, session: &str) -> Serve {
        self.serve_with(session, &[])
    }

    fn serve_with(&self, session: &str, env: &[(&str, &str)]) -> Serve {
        let mut c = self.cctop(session);
        c.args(["serve", "--session", session, "--surface", "pane"])
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Serve::spawn(c)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One engine: its input, its output lines read on a thread.
struct Serve {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Serve {
    // The child is waited for in `Drop`.
    #[allow(clippy::zombie_processes)]
    fn spawn(mut c: Command) -> Serve {
        let mut child = c.spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Serve {
            child,
            stdin,
            lines,
        }
    }

    fn send(&mut self, v: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn want(&mut self, verbs: &[&str], max_turns: Option<usize>, busy: bool, shown: bool) {
        self.send(
            json!({"want": {"verbs": verbs, "maxTurns": max_turns, "busy": busy, "shown": shown}}),
        );
    }

    fn poll(&mut self, verbs: Option<&[&str]>, fresh: bool) {
        self.send(json!({"poll": {"verbs": verbs, "fresh": fresh}}));
    }

    /// The next line within `secs`, parsed; None when none came.
    fn next(&self, secs: f64) -> Option<Value> {
        match self.lines.recv_timeout(Duration::from_secs_f64(secs)) {
            Ok(line) => Some(serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"))),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    fn hello(&self) -> Value {
        let hello = self.next(10.0).expect("hello");
        assert_eq!(hello["kind"], "hello", "{hello}");
        hello
    }

    /// The next `round` within `secs` (beats included).
    fn round(&self, secs: f64) -> Value {
        let m = self.next(secs).expect("a round");
        assert_eq!(m["kind"], "round", "{m}");
        m
    }

    /// Waits up to `secs` for the process to end.
    fn ended(&mut self, secs: f64) -> Option<std::process::ExitStatus> {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn stderr(&mut self) -> String {
        let mut text = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut text);
        }
        text
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn hello_comes_first_before_any_load() {
    let home = Home::new("hello");
    let mut s = home.serve("00000000-not-there");
    let hello = s.next(2.0).expect("hello within 2 s");
    assert_eq!(hello["kind"], "hello");
    assert_eq!(hello["schema"], 1);
    assert_eq!(hello["verbs"], json!(VERBS));
    assert!(hello["version"].is_string());
    s.want(&["summary"], None, false, true);
    let failed = s.next(5.0).expect("failed");
    assert_eq!(failed["kind"], "failed", "{failed}");
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("00000000-not-there"),
        "{failed}"
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(s.child.try_wait().unwrap().is_none(), "it keeps trying");
}

#[test]
fn every_line_is_ascii_json() {
    let home = Home::new("ascii");
    let mut s = home.serve(&path(&fixture("session-t.jsonl")));
    s.want(&VERBS, None, false, true);
    for _ in 0..2 {
        let line = s.lines.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(line.bytes().all(|b| b < 0x80), "a byte above 0x7F");
        let _: Value = serde_json::from_str(&line).unwrap();
    }
}

#[test]
fn exits_when_stdin_closes() {
    let home = Home::new("stdin");
    let mut s = home.serve(&path(&fixture("session-b.jsonl")));
    s.hello();
    drop(s.stdin.take());
    let status = s.ended(5.0).expect("it ended");
    assert!(status.success(), "{status:?}");
    assert!(s.stderr().contains("stdin closed"));
}

#[test]
fn exits_when_stdout_breaks() {
    let home = Home::new("stdout");
    let mut c = home.cctop("");
    c.args(["serve", "--session", &path(&fixture("session-b.jsonl"))])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut hello = String::new();
    out.read_line(&mut hello).unwrap();
    assert!(hello.contains("hello"));
    drop(out);
    writeln!(stdin, r#"{{"poll":{{"verbs":null,"fresh":true}}}}"#).unwrap();
    stdin.flush().unwrap();
    let mut s = Serve {
        child,
        stdin: Some(stdin),
        lines: std::sync::mpsc::channel().1,
    };
    let status = s.ended(5.0).expect("it ended");
    // Fresh review of #76: an exit like every other, not death by SIGPIPE
    // with nothing on stderr (docs/serve.md).
    assert!(status.success(), "{status:?}");
    assert!(s.stderr().contains("stdout broken"), "{}", s.stderr());
}

/// Kills the pid it holds at the end, when it is still there (the test started it).
struct Pid(i32);

impl Drop for Pid {
    fn drop(&mut self) {
        unsafe {
            if libc::kill(self.0, 0) == 0 {
                libc::kill(self.0, libc::SIGKILL);
            }
        }
    }
}

#[test]
fn exits_when_its_parent_dies() {
    let home = Home::new("parent");
    let mut child = Command::new("sh")
        .args([
            "-c",
            // The pause lets the engine read its parent before it goes.
            r#""$1" serve --session "$2" <&0 > /dev/null 2>&1 & echo $!; sleep 1"#,
            "sh",
            env!("CARGO_BIN_EXE_cctop"),
            &path(&fixture("session-b.jsonl")),
        ])
        .env("HOME", &home.0)
        .env_remove("CCTOP_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // The pipe stays open in the test: only the parent goes away.
    let _stdin = child.stdin.take().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let pid = Pid(line.trim().parse().unwrap());
    child.wait().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && unsafe { libc::kill(pid.0, 0) } == 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_ne!(
        unsafe { libc::kill(pid.0, 0) },
        0,
        "the engine outlived its parent"
    );
}

#[test]
fn answers_a_poll_and_sends_nothing_unchanged() {
    let home = Home::new("poll");
    let mut s = home.serve(&path(&fixture("session-b.jsonl")));
    s.hello();
    s.want(&VERBS, None, true, true);
    let first = s.round(30.0);
    assert_eq!(
        first["answers"].as_object().unwrap().len(),
        VERBS.len(),
        "{}",
        first["errors"]
    );
    assert_eq!(first["errors"], json!({}));
    assert!(s.next(3.0).is_none(), "nothing changed, nothing sent");
    let t = Instant::now();
    s.poll(None, false);
    // A busy cadence round may be running when the poll comes: room for a
    // loaded runner's debug build.
    let r = s.round(5.0);
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(r["answers"], json!({}));
    assert_eq!(r["answered"].as_array().unwrap().len(), VERBS.len());
    assert!(r["seq"].as_u64().unwrap() > first["seq"].as_u64().unwrap());
}

/// The first `n` lines of fixture B, and the rest.
fn cut(n: usize) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(fixture("session-b.jsonl")).unwrap();
    let lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    (lines[..n].concat(), lines[n..].to_vec())
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

#[test]
fn an_appended_line_is_sent_within_two_seconds() {
    let home = Home::new("grow");
    let file = home.0.join("grow.jsonl");
    // Fixture B has 799 lines: three steps of 60 after line 600.
    let (head, rest) = cut(600);
    std::fs::write(&file, head).unwrap();
    let mut s = home.serve(&path(&file));
    s.hello();
    s.want(&["summary"], None, false, true);
    let mut last = s.round(30.0)["answers"]["summary"].clone();
    assert!(last.is_object());
    for step in 0..3 {
        append(&file, &rest[step * 60..(step + 1) * 60].concat());
        let t = Instant::now();
        let r = loop {
            let left = 2.0 - t.elapsed().as_secs_f64();
            assert!(left > 0.0, "step {step}: no change within 2 s");
            let r = s
                .next(left)
                .unwrap_or_else(|| panic!("step {step}: nothing within 2 s"));
            if r["answers"].get("summary").is_some() {
                break r;
            }
        };
        assert_ne!(r["answers"]["summary"], last, "step {step}");
        last = r["answers"]["summary"].clone();
    }
}

#[test]
fn hidden_sends_nothing_but_polls() {
    let home = Home::new("hidden");
    let file = home.0.join("hidden.jsonl");
    let (head, rest) = cut(700);
    std::fs::write(&file, head).unwrap();
    let mut s = home.serve(&path(&file));
    s.hello();
    s.want(&VERBS, None, false, false);
    append(&file, &rest[..60].concat());
    assert!(s.next(3.0).is_none(), "hidden: nothing on its own");
    s.poll(Some(&["coach", "summary"]), false);
    let r = s.round(30.0);
    let mut keys: Vec<&str> = r["answers"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(keys, ["coach", "summary"]);
    assert_eq!(r["answered"].as_array().unwrap().len(), 2);
    assert!(s.next(3.0).is_none(), "and nothing after it");
}

#[test]
fn never_writes_the_advisor_file() {
    const SESSION: &str = "afd065d3-054a-5984-b05e-c46a3fa0a9ca";
    let home = Home::new("advisor");
    let now = 1_789_300_000_000_i64;
    let pid = std::process::id();
    let write = |p: PathBuf, text: String| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        home.0.join(format!(".claude/sessions/{pid}.json")),
        json!({"pid": pid, "sessionId": SESSION, "cwd": home.0.join("work"),
            "startedAt": 0, "status": "busy", "updatedAt": 0})
        .to_string(),
    );
    write(
        home.0.join(".cctop/baseline.json"),
        json!({"computed_at_ms": now, "days": 7, "sessions": 3, "cost_per_turn": null,
            "tokens_per_turn": null, "cache_hit_ratio": null, "tool_error_rate": null, "model_mix": {}})
        .to_string(),
    );
    let project = home
        .0
        .join(".claude/projects")
        .join(cctop::slug(&home.0.join("work")));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::copy(
        fixture("session-b.jsonl"),
        project.join(format!("{SESSION}.jsonl")),
    )
    .unwrap();
    let mut c = home.cctop("");
    c.env("CCTOP_FAKE_NOW", now.to_string())
        .args(["serve", "--session", SESSION, "--surface", "pane"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut s = Serve::spawn(c);
    s.hello();
    s.want(&VERBS, None, false, true);
    let first = s.round(30.0);
    assert_eq!(first["errors"], json!({}), "{first}");
    for _ in 0..3 {
        s.poll(None, true);
        s.round(30.0);
    }
    drop(s);
    let mut found = Vec::new();
    let mut dirs = vec![home.0.join(".cctop")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if [".advisor.json", ".advisor.lock", ".advisor.tmp"]
                    .iter()
                    .any(|s| name.ends_with(s))
                {
                    found.push(name);
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_lease_ends_a_silent_engine() {
    let home = Home::new("lease");
    let session = path(&fixture("session-b.jsonl"));
    let mut s = home.serve_with(&session, &[("CCTOP_SERVE_LEASE_MS", "1500")]);
    s.hello();
    s.want(&["summary"], None, false, true);
    // The debug build's cold load, then the 1.5 s lease.
    let status = s.ended(8.0).expect("it ended without a lease");
    assert!(status.success(), "{status:?}");
    assert!(s.stderr().contains("lease expired"));

    let mut s = home.serve_with(&session, &[("CCTOP_SERVE_LEASE_MS", "1500")]);
    s.hello();
    s.want(&["summary"], None, false, true);
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(500));
        s.send(json!({"lease": true}));
    }
    assert!(
        s.child.try_wait().unwrap().is_none(),
        "a kept lease keeps it"
    );
}

/// Fresh review of #76: the lease is judged from the end of a computation,
/// not its start: leases sent while a long first round ran keep the engine.
#[test]
fn leases_sent_during_a_long_round_keep_the_engine() {
    let home = Home::new("lease-long");
    let session = path(&fixture("session-w.jsonl"));
    // 400 ms: under the debug build's first round of fixture W (about
    // 840 ms here), and a lease every 100 ms leaves room for a stalled
    // test thread on a loaded runner.
    let mut s = home.serve_with(&session, &[("CCTOP_SERVE_LEASE_MS", "400")]);
    s.hello();
    s.want(&VERBS, None, false, true);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
        s.send(json!({"lease": true}));
        assert!(
            s.child.try_wait().unwrap().is_none(),
            "ended at {:?}: {}",
            t.elapsed(),
            s.stderr()
        );
    }
}

fn fixtures() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(fixture(""))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    all.sort();
    assert!(all.len() >= 10, "{all:?}");
    all
}

impl Home {
    /// What `cctop query <args>` prints for `session` with `env`, parsed.
    fn query_with(&self, args: &[&str], session: &str, env: &[(&str, &str)]) -> Value {
        let out = self
            .cctop(session)
            .envs(env.iter().copied())
            .arg("query")
            .args(args)
            .args(["--session", session])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

#[test]
fn every_verb_answers_what_cctop_query_prints_on_every_fixture() {
    let home = Home::new("equal");
    for file in fixtures() {
        let session = path(&file);
        // One clock for both (fresh review of #76): read a moment apart, a
        // value that moves by the minute could differ at its turn. A
        // fixture's own `.now` wins (Home::cctop).
        let has_now = file.with_extension("now").exists();
        let env: &[(&str, &str)] = if has_now {
            &[]
        } else {
            &[("CCTOP_FAKE_NOW", "1798761600000")]
        };
        let mut s = home.serve_with(&session, env);
        s.hello();
        s.want(&VERBS, None, false, true);
        let r = s.round(60.0);
        assert_eq!(r["errors"], json!({}), "{session}");
        for verb in VERBS {
            assert_eq!(
                r["answers"][verb],
                home.query_with(&[verb], &session, env),
                "{verb} of {session}"
            );
        }
        drop(s);
        let mut s = home.serve_with(&session, env);
        s.hello();
        s.want(&VERBS, Some(12), false, true);
        let r = s.round(60.0);
        assert_eq!(
            r["answers"]["overview"],
            home.query_with(&["overview", "--max-turns", "12"], &session, env),
            "overview at 12 turns of {session}"
        );
    }
}

/// One live session in a temporary home: the registry names this test's
/// own pid (as `tests/mcp_kept.rs` sets it up).
struct Live {
    home: Home,
    now: String,
}

const LIVE: &str = "afd065d3-054a-5984-b05e-c46a3fa0a9ca";

impl Live {
    /// `tag` keeps the homes of tests that run at the same time apart.
    fn new(tag: &str, now: i64) -> Live {
        let live = Live {
            home: Home::new(tag),
            now: now.to_string(),
        };
        let pid = std::process::id();
        let entry = json!({"pid": pid, "sessionId": LIVE, "cwd": live.home.0.join("work"),
            "startedAt": 0, "status": "busy", "updatedAt": 0});
        live.append(
            &live.home.0.join(format!(".claude/sessions/{pid}.json")),
            &entry.to_string(),
        );
        // Fresh, so no answer starts a detached refresh.
        let medians = json!({"computed_at_ms": now, "days": 7, "sessions": 3, "cost_per_turn": null,
            "tokens_per_turn": null, "cache_hit_ratio": null, "tool_error_rate": null, "model_mix": {}});
        live.append(
            &live.home.0.join(".cctop/baseline.json"),
            &medians.to_string(),
        );
        live
    }

    fn project(&self) -> PathBuf {
        self.home
            .0
            .join(".claude/projects")
            .join(cctop::slug(&self.home.0.join("work")))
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
        let mut c = self.home.cctop("");
        c.env("CCTOP_FAKE_NOW", &self.now);
        c
    }

    /// What a fresh `cctop query round` answers for every verb.
    fn fresh(&self) -> Value {
        let out = self
            .cctop()
            .args([
                "query",
                "round",
                "--verbs",
                &VERBS.join(","),
                "--session",
                LIVE,
            ])
            .args(["--surface", "pane"])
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

/// The `i`-th of `n` even cuts of a file's lines.
fn part(path: &Path, i: usize, n: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    lines[lines.len() * i / n..lines.len() * (i + 1) / n].concat()
}

fn hook(at: i64, event: &str, payload: Value) -> String {
    json!({"at": at, "event": event, "session_id": LIVE, "tool_use_id": null, "tool_name": null,
        "payload": payload})
    .to_string()
        + "\n"
}

#[test]
fn a_growing_live_session_answers_what_a_fresh_query_prints() {
    const STEPS: usize = 4;
    let now = 1_789_300_000_000;
    let live = Live::new("live", now);
    let transcript = live.project().join(format!("{LIVE}.jsonl"));
    let agents = transcript.with_extension("").join("subagents");
    let spool = live.home.0.join(format!(".cctop/events/{LIVE}.jsonl"));
    let status = live.home.0.join(format!(".cctop/status/{LIVE}.json"));
    let context = live.home.0.join(format!(".cctop/context/{LIVE}.json"));
    // The first lines: the engine resolves the session from the start.
    live.append(
        &transcript,
        &part(&fixture("session-d.jsonl"), 0, STEPS * 2),
    );
    let mut c = live.cctop();
    c.args(["serve", "--session", LIVE, "--surface", "pane"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut s = Serve::spawn(c);
    s.hello();
    // Hidden: it answers the polls alone, so each round is the poll's.
    s.want(&VERBS, None, false, false);
    let mut held = serde_json::Map::new();
    let mut before = Value::Null;
    // Each step moves some answer, and the engine follows it.
    let mut same = |s: &mut Serve, when: &str| {
        s.poll(None, false);
        let r = s.round(60.0);
        assert_eq!(r["errors"], json!({}), "{when}");
        for (verb, answer) in r["answers"].as_object().unwrap() {
            held.insert(verb.clone(), answer.clone());
        }
        let fresh = live.fresh();
        assert_ne!(fresh, before, "{when} moved nothing");
        assert_eq!(Value::Object(held.clone()), fresh, "{when}");
        before = fresh;
    };
    same(&mut s, "at the start");
    for step in 0..STEPS {
        let lines = part(&fixture("session-d.jsonl"), step, STEPS);
        live.append(&transcript, &lines);
        same(&mut s, &format!("transcript at step {step}"));
        for f in std::fs::read_dir(fixture("session-c/subagents"))
            .unwrap()
            .flatten()
        {
            let to = agents.join(f.file_name());
            match f.path().extension().unwrap().to_str() {
                Some("json") if step == 1 => live.append(&to, &part(&f.path(), 0, 1)),
                Some("jsonl") => live.append(&to, &part(&f.path(), step, STEPS)),
                _ => {}
            }
        }
        same(&mut s, &format!("subagents at step {step}"));
        let at = now - 60_000 + step as i64 * 1_000;
        live.append(
            &spool,
            &hook(at, "ConfigChange", json!({"source": "user_settings"})),
        );
        live.append(
            &spool,
            &hook(at + 1, "UserPromptSubmit", json!({"prompt_chars": 12})),
        );
        same(&mut s, &format!("hook spool at step {step}"));
        let sample = json!({"session_id": LIVE, "session_name": format!("step {step}"),
            "cost": {"total_cost_usd": 1.0 + step as f64},
            "context_window": {"context_window_size": 200_000, "used_percentage": 10 + step}});
        std::fs::create_dir_all(status.parent().unwrap()).unwrap();
        std::fs::write(&status, sample.to_string()).unwrap();
        same(&mut s, &format!("status line at step {step}"));
        // After every call of the fixture, so it describes the window now.
        let capture = json!({"v": 1, "at": now - 1_000 + step as i64,
            "tokens": 20_000 + step * 1_000, "window": 200_000, "model": null,
            "categories": [{"name": "System prompt", "tokens": 5_000 + step * 100, "kind": "used"},
                {"name": "Free space", "tokens": 150_000, "kind": "free"}]});
        std::fs::create_dir_all(context.parent().unwrap()).unwrap();
        std::fs::write(&context, capture.to_string()).unwrap();
        same(&mut s, &format!("context spool at step {step}"));
    }
}

/// Three finished turns on a small context, the last one ending 5 s before
/// `now`: nothing in them asks for a tip.
fn quiet_turns(now: i64) -> String {
    let ts = cctop::metrics::cost::format_ts_ms;
    let mut out = String::new();
    for i in 0..3 {
        let at = now - 125_000 + i * 50_000;
        let usage = json!({"input_tokens": 20, "output_tokens": 50, "cache_read_input_tokens": 9_000,
            "cache_creation_input_tokens": 200});
        for line in [
            json!({"type": "user", "timestamp": ts(at), "message": {"role": "user", "content": "go"}}),
            json!({"type": "assistant", "timestamp": ts(at + 19_000), "message": {"id": format!("m{i}"),
                "model": "claude-opus-5", "content": [{"type": "text", "text": "ok"}],
                "stop_reason": "end_turn", "usage": usage}}),
            json!({"type": "system", "subtype": "turn_duration", "durationMs": 20_000,
                "timestamp": ts(at + 20_000)}),
        ] {
            out += &format!("{line}\n");
        }
    }
    out
}

/// #109: the pace of the 5-hour limit needs several status lines, and each
/// load sees only the newest one. The samples kept beside it give the engine
/// and a query the tip to slow down, with the same numbers.
#[test]
fn a_rising_five_hour_limit_gives_the_tip() {
    let now = 1_789_300_000_000;
    let live = Live::new("pace", now);
    let transcript = live.project().join(format!("{LIVE}.jsonl"));
    live.append(&transcript, &quiet_turns(now));
    let status = live.home.0.join(format!(".cctop/status/{LIVE}.json"));
    std::fs::create_dir_all(status.parent().unwrap()).unwrap();
    // The series, then the payload it belongs to: the shim's order.
    let sampled = |series: &[(i64, f64)]| {
        let &(at, pct) = series.last().unwrap();
        let samples = serde_json::to_string(series).unwrap();
        std::fs::write(status.with_extension("5h.json"), samples).unwrap();
        let payload = json!({"session_id": LIVE, "rate_limits": {
            "five_hour": {"used_percentage": pct, "resets_at": now / 1000 + 4 * 3600},
            "seven_day": {"used_percentage": 20, "resets_at": now / 1000 + 4 * 86_400}}});
        std::fs::write(&status, payload.to_string()).unwrap();
        let written = std::time::UNIX_EPOCH + Duration::from_millis(at as u64 + 10);
        let f = std::fs::File::options().write(true).open(&status).unwrap();
        f.set_modified(written).unwrap();
    };
    let mut c = live.cctop();
    c.args(["serve", "--session", LIVE, "--surface", "pane"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut s = Serve::spawn(c);
    s.hello();
    s.want(&VERBS, None, false, false);
    let mut held = serde_json::Map::new();
    let mut polled = |s: &mut Serve| {
        s.poll(None, false);
        let r = s.round(60.0);
        assert_eq!(r["errors"], json!({}));
        for (verb, answer) in r["answers"].as_object().unwrap() {
            held.insert(verb.clone(), answer.clone());
        }
        Value::Object(held.clone())
    };
    let title = |a: &Value| a["coach"]["page"]["tip"]["title"].clone();
    let runs_out = |a: &Value| a["summary"]["limits"]["exhaustion_ms"]["value"].as_i64();
    assert_eq!(title(&polled(&mut s)), "Nothing to do right now");

    // 1 % a minute, 60 % at the newest: 40 minutes to go.
    let mut series: Vec<(i64, f64)> = (0..10)
        .map(|i| (now - 1_000 - (9 - i) * 60_000, 51.0 + i as f64))
        .collect();
    sampled(&series);
    let rising = polled(&mut s);
    assert_eq!(title(&rising), "Slow down before the 5-hour limit");
    assert_eq!(rising["coach"]["nudge"]["id"], "A13");
    let ex = runs_out(&rising).unwrap();
    let want = now - 1_000 + 40 * 60_000;
    assert!((ex - want).abs() <= 2, "{ex}, not {want}");
    assert_eq!(rising, live.fresh(), "polling says the same");

    // A new sample moves the moment, on both.
    series.push((now - 500, 61.0));
    sampled(&series);
    let moved = polled(&mut s);
    assert_ne!(runs_out(&moved).unwrap(), ex);
    assert_eq!(title(&moved), "Slow down before the 5-hour limit");
    assert_eq!(moved, live.fresh());

    // The limit is reached: too late to slow down.
    series.push((now - 400, 100.0));
    sampled(&series);
    let reached = polled(&mut s);
    assert_eq!(runs_out(&reached), None);
    assert_eq!(title(&reached), "Nothing to do right now");
    assert_eq!(reached, live.fresh());

    // Half an hour of a fast rise, then the limit was reset: what rose before
    // says nothing about the 1 %.
    series = (0..30)
        .map(|i| (now - 200 - (30 - i) * 60_000 + 1_000, 37.0 + 2.0 * i as f64))
        .collect();
    series.push((now - 200, 1.0));
    sampled(&series);
    let reset = polled(&mut s);
    assert_eq!(runs_out(&reset), None);
    assert_eq!(title(&reset), "Nothing to do right now");
    assert_eq!(reset, live.fresh());
}

// -- #77: the engine draws the overview's charts ---------------------------

/// Fixture B's clock as `tests/pane_boxes.rs` pins it: its newest line.
fn b_now() -> String {
    std::fs::read_to_string(fixture("session-b.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            v["timestamp"]
                .as_str()
                .and_then(cctop::metrics::cost::parse_ts_ms)
        })
        .max()
        .unwrap()
        .to_string()
}

fn want_drawn(s: &mut Serve, columns: u16, cell: Value) {
    s.send(
        json!({"want": {"verbs": ["overview"], "maxTurns": 20, "busy": false, "shown": true,
        "columns": columns, "cell": cell, "frames": 0}}),
    );
}

#[test]
fn the_engine_draws_what_query_round_columns_draws() {
    let home = Home::new("drawn");
    let session = path(&fixture("session-b.jsonl"));
    let now = b_now();
    let env: &[(&str, &str)] = &[("CCTOP_FAKE_NOW", &now)];
    let mut s = home.serve_with(&session, env);
    let hello = s.hello();
    assert_eq!(
        hello["draws"],
        json!(["cells", "png"]),
        "the hello says it draws"
    );
    assert_eq!(hello["palettes"], json!(["dark", "light"]), "and in what");
    want_drawn(&mut s, 122, Value::Null);
    let r = s.round(60.0);
    assert_eq!(
        r["drawnFor"],
        json!({"columns": 122, "cell": null, "palette": "dark", "body": null})
    );
    let overview = &r["answers"]["overview"];
    assert!(
        !overview.to_string().contains("\"drawn\""),
        "no drawn in the engine's overview"
    );
    let round = home.query_with(
        &[
            "round",
            "--verbs",
            "overview",
            "--columns",
            "122",
            "--max-turns",
            "20",
        ],
        &session,
        env,
    );
    let mut want = serde_json::Map::new();
    let charts = &round["answers"]["overview"]["page"]["charts"];
    for d in charts.as_array().unwrap().iter().map(|c| &c["drawn"]) {
        want.insert(d["key"].as_str().unwrap().to_string(), d.clone());
    }
    assert_eq!(want.len(), 4);
    let pictures = r["pictures"].as_object().unwrap();
    assert_eq!(pictures.len(), want.len());
    for (key, d) in pictures {
        assert_eq!(d["cells"], want[key]["cells"], "{key}");
    }
}

#[test]
fn the_engine_sends_pngs_for_the_planned_boxes() {
    let home = Home::new("pngs");
    let session = path(&fixture("session-b.jsonl"));
    let now = b_now();
    let mut s = home.serve_with(&session, &[("CCTOP_FAKE_NOW", &now)]);
    s.hello();
    want_drawn(&mut s, 122, json!({"w": 16, "h": 32}));
    let r = s.round(60.0);
    let pin: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pane/fixtures/pane-boxes.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let entry = pin["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["fixture"] == "b" && e["columns"] == 122 && e["body"].is_null())
        .unwrap();
    let mut planned: Vec<&str> = entry["plan"]["16x32"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    planned.sort();
    let pictures = r["pictures"].as_object().unwrap();
    let mut pngs: Vec<&str> = pictures
        .iter()
        .filter(|(_, d)| d["png"].is_string())
        .map(|(k, _)| k.as_str())
        .collect();
    pngs.sort();
    assert!(!pngs.is_empty());
    assert_eq!(pngs, planned);
    for (key, d) in pictures {
        match d["png"].as_str() {
            Some(png) => {
                assert!(png.starts_with("iVBORw0KGgo"), "{key}");
                assert_eq!(d["cell"], json!({"w": 16, "h": 32}));
            }
            None => assert!(d["cells"].is_string(), "{key}"),
        }
    }
}

/// #79: opening what is behind a chart draws that, once.
#[test]
fn a_new_body_draws_that_body() {
    let home = Home::new("body");
    let now = b_now();
    let session = path(&fixture("session-b.jsonl"));
    let mut s = home.serve_with(&session, &[("CCTOP_FAKE_NOW", &now)]);
    s.hello();
    want_drawn(&mut s, 122, Value::Null);
    s.round(60.0);
    let want = json!({"want": {"verbs": ["overview"], "maxTurns": 20, "busy": false,
        "shown": true, "columns": 122, "body": "cache"}});
    s.send(want.clone());
    let r = s.round(60.0);
    assert_eq!(r["drawnFor"]["body"], "cache");
    let keys: Vec<&String> = r["pictures"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["chart-cache", "chart-cache-bar"]);
    s.send(want);
    s.poll(Some(&["overview"]), false);
    let again = s.round(60.0);
    assert!(again["pictures"].as_object().unwrap().is_empty());
}

#[test]
fn an_old_want_gets_no_pictures() {
    let home = Home::new("oldwant");
    let mut s = home.serve(&path(&fixture("session-b.jsonl")));
    s.hello();
    s.want(&["overview", "summary"], Some(20), false, true);
    let r = s.round(60.0);
    assert!(
        r.get("pictures").is_none() && r.get("drawnFor").is_none(),
        "{}",
        r.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(",")
    );
    assert!(r["answers"]["overview"]["charts"].is_array());
    assert!(!r["answers"]["overview"].to_string().contains("\"drawn\""));
}

/// #108: with the clock held 30 s after the last line, the only thing that
/// can move a chart is what was read. Lines appended then move the words and
/// the drawings of one round together, and both are what a fresh query draws.
#[test]
fn an_append_inside_a_minute_moves_the_charts_with_the_text() {
    let home = Home::new("append-charts");
    let (first, rest) = cut(300);
    let file = home.0.join("grown.jsonl");
    std::fs::write(&file, first).unwrap();
    let session = path(&file);
    let last = |lines: &[String]| {
        lines
            .iter()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| cctop::metrics::cost::parse_ts_ms(v["timestamp"].as_str()?))
            .max()
            .unwrap()
    };
    let now = (last(&rest[..240]) + 30_000).to_string();
    let env: &[(&str, &str)] = &[("CCTOP_FAKE_NOW", &now)];
    let queried = || {
        let args = [
            "round",
            "--verbs",
            "overview",
            "--columns",
            "122",
            "--max-turns",
            "20",
        ];
        let round = home.query_with(&args, &session, env);
        round["answers"]["overview"].clone()
    };
    let page = |o: &Value| o["page"]["charts"].as_array().unwrap().clone();
    let mut s = home.serve_with(&session, env);
    s.hello();
    want_drawn(&mut s, 122, Value::Null);
    let r = s.round(60.0);
    let (mut held, mut words) = (r["pictures"].clone(), r["answers"]["overview"].clone());
    for step in 0..4 {
        let before = (held.clone(), page(&words));
        append(&file, &rest[step * 60..(step + 1) * 60].concat());
        let r = s.round(10.0);
        // One line carries both: no later one brings the charts.
        let moved = r["pictures"].as_object().unwrap();
        assert!(
            moved.contains_key("page-cost"),
            "step {step}: {:?}",
            moved.keys()
        );
        for (key, d) in moved {
            held[key] = d.clone();
        }
        words = r["answers"]["overview"].clone();
        let fresh = page(&queried());
        assert_eq!(fresh.len(), 4);
        for (now, fresh) in page(&words).iter().zip(&fresh) {
            let key = fresh["drawn"]["key"].as_str().unwrap();
            assert_eq!(now["figure"], fresh["figure"], "step {step}: {key}");
            assert_eq!(now["spec"], fresh["spec"], "step {step}: {key}");
            assert_eq!(
                held[key]["cells"], fresh["drawn"]["cells"],
                "step {step}: {key}"
            );
        }
        assert_ne!(
            (held.clone(), page(&words)),
            before,
            "step {step} moved nothing"
        );
    }
}
