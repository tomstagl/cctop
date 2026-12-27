//! The old plugin with this binary: what an installed plugin of an earlier
//! release reads from `cctop` is still there, byte for byte.
//!
//! A plugin talks to the binary through three things only: the `Commands:`
//! block of `cctop query --help` (the pane polls only the verbs listed
//! there), the argv of a single verb (`query <verb> --session <path>
//! --surface pane`, the overview with `--max-turns`; the skills call their
//! verbs plainly), and the JSON that verb prints. The first is checked against the
//! verbs plugin 0.13.0 polls, the last against `tests/query_compat.pins`: the
//! SHA-256 of every verb's answer for every fixture, as the last binary
//! without `query round` printed it (0.11.0 with the price changes of #94,
//! the build plugin 0.13.0 polls verb by verb). A verb whose JSON changes on purpose breaks an
//! installed plugin that reads it, so the pins move only with that decision:
//! `CCTOP_PINS_UPDATE=1 cargo test --test query_compat` rewrites them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

/// The verbs the pane of plugin 0.13.0 polls (`QUERY_VERBS` in its
/// `plugin/hooks/model.ts`), each with the argv it passes.
const PANE_VERBS: [&str; 9] = [
    "summary",
    "dashboard",
    "overview",
    "coach",
    "tools",
    "files",
    "agents",
    "advice",
    "events",
];

/// The binary's other verbs, which the skills (`ledger`, `prefix`, `baseline`)
/// and the model call plainly.
const SKILL_VERBS: [&str; 5] = ["ledger", "prefix", "sources", "lineage", "baseline"];

