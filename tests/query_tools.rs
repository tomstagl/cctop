//! The Tools page (#89) of the session `scripts/pane_e2e.py tools` shows, end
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

fn script(arg: &str) -> Vec<u8> {
    let out = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/tools-session.py"))
        .arg(arg)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    out.stdout
}

fn page(session: &Path, home: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", "tools-page", "--session"])
        .arg(session)
        .env("HOME", home)
        .env("CCTOP_HOME", home.join("cctop"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn the_scripts_session_is_the_drawings() {
    let f = Folder(std::env::temp_dir().join(format!("cctop-tools-{}", std::process::id())));
    std::fs::create_dir_all(&f.0).unwrap();
    let session = f.0.join("session.jsonl");
    script(session.to_str().unwrap());
    let p = page(&session, &f.0);
    assert_eq!(
        p["headline"],
        "Three results brought in about 54k of the 153k tokens"
    );
    let large: Vec<(u64, &str, &str)> = p["large"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["turn"].as_u64().unwrap(),
                l["names"][0].as_str().unwrap(),
                l["size"][0].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        large,
        [
            (4, "docs/metrics.md", "≈14k in one read"),
            (9, "src/state.rs", "≈22k in one read"),
            (11, "cargo test", "≈18k of output"),
        ]
    );
    assert_eq!(p["turns"].as_array().unwrap().len(), 14);
    assert_eq!(p["broken"]["what"], "git push denied");
    assert_eq!(p["broken"]["said"], ", in turn 13");
    // The push that worked takes the line away.
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&session)
        .unwrap();
    file.write_all(&script("--pushed")).unwrap();
    assert_eq!(page(&session, &f.0)["broken"], Value::Null);
}
