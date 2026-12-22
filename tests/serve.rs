//! `cctop serve` end to end: the real binary over its own pipes. It says
//! hello before any load, answers only what changed, follows a growing
//! transcript, stays quiet while hidden, never writes the advisor file, and
//! exits when its input closes, its output breaks, its parent dies or its
//! lease runs out.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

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
    use std::os::unix::process::ExitStatusExt;
    let home = Home::new("stdout");
    let mut c = home.cctop("");
    c.args(["serve", "--session", &path(&fixture("session-b.jsonl"))])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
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
    assert!(
        status.success() || status.signal() == Some(libc::SIGPIPE),
        "{status:?}"
    );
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
        14,
        "{}",
        first["errors"]
    );
    assert_eq!(first["errors"], json!({}));
    assert!(s.next(3.0).is_none(), "nothing changed, nothing sent");
    let t = Instant::now();
    s.poll(None, false);
    let r = s.round(2.0);
    assert!(t.elapsed() < Duration::from_secs(2));
    assert_eq!(r["answers"], json!({}));
    assert_eq!(r["answered"].as_array().unwrap().len(), 14);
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
    let status = s.ended(4.0).expect("it ended without a lease");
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
