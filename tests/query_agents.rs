//! The Agents page (#90) of the session `scripts/pane_e2e.py agents` shows, end
//! to end: the script's session is the approved drawing's.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The session's last moment.
const AT: &str = "1767265934000";

/// A folder of this test, removed on drop.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn script(args: &[&str]) {
    let out = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/agents-session.py"))
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

fn page(session: &Path, home: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", "agents-page", "--session"])
        .arg(session)
        .env("HOME", home)
        .env("CCTOP_HOME", home.join("cctop"))
        .env("CCTOP_FIXTURE_LIVE", "1")
        .env("CCTOP_FAKE_NOW", AT)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// `name: said` of every helper.
fn helpers(p: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let all = p["helpers"].as_array().unwrap().iter();
    all.map(|h| format!("{}: {}", text(&h["names"][0]), text(&h["said"][0])))
        .collect()
}

#[test]
fn the_scripts_session_is_the_drawings() {
    let f = Folder(std::env::temp_dir().join(format!("cctop-agents-{}", std::process::id())));
    std::fs::create_dir_all(&f.0).unwrap();
    let session = f.0.join("session.jsonl");
    let path = session.to_str().unwrap();
    script(&[path, "--at", AT]);
    let p = page(&session, &f.0);
    assert_eq!(
        p["headline"],
        "One helper failed in turn 11; the tests passed in turn 12"
    );
    assert_eq!(
        helpers(&p),
        [
            "Run the test suite failed: 3m 22s, ≈$0.36",
            "Review the diff, still running: 2m 04s, ≈$0.41 so far",
            "Explore the parser: 1m 10s, ≈$0.18",
        ]
    );
    assert_eq!(p["turns"].as_array().unwrap().len(), 14);
    assert_eq!(p["turns"][13]["usd"], 2.33);
    assert_eq!(p["team"]["words"], "3 teammates, 2 working");
    assert_eq!(p["team"]["cost"], "≈$3.00");
    assert_eq!(p["runs"][0]["words"], "build ticket, step 2: Verify");
    assert_eq!(p["runs"][0]["cost"], "≈$1.20");
    assert_eq!(p["background"][0]["name"], "npm run dev");
    assert_eq!(p["background"][0]["time"][0], "41 minutes");
    assert_eq!(p["servers"]["lines"][0]["text"], "playwright needs a login");
    // The helper Claude waited for is done.
    script(&["--reviewed", path]);
    let after = helpers(&page(&session, &f.0));
    assert!(after[1].starts_with("Review the diff: "), "{after:?}");
}

/// A session of this process, with two MCP servers under it.
struct Live {
    home: Folder,
    servers: Vec<std::process::Child>,
}

impl Drop for Live {
    fn drop(&mut self) {
        for s in &mut self.servers {
            let _ = s.kill();
            let _ = s.wait();
        }
    }
}

const LIVE: &str = "a6e27090-0000-4000-8000-000000000000";

impl Live {
    /// One at a time: the servers are children of this process.
    fn new() -> Live {
        let home = Folder(std::env::temp_dir().join(format!("cctop-mcp-{}", std::process::id())));
        let write = |path: PathBuf, text: String| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let (dot, work) = (home.0.join(".claude"), home.0.join("work"));
        let pid = std::process::id();
        write(
            dot.join(format!("sessions/{pid}.json")),
            serde_json::json!({"pid": pid, "sessionId": LIVE, "cwd": work, "startedAt": 1, "status": "idle", "updatedAt": 1}).to_string(),
        );
        write(
            dot.join("projects").join(cctop::slug(&work)).join(format!("{LIVE}.jsonl")),
            r#"{"type":"user","timestamp":"2026-01-01T10:00:00.000Z","promptSource":"typed","message":{"role":"user","content":"go"}}"#.to_string() + "\n",
        );
        // Fresh, so no answer starts a detached refresh.
        write(
            home.0.join(".cctop/baseline.json"),
            r#"{"computed_at_ms":1767265934000,"days":7,"sessions":3,"cost_per_turn":null,"tokens_per_turn":null,"cache_hit_ratio":null,"tool_error_rate":null,"model_mix":{}}"#.into(),
        );
        let args = |server: u32| format!("8{server}{pid}");
        write(
            dot.join("mcp.json"),
            serde_json::json!({"mcpServers": {
                "github": {"command": "/bin/sleep", "args": [args(1)]},
                "linear": {"command": "/bin/sleep", "args": [args(2)]},
                "never": {"command": "/bin/ghost", "args": []},
            }})
            .to_string(),
        );
        let start = |n| Command::new("/bin/sleep").arg(args(n)).spawn().unwrap();
        Live {
            servers: vec![start(1), start(2)],
            home,
        }
    }

    fn cctop(&self, args: &[&str], after_s: i64) -> Vec<u8> {
        let now = AT.parse::<i64>().unwrap() + after_s * 1000;
        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .args(args)
            .args(["--session", LIVE])
            .env("HOME", &self.home.0)
            .env_remove("CCTOP_HOME")
            .env("CCTOP_FAKE_NOW", now.to_string())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        out.stdout
    }

    fn query(&self, verb: &str, after_s: i64) -> Value {
        serde_json::from_slice(&self.cctop(&["query", verb], after_s)).unwrap()
    }

    fn run(&self, after_s: i64) -> String {
        let args = ["run", "--once", "--size", "62x40", "--keys", "6,Enter,6"];
        String::from_utf8(self.cctop(&args, after_s)).unwrap()
    }
}

/// `cctop run` and `cctop query` (and with it the pane) count the same
/// servers, and one that stopped stays on the page, whoever saw it run.
#[test]
fn every_surface_counts_the_same_servers() {
    let mut live = Live::new();
    let p = live.query("agents-page", 0);
    assert_eq!(p["list"][0], "Both servers", "{p}");
    assert_eq!(p["servers"], Value::Null);
    let run = live.run(0);
    assert!(run.contains("Both servers"), "{run}");
    let names = |v: &Value| -> Vec<String> {
        let all = v["mcp"].as_array().unwrap().iter();
        all.map(|m| m["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(&live.query("agents", 0)), ["github", "linear"]);

    live.servers[0].kill().unwrap();
    live.servers[0].wait().unwrap();
    for after in [31, 40, 100, 4_000] {
        let p = live.query("agents-page", after);
        assert_eq!(
            p["servers"]["lines"][0]["text"], "github stopped",
            "{after}: {p}"
        );
        assert_eq!(p["list"][0], "Both servers");
        let run = live.run(after);
        assert!(run.contains("■ github stopped"), "{after}: {run}");
        assert!(run.contains("Both servers"), "{after}: {run}");
    }
    assert_eq!(names(&live.query("agents", 4_000)), ["linear"]);

    // What the last `Stop` hook listed is counted and listed, as in
    // `cctop run` (tests/tui_pty.rs).
    let events = live.home.0.join(".cctop/events");
    std::fs::create_dir_all(&events).unwrap();
    let stop = serde_json::json!({"at": AT.parse::<i64>().unwrap(), "event": "Stop", "session_id": LIVE,
        "payload": {"background_tasks": [{"id": "m1", "type": "monitor", "status": "running"}]}});
    std::fs::write(events.join(format!("{LIVE}.jsonl")), format!("{stop}\n")).unwrap();
    let want = "All 2 servers and 1 background task";
    assert_eq!(live.query("agents-page", 4_000)["list"][0], want);
    let tasks = live.query("agents", 4_060)["tasks"].clone();
    assert_eq!(tasks.as_array().unwrap().len(), 1, "{tasks}");
    // Not the clock: an answer with it would never be the same twice.
    assert_eq!(tasks[0]["started_at_ms"], AT.parse::<i64>().unwrap());
}
