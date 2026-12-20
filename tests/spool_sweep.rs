//! Issue #68, end to end: the first `cctop hook` of a day starts a detached
//! sweep. It takes tool text out of the spools of ended sessions, deletes old
//! spools and leaves those of running sessions alone.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const DAY: Duration = Duration::from_secs(24 * 3600);

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let dir =
            std::env::temp_dir().join(format!("cctop-it-sweep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".cctop/events")).unwrap();
        std::fs::create_dir_all(dir.join(".claude/sessions")).unwrap();
        Home(dir)
    }

    fn spool(&self, id: &str) -> PathBuf {
        self.0.join(format!(".cctop/events/{id}.jsonl"))
    }

    fn stamp(&self) -> PathBuf {
        self.0.join(".cctop/spool-sweep")
    }

    /// A spool as v0.11.0 wrote it: a tool batch in full, then `event`.
    fn dirty(&self, id: &str, event: &str) -> PathBuf {
        let line = |event: &str, mut payload: serde_json::Value| {
            payload["hook_event_name"] = event.into();
            payload["session_id"] = id.into();
            serde_json::json!({"at": 1, "event": event, "session_id": id, "payload": payload})
                .to_string()
                + "\n"
        };
        let calls = serde_json::json!({"tool_calls": [
            {"tool_name": "Bash", "tool_use_id": "a", "tool_input": {"command": "SECRET"}, "tool_response": "SECRET"},
        ]});
        let path = self.spool(id);
        let text = line("PostToolBatch", calls) + &line(event, serde_json::json!({}));
        std::fs::write(&path, text).unwrap();
        path
    }

    /// `cctop hook` with one event of `id` on stdin; silent, and always 0.
    fn hook(&self, id: &str, env: &[(&str, &str)]) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .arg("hook")
            .env("HOME", &self.0)
            .env_remove("CCTOP_HOME")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CCTOP_FAKE_NOW")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let event = serde_json::json!({"hook_event_name": "PreToolUse", "session_id": id, "tool_name": "Bash", "tool_use_id": "t1"});
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(event.to_string().as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
        assert!(read(&self.spool(id)).contains("PreToolUse"));
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

fn age(path: &Path, by: Duration) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - by).unwrap();
}

/// The sweep is detached: wait for what it does.
fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "not within 30 s: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_first_hook_cleans_ended_sessions_and_leaves_running_ones() {
    let home = Home::new("first");
    let ended = home.dirty("ended", "SessionEnd");
    let running = home.dirty("running", "Stop");
    let old = home.dirty("old", "SessionEnd");
    age(&old, 8 * DAY);
    age(&running, DAY);
    let entry = home.0.join(".claude/sessions/1.json");
    let own = serde_json::json!({"pid": std::process::id(), "sessionId": "running", "cwd": "/x"});
    std::fs::write(&entry, own.to_string()).unwrap();
    let before = read(&running);

    home.hook("fourth", &[]);
    eventually("the ended spool is clean", || {
        !read(&ended).contains("SECRET")
    });
    eventually("the old spool is gone", || !old.exists());
    // One sweep handles all files; give it the time to reach this one too.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(read(&running), before);

    // It ends without a word, and a day later the next hook runs.
    std::fs::remove_file(&entry).unwrap();
    age(&running, Duration::from_secs(11 * 60));
    age(&home.stamp(), 25 * DAY / 24);
    home.hook("fourth", &[]);
    eventually("the spool of the session that ended is clean", || {
        !read(&running).contains("SECRET")
    });
}

#[test]
fn a_second_hook_on_the_same_day_starts_no_sweep() {
    let home = Home::new("second");
    let first = home.dirty("first", "SessionEnd");
    home.hook("mine", &[]);
    eventually("the first sweep ran", || !read(&first).contains("SECRET"));
    let swept = modified(&home.stamp());
    let late = home.dirty("late", "SessionEnd");
    home.hook("mine", &[]);
    assert_eq!(modified(&home.stamp()), swept);
    std::thread::sleep(Duration::from_secs(2));
    assert!(read(&late).contains("SECRET"));
}

#[test]
fn a_fixed_clock_never_sweeps() {
    let home = Home::new("clock");
    let old = home.dirty("old", "SessionEnd");
    age(&old, 8 * DAY);
    let next_year = SystemTime::now() + 365 * DAY;
    let ms = next_year.duration_since(SystemTime::UNIX_EPOCH).unwrap();
    let ms = ms.as_millis().to_string();
    home.hook("mine", &[("CCTOP_FAKE_NOW", &ms)]);
    assert!(!home.stamp().exists());
    std::thread::sleep(Duration::from_secs(2));
    assert!(read(&old).contains("SECRET"));
}
