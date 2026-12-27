//! The Advisor page (#93) of the session `scripts/pane_e2e.py advisor` shows,
//! end to end: every verb that names the tip names one saving.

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

fn cctop(args: &[&str], session: &Path, home: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(args)
        .arg("--session")
        .arg(session)
        .env("HOME", home)
        .env("CCTOP_HOME", home.join("cctop"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_scripts_session_has_one_saving() {
    let f = Folder(std::env::temp_dir().join(format!("cctop-advisor-{}", std::process::id())));
    std::fs::create_dir_all(&f.0).unwrap();
    let session = f.0.join("session.jsonl");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/coach-session.py");
    let made = Command::new("python3")
        .arg("-I")
        .args([&script, &session])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let query = |verb: &str| -> Value {
        serde_json::from_str(&cctop(&["query", verb], &session, &f.0)).unwrap()
    };
    let p = query("advisor-page");
    let line = p["number"]["line"].as_str().unwrap();
    let usd = line.split(' ').nth(1).unwrap();
    assert!(usd.starts_with('$'), "{line}");
    assert_eq!(
        line,
        format!("about {usd} less per turn if you start fresh")
    );
    let saving = format!("≈{usd}/turn");
    assert_eq!(p["tips"][0]["saving"], saving);
    assert_eq!(p["bars"][1]["inside"], format!("≈{usd} saved"));

    let coach = query("coach");
    assert_eq!(coach["nudge"]["saving"], saving);
    let page = &coach["page"];
    assert_eq!(page["after"]["words"][1], format!("{usd} less"));
    assert_eq!(page["after"]["value"], p["bars"][1]["value"]);
    assert_eq!(page["ends"][1]["value"], p["bars"][0]["value"]);
    for key in ["rule", "title", "side", "button"] {
        assert_eq!(page["tip"][key], p["tip"][key], "{key}");
    }
    let advice = query("advice");
    assert_eq!(advice["primary"]["saving"], saving);
    assert_eq!(advice["items"][0]["saving"], saving);
    let said = format!("saves {saving}");
    assert!(query("dashboard").to_string().contains(&said));
    let advised = cctop(&["advise"], &session, &f.0);
    assert!(
        advised.contains(&format!("saving:   {saving}")),
        "{advised}"
    );
    let report = cctop(&["report", "--out", "-"], &session, &f.0);
    assert!(report.contains(&format!("_({said})_")), "{report}");
}
