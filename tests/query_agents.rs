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
    assert_eq!(p["background"][0]["time"], "41 minutes");
    assert_eq!(p["servers"]["lines"][0]["text"], "playwright needs a login");
    // The helper Claude waited for is done.
    script(&["--reviewed", path]);
    let after = helpers(&page(&session, &f.0));
    assert!(after[1].starts_with("Review the diff: "), "{after:?}");
}
