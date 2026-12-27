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
