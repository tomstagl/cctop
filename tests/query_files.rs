//! The files of a session in a real repository (#91), end to end: git's line
//! counts are in `cctop query`, and the same on every surface.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

/// A folder with a `home` and a repository `repo`; removed on drop.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .env("GIT_AUTHOR_DATE", "2026-01-01T09:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T09:00:00Z")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

impl Folder {
    /// One commit, then a session that changed `a.rs` and made `new.rs`.
    fn new(tag: &str) -> Folder {
        let f =
            Folder(std::env::temp_dir().join(format!("cctop-files-{tag}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&f.0);
        let repo = f.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(f.0.join("home")).unwrap();
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.rs"), "1\n2\n3\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "c"]);
        std::fs::write(repo.join("a.rs"), "2\n3\n4\n5\n").unwrap();
        std::fs::write(repo.join("new.rs"), "1\n2\n3\n4\n5\n").unwrap();
        let mut lines = vec![
            json!({"type": "user", "timestamp": "2026-01-01T10:00:00.000Z", "cwd": repo, "promptSource": "typed", "message": {"role": "user", "content": "go"}}),
        ];
        for (i, (name, before)) in [("a.rs", json!("x")), ("new.rs", Value::Null)]
            .into_iter()
            .enumerate()
        {
            let (id, path) = (format!("w{i}"), repo.join(name));
            let at = format!("2026-01-01T10:00:1{i}.000Z");
            lines.push(json!({"type": "assistant", "timestamp": at, "message": {"id": id, "model": "claude-opus-5", "content": [{"type": "tool_use", "id": id, "name": "Write", "input": {"file_path": path, "content": "x"}}], "usage": {"output_tokens": 1}}}));
            lines.push(json!({"type": "user", "timestamp": at, "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}, "toolUseResult": {"filePath": path, "content": "x", "structuredPatch": [], "originalFile": before}}));
        }
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        let text = lines.join("\n") + "\n";
        std::fs::write(f.0.join("session.jsonl"), text).unwrap();
        f
    }

    fn query(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .arg("query")
            .args(args)
            .arg("--session")
            .arg(self.0.join("session.jsonl"))
            .env("HOME", self.0.join("home"))
            .env_remove("CCTOP_HOME")
            .output()
            .unwrap();
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{why}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

#[test]
fn query_has_the_line_counts_of_the_folder() {
    let f = Folder::new("counts");
    let files = f.query(&["files"]);
    let lines = |name: &str| {
        let row = files
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["path"].as_str().unwrap().ends_with(name));
        let row = row.unwrap();
        (
            row["lines_added"]["value"].as_u64(),
            row["lines_removed"]["value"].as_u64(),
        )
    };
    assert_eq!(lines("a.rs"), (Some(2), Some(1)));
    assert_eq!(lines("new.rs"), (Some(5), Some(0)));
    // The Console's work body has the sums of the same figures.
    let dashboard = f.query(&["dashboard"]).to_string();
    assert!(dashboard.contains("+7/\u{2212}1"), "{dashboard}");
    // A point in time has none: git knows only now.
    let early = f.query(&["files", "--lines", "3"]);
    assert_eq!(early[0]["lines_added"]["source"], "missing");
}
