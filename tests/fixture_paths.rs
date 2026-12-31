//! Fixtures are anonymised copies of real sessions, and the repo is public: no
//! file path of a real machine may be left in one (issue #44).

use std::path::{Path, PathBuf};

/// Where a real home, temp folder or project slug starts. The anonymiser
/// writes every path under `/home/user/`.
const REAL: &[&str] = &["/Users/", "/home/", "/private/", "/var/folders/", "-Users-"];
const ANONYMOUS: &str = "/home/user/";

fn leaks(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for prefix in REAL {
        for (at, _) in text.match_indices(prefix) {
            if !text[at..].starts_with(ANONYMOUS) {
                found.push(text[at..].chars().take(60).collect());
            }
        }
    }
    found
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn no_fixture_holds_a_real_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    files(&root.join("fixtures"), &mut all);
    files(&root.join("tests/pane/fixtures"), &mut all);
    assert!(all.len() > 20, "found only {} fixtures", all.len());
    for path in all {
        let bytes = std::fs::read(&path).unwrap();
        let found = leaks(&String::from_utf8_lossy(&bytes));
        assert!(
            found.is_empty(),
            "{} holds real paths, run scripts/anonymise-transcript.py: {found:?}",
            path.display()
        );
    }
}

#[test]
fn a_real_path_is_found_as_a_key_and_as_a_value() {
    let line = r#"{"trackedFileBackups":{"/Users/me/x.rs":{}},"cwd":"/home/me/y"}"#;
    assert_eq!(leaks(line).len(), 2);
    assert!(leaks(r#"{"cwd":"/home/user/project"}"#).is_empty());
}
