//! `make bench` (#84, asked for in #33): how the cost of reading a session
//! grows with it. A made-up session is read at a quarter of its size and
//! whole. A reader that goes over what it already read costs sixteen times
//! as much on four times the session, one that reads each line once four
//! times. A round after a new line is held against reading the whole session.
//! Ratios are checked, never a time, so a slow machine passes too.
//!
//! Ignored in `cargo test`: the whole session is 100 MB, with 150 subagents
//! and a spool of 30,000 events. `CCTOP_BENCH_MB` sets another size.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

/// How often the CPU is taken; the least of them counts, since another
/// program only ever adds to it.
const RUNS: usize = 3;
/// Four times the session costs at most this much more: 4 when every line is
/// read once, 16 when all of it is read again for each.
const MOST: f64 = 6.0;
/// What a hook may cost more on four times the spool: it only appends to it.
const MOST_APPENDED: f64 = 2.0;
/// A round after one new line, as a part of the first round, which reads the
/// whole session: a twentieth and less today, 1 for a reader that starts over.
const MOST_OF_A_READ: f64 = 0.25;
const ID: &str = "5e551011-0000-4000-8000-000000000084";

/// What `small` and `whole` (four times as large) cost, and whether the cost
/// grows no faster than the session.
fn grows_with_the_session(what: &str, small: f64, whole: f64, most: f64) -> bool {
    // Below a hundredth of a second the clock's own steps are most of it.
    let ratio = whole / small.max(0.01);
    println!("{what}: {small:.3} s, then {whole:.3} s of CPU on four times as much: {ratio:.1}x");
    ratio <= most
}

fn least(mut run: impl FnMut() -> f64) -> f64 {
    (0..RUNS).map(|_| run()).fold(f64::INFINITY, f64::min)
}

/// A HOME with one session of about `mb` megabytes; removed on drop.
struct Home(PathBuf);

