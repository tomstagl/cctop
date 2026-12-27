//! The Events page (#92) of the session `scripts/pane_e2e.py events` shows, end
//! to end: the script's session is the approved drawing's.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// A folder of this test, removed on drop.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn script(args: &[&str]) -> Vec<u8> {
    let out = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/events-session.py"))
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    out.stdout
}

fn query(verb: &str, session: &Path, home: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", verb, "--session"])
        .arg(session)
        .env("HOME", home)
        .env("CCTOP_HOME", home.join("cctop"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// `name: said` of every note.
fn notes(p: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let all = p["notes"].as_array().unwrap().iter();
    all.map(|n| format!("{}: {}", text(&n["names"][0]), text(&n["said"][0])))
        .collect()
}

#[test]
fn the_scripts_session_is_the_drawings() {
    let f = Folder(std::env::temp_dir().join(format!("cctop-events-{}", std::process::id())));
    std::fs::create_dir_all(&f.0).unwrap();
    let session = f.0.join("session.jsonl");
    script(&[session.to_str().unwrap()]);
    let append = |lines: Vec<u8>| {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&session)
            .unwrap();
        file.write_all(&lines).unwrap();
    };
    let p = query("events-page", &session, &f.0);
    assert_eq!(
        p["headline"],
        "Fine until turn 11; one thing is still open: git push"
    );
    assert_eq!(
        notes(&p),
        [
            "cargo test and a helper failed: 14:04 and 14:05, solved in turn 12",
            "cargo test passed, then a commit: 14:15 and 14:16",
            "git push denied: 14:19, needs your approval",
        ]
    );
    assert_eq!(
        p["next"]["text"],
        "ask Claude to push again, and allow it this time."
    );
    let turns = p["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 14);
    let calls: u64 = turns.iter().map(|t| t["calls"].as_u64().unwrap()).sum();
    assert_eq!(calls, 128);
    // The log behind it has as many as the button says.
    let log = query("events", &session, &f.0);
    let n = log.as_array().unwrap().len();
    assert_eq!(p["log"][0], format!("All {n} events"));

    append(script(&["--pushed"]));
    let p = query("events-page", &session, &f.0);
    assert_eq!(p["headline"], "Fine until turn 11; nothing is still open");
    assert_eq!(p["next"], Value::Null);

    append(script(&["--fails", "28"]));
    let p = query("events-page", &session, &f.0);
    assert_eq!(
        p["headline"],
        "Fine until turn 11; one thing is still open: npm test"
    );
    let failed = notes(&p);
    let again = failed.iter().filter(|n| n.starts_with("npm test"));
    let again: Vec<&String> = again.collect();
    assert_eq!(again, ["npm test failed: 28 times, last 14:23, still open"]);
}