/// The clock of a fixture without its own `.now`: the answers must not
/// depend on when the test runs.
const FAKE_NOW: &str = "1790000000000";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Home {
        let dir =
            std::env::temp_dir().join(format!("cctop-it-compat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    /// `cctop query <args>` from the repository root, so a fixture is named
    /// by its relative path and the answers (which name the transcripts of a
    /// team) are the same in every checkout.
    fn query(&self, args: &[&str], now: &str) -> Vec<u8> {
        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .current_dir(root())
            .arg("query")
            .args(args)
            .env("HOME", &self.0)
            .env("CCTOP_FAKE_NOW", now)
            .env_remove("CCTOP_HOME")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixtures() -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(root().join("fixtures"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    all.sort();
    assert!(all.len() >= 10, "{all:?}");
    all
}

/// Every pinned call: a key (`<fixture> <verb>[ <args>]`) and its argv.
fn calls(fixture: &str) -> Vec<(String, Vec<String>)> {
    let session = format!("fixtures/{fixture}");
    let mut out = Vec::new();
    for verb in PANE_VERBS {
        let argv = vec![
            verb.into(),
            "--session".into(),
            session.clone(),
            "--surface".into(),
            "pane".into(),
        ];
        out.push((format!("{fixture} {verb}"), argv));
    }
    // The overview as the pane asks it once it knows its width.
    let argv = [
        "overview",
        "--session",
        &session,
        "--surface",
        "pane",
        "--max-turns",
        "16",
    ];
    out.push((
        format!("{fixture} overview --max-turns 16"),
        argv.map(String::from).to_vec(),
    ));
    for verb in SKILL_VERBS {
        out.push((
            format!("{fixture} {verb}"),
            vec![verb.into(), "--session".into(), session.clone()],
        ));
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// An answer without the overview's `page` (#79) or the coach's (#88), objects an installed
/// plugin does not read; everything around it stays byte for byte.
fn before_the_page(answer: Vec<u8>) -> Vec<u8> {
    let text = String::from_utf8(answer).unwrap();
    let Some(from) = text.find("\n  \"page\": {") else {
        return text.into_bytes();
    };
    let end = "\n  },";
    let to = from + text[from..].find(end).unwrap() + end.len();
    format!("{}{}", &text[..from], &text[to..]).into_bytes()
}

/// The answers of this binary, by key.
fn answers() -> BTreeMap<String, String> {
    let all = std::sync::Mutex::new(BTreeMap::new());
    std::thread::scope(|s| {
        for fixture in fixtures() {
            let all = &all;
            s.spawn(move || {
                let home = Home::new(fixture.trim_end_matches(".jsonl"));
                let now = std::fs::read_to_string(
                    root()
                        .join("fixtures")
                        .join(fixture.replace(".jsonl", ".now")),
                )
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| FAKE_NOW.to_string());
                for (key, argv) in calls(&fixture) {
                    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
                    let sum = hex(&before_the_page(home.query(&argv, &now)));
                    all.lock().unwrap().insert(key, sum);
                }
            });
        }
    });
    all.into_inner().unwrap()
}

const PINS: &str = "tests/query_compat.pins";
const PINS_HEAD: &str = "# SHA-256 of `cctop query` answers per fixture and verb, as the last binary\n\
# without `query round` printed them (tests/query_compat.rs). Installed plugins read these; never hand-edit:\n\
# CCTOP_PINS_UPDATE=1 cargo test --test query_compat rewrites them when a verb changes on purpose.\n";

#[test]
fn every_verb_answers_what_the_previous_binary_printed() {
    let now = answers();
    let path = root().join(PINS);
    if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
        let mut text = PINS_HEAD.to_string();
        for (key, sum) in &now {
            text.push_str(&format!("{key} {sum}\n"));
        }
        std::fs::write(&path, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let pinned: BTreeMap<String, String> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let (key, sum) = l.rsplit_once(' ').unwrap();
            (key.to_string(), sum.to_string())
        })
        .collect();
    let changed: Vec<&String> = pinned
        .iter()
        .filter(|(k, v)| now.get(*k) != Some(*v))
        .map(|(k, _)| k)
        .collect();
    assert!(
        changed.is_empty(),
        "these answers differ from what an installed plugin was built against: {changed:?}"
    );
    let unpinned: Vec<&String> = now.keys().filter(|k| !pinned.contains_key(*k)).collect();
    assert!(unpinned.is_empty(), "not pinned yet: {unpinned:?}");
}

/// The verbs of the `Commands:` block as the plugin reads it: one verb per
/// line up to the blank line before `Options:` (`helpCommands` in
/// `plugin/hooks/poller.ts`, `parseQueryVerbs` in plugin 0.13.0).
fn help_commands(help: &str) -> Vec<String> {
    let mut lines = help.lines().skip_while(|l| l.trim() != "Commands:").skip(1);
    let mut found = Vec::new();
    for line in lines.by_ref() {
        if line.trim().is_empty() {
            break;
        }
        if line.starts_with(char::is_whitespace) {
            let verb: String = line
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if verb.starts_with(|c: char| c.is_ascii_lowercase()) {
                found.push(verb);
            }
        }
    }
    found
}

#[test]
fn the_help_lists_every_verb_the_previous_plugin_polls() {
    let home = Home::new("help");
    let help = String::from_utf8(home.query(&["--help"], FAKE_NOW)).unwrap();
    let listed = help_commands(&help);
    for verb in PANE_VERBS.iter().chain(SKILL_VERBS.iter()) {
        assert!(
            listed.iter().any(|v| v == verb),
            "{verb} is not in the Commands block: {listed:?}"
        );
    }
}

/// `tests/query_compat.shapes`: every (verb, path, JSON type) an answer had
/// before #72, over every fixture and pinned argv. Taken at 0.12.0's branch
/// base, not at v0.11.0; every shape of v0.11.0 (plugin 0.13.0's binary) is
/// among them, checked against a v0.11.0 build when the file was made.
const SHAPES: &str = "tests/query_compat.shapes";
const SHAPES_HEAD: &str = "# Every `<verb> <path> <type>` of a `cctop query` answer before #72 (taken at 0.12.0's branch base; v0.11.0's, plugin 0.13.0's binary, are all among them) (tests/query_compat.rs).\n\
# A field here stays, with its type; new ones are free. CCTOP_SHAPES_UPDATE=1 cargo test --test query_compat rewrites it, only when a field goes on purpose.\n";

/// The JSON type of a value as the shapes name it.
fn kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "bool",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

/// One line per node of an answer: `<verb> <path> <type>`, the root as `$`,
/// keys joined by dots and every array index as `*`.
fn shapes(
    verb: &str,
    path: &str,
    v: &serde_json::Value,
    out: &mut std::collections::BTreeSet<String>,
) {
    let here = if path.is_empty() { "$" } else { path };
    out.insert(format!("{verb} {here} {}", kind(v)));
    let join = |seg: &str| {
        if path.is_empty() {
            seg.to_string()
        } else {
            format!("{path}.{seg}")
        }
    };
    match v {
        serde_json::Value::Array(items) => {
            for item in items {
                shapes(verb, &join("*"), item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                shapes(verb, &join(key), item, out);
            }
        }
        _ => {}
    }
}

/// The shapes of this binary's answers, over every fixture and pinned argv.
fn all_shapes() -> std::collections::BTreeSet<String> {
    let all = std::sync::Mutex::new(std::collections::BTreeSet::new());
    std::thread::scope(|s| {
        for fixture in fixtures() {
            let all = &all;
            s.spawn(move || {
                let home = Home::new(&format!("shapes-{}", fixture.trim_end_matches(".jsonl")));
                let now = std::fs::read_to_string(
                    root()
                        .join("fixtures")
                        .join(fixture.replace(".jsonl", ".now")),
                )
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| FAKE_NOW.to_string());
                let mut mine = std::collections::BTreeSet::new();
                for (_, argv) in calls(&fixture) {
                    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
                    let v: serde_json::Value =
                        serde_json::from_slice(&home.query(&argv, &now)).unwrap();
                    shapes(argv[0], "", &v, &mut mine);
                }
                all.lock().unwrap().extend(mine);
            });
        }
    });
    all.into_inner().unwrap()
}

/// Every (verb, path, JSON type) an answer had before #72 (a superset of
/// plugin 0.13.0's binary's) is still there with the same type (`tests/query_compat.shapes`), so a reader of
/// an older release finds each field it reads; new keys are free. A field that
/// was `null` there may now hold a value. `CCTOP_SHAPES_UPDATE=1` rewrites the
/// file, only when a field is removed on purpose.
#[test]
fn old_fields_are_still_there() {
    let now = all_shapes();
    let path = root().join(SHAPES);
    if std::env::var_os("CCTOP_SHAPES_UPDATE").is_some() {
        let mut text = SHAPES_HEAD.to_string();
        for line in &now {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(&path, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let typed: std::collections::BTreeSet<&str> = now
        .iter()
        .filter_map(|l| l.rsplit_once(' ').map(|(head, _)| head))
        .collect();
    let missing: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter(|l| !now.contains(*l))
        .filter(|l| match l.rsplit_once(' ') {
            Some((head, "null")) => !typed.contains(head),
            _ => true,
        })
        .collect();
    assert!(
        missing.is_empty(),
        "a field plugin 0.13.0 reads is gone or changed type: {missing:#?}"
    );
}