impl Home {
    fn new(mb: usize) -> Home {
        let dir = std::env::temp_dir().join(format!("cctop-growth-{mb}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join(".claude/projects/-bench");
        let agents = project.join(ID).join("subagents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::create_dir_all(dir.join(".cctop/events")).unwrap();
        let fixture = |name: &str| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
            std::fs::read_to_string(root.join(name)).unwrap()
        };
        // Fixture B again and again, every id its own.
        let b = fixture("session-b.jsonl");
        let mut main = std::fs::File::create(project.join(format!("{ID}.jsonl"))).unwrap();
        for n in 0..(mb * 1_000_000).div_ceil(b.len()) {
            main.write_all(own_ids(&b, n).as_bytes()).unwrap();
        }
        let name = "session-c/subagents/agent-a2de915228d5f40fe";
        let (lines, meta) = (
            fixture(&format!("{name}.jsonl")),
            fixture(&format!("{name}.meta.json")),
        );
        for n in 0..mb * 3 / 2 {
            let id = format!("a{n:016x}");
            let lines = own_ids(&lines, n).replace("a2de915228d5f40fe", &id);
            std::fs::write(agents.join(format!("agent-{id}.jsonl")), lines).unwrap();
            std::fs::write(agents.join(format!("agent-{id}.meta.json")), &meta).unwrap();
        }
        let mut spool = String::new();
        for n in 0..mb * 300 {
            let event = if n % 2 == 0 {
                "PreToolUse"
            } else {
                "PostToolUse"
            };
            let payload = json!({"hook_event_name": event, "session_id": ID, "tool_name": "Bash", "tool_use_id": format!("t{}", n / 2)});
            let line = json!({"at": 1_780_000_000_000_u64 + n as u64, "event": event, "session_id": ID, "payload": payload});
            writeln!(spool, "{line}").unwrap();
        }
        std::fs::write(dir.join(format!(".cctop/events/{ID}.jsonl")), spool).unwrap();
        Home(dir)
    }

    fn transcript(&self) -> PathBuf {
        self.0.join(format!(".claude/projects/-bench/{ID}.jsonl"))
    }

    fn cctop(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
        c.args(args)
            .env("HOME", &self.0)
            .env_remove("CCTOP_HOME")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CCTOP_FAKE_NOW")
            .stderr(Stdio::null());
        c
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn own_ids(lines: &str, n: usize) -> String {
    ["toolu_", "msg_", "req_", "\"uuid\":\"", "\"parentUuid\":\""]
        .iter()
        .fold(lines.to_string(), |text, id| {
            text.replace(id, &format!("{id}{n}x"))
        })
}

fn seconds(t: libc::timeval) -> f64 {
    t.tv_sec as f64 + t.tv_usec as f64 / 1e6
}

/// Waits for `child` and gives the CPU it took.
fn cpu_of(child: Child) -> f64 {
    let mut status = 0;
    // SAFETY: a zeroed rusage is a valid one, and both pointers live through the call.
    let (got, usage) = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        let got = libc::wait4(child.id() as i32, &mut status, 0, &mut usage);
        (got, usage)
    };
    assert_eq!(got, child.id() as i32);
    assert_eq!(status, 0, "it failed");
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

/// An engine that gives one round, then `rounds` more, each after a new line
/// in the transcript; the CPU of its whole life.
fn engine(home: &Home, rounds: usize) -> f64 {
    let mut c = home.cctop(&["serve", "--session", ID, "--surface", "pane"]);
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut answered = |what: &str| {
        let is_round = |line: String| {
            let v: Value = serde_json::from_str(&line).unwrap();
            v["kind"] == "round" && v["answered"].as_array().is_some_and(|a| !a.is_empty())
        };
        assert!(lines.by_ref().any(|l| is_round(l.unwrap())), "{what}");
    };
    let want = json!({"want": {"verbs": ["dashboard", "files", "agents"], "maxTurns": null, "busy": false, "shown": true}});
    writeln!(stdin, "{want}").unwrap();
    answered("the first round");
    let mut transcript = std::fs::File::options()
        .append(true)
        .open(home.transcript())
        .unwrap();
    for n in 0..rounds {
        let line = json!({"type": "user", "uuid": format!("new{n}-{}", child.id()), "timestamp": "2026-12-27T12:00:00.000Z", "promptSource": "typed", "message": {"role": "user", "content": "go"}});
        writeln!(transcript, "{line}").unwrap();
        writeln!(stdin, "{}", json!({"poll": {"verbs": null, "fresh": true}})).unwrap();
        answered("a round after a new line");
    }
    drop(stdin);
    // To its end: an engine with a last round to write waits for a reader.
    lines.for_each(drop);
    cpu_of(child)
}

fn whole_mb() -> usize {
    let set = std::env::var("CCTOP_BENCH_MB").ok();
    set.map_or(100, |v| v.parse().expect("CCTOP_BENCH_MB is a number"))
}

#[test]
#[ignore = "make bench"]
fn a_large_session_costs_no_more_a_line_than_a_small_one() {
    let whole = whole_mb();
    let homes = [Home::new(whole / 4), Home::new(whole)];
    let mut slow = Vec::new();
    let mut check = |what: &'static str, most: f64, cost: &dyn Fn(&Home) -> f64| {
        let [small, whole] = [0, 1].map(|i| least(|| cost(&homes[i])));
        if !grows_with_the_session(what, small, whole, most) {
            slow.push(what);
        }
        whole
    };
    check("cctop query round", MOST, &|h| {
        let mut c = h.cctop(&[
            "query",
            "round",
            "--verbs",
            "dashboard,files,agents",
            "--session",
            ID,
        ]);
        cpu_of(c.stdout(Stdio::null()).spawn().unwrap())
    });
    let first = check("cctop serve, the first round", MOST, &|h| engine(h, 0));
    check("cctop hook", MOST_APPENDED, &|h| {
        let mut c = h.cctop(&["hook"]);
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let event = json!({"hook_event_name": "PreToolUse", "session_id": ID, "tool_name": "Bash", "tool_use_id": "new"});
        write!(child.stdin.take().unwrap(), "{event}").unwrap();
        cpu_of(child)
    });
    let rounds = 40;
    let more = least(|| engine(&homes[1], rounds)) - first;
    let part = more / rounds as f64 / first;
    println!("cctop serve, a round after a new line: {part:.3} of reading it all");
    if part > MOST_OF_A_READ {
        slow.push("cctop serve, a round after a new line");
    }
    assert!(slow.is_empty(), "grows faster than the session: {slow:?}");
}

/// The CPU this thread has used.
fn thread_cpu() -> f64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the pointer lives through the call.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// The benchmark must see a reader that starts over for every line.
#[test]
#[ignore = "make bench"]
fn a_reader_that_starts_over_for_every_line_is_caught() {
    let home = Home::new(2);
    let text = std::fs::read_to_string(home.transcript()).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| l.len() < 2_000).collect();
    let parse = |of: &[&str]| {
        let parsed = of.iter().map(|l| serde_json::from_str::<Value>(l).unwrap());
        std::hint::black_box(parsed.filter(|v| v["type"] == "user").count());
    };
    let cost = |n: usize, starts_over: bool| {
        least(|| {
            let from = thread_cpu();
            for i in 1..=n {
                parse(&lines[if starts_over { 0 } else { i - 1 }..i]);
            }
            thread_cpu() - from
        })
    };
    let n = lines.len().min(600);
    let (small, whole) = (cost(n / 4, true), cost(n, true));
    assert!(!grows_with_the_session("starts over", small, whole, MOST));
    // The same lines, each read once; enough of them for the clock.
    let once = |n: usize| (0..200).map(|_| cost(n, false)).sum();
    assert!(grows_with_the_session(
        "reads on",
        once(n / 4),
        once(n),
        MOST
    ));
}
