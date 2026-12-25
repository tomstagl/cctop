//! `cctop query round` end to end: what each verb answers in a round is what
//! it prints on its own, for every fixture, and one load serves them all.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const VERBS: [&str; 19] = [
    "summary",
    "ledger",
    "dashboard",
    "overview",
    "coach",
    "tools-page",
    "tools",
    "files",
    "files-page",
    "agents-page",
    "agents",
    "advisor-page",
    "advice",
    "events-page",
    "events",
    "prefix",
    "sources",
    "lineage",
    "baseline",
];

struct Home(PathBuf);

impl Home {
    fn new(tag: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("cctop-it-round-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    fn query(&self, args: &[&str], session: &Path) -> Output {
        let now = std::fs::read_to_string(session.with_extension("now")).ok();
        let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
        c.arg("query")
            .args(args)
            .arg("--session")
            .arg(session)
            .env("HOME", &self.0)
            .env_remove("CCTOP_HOME")
            .env_remove("CCTOP_FAKE_NOW");
        if let Some(now) = now {
            c.env("CCTOP_FAKE_NOW", now.trim());
        }
        c.output().unwrap()
    }

    fn json(&self, args: &[&str], session: &Path) -> Value {
        let out = self.query(args, session);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    all.sort();
    assert!(all.len() >= 10, "{all:?}");
    all
}

#[test]
fn a_round_answers_what_each_verb_prints_for_every_fixture() {
    std::thread::scope(|s| {
        for fixture in fixtures() {
            s.spawn(move || {
                let name = fixture.file_stem().unwrap().to_string_lossy().into_owned();
                let home = Home::new(&name);
                let round = home.json(&["round", "--verbs", &VERBS.join(",")], &fixture);
                assert_eq!(round["schema"], 1);
                assert_eq!(round["errors"], serde_json::json!({}), "{name}");
                assert_eq!(round["answers"].as_object().unwrap().len(), VERBS.len());
                for verb in VERBS {
                    assert_eq!(
                        round["answers"][verb],
                        home.json(&[verb], &fixture),
                        "{name} {verb}"
                    );
                }
            });
        }
    });
}

#[test]
fn max_turns_reaches_the_overview_and_only_the_asked_verbs_answer() {
    let home = Home::new("turns");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let round = home.json(
        &["round", "--verbs", "overview,tools", "--max-turns", "2"],
        &b,
    );
    assert_eq!(
        round["answers"]["overview"],
        home.json(&["overview", "--max-turns", "2"], &b)
    );
    let mut asked: Vec<&String> = round["answers"].as_object().unwrap().keys().collect();
    asked.sort();
    assert_eq!(asked, ["overview", "tools"]);
}

/// A point in time: `--lines` reaches each verb on its own as it does a
/// round. Fixture B names the session it continued in on line 798 of 799.
#[test]
fn a_cut_answers_the_same_for_each_verb_and_a_round() {
    let home = Home::new("cut");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let lineage_at = |n: &str| {
        let round = home.json(&["round", "--verbs", &VERBS.join(","), "--lines", n], &b);
        assert_eq!(round["errors"], serde_json::json!({}), "{n}");
        for verb in VERBS {
            assert_eq!(
                round["answers"][verb],
                home.json(&[verb, "--lines", n], &b),
                "{verb} at {n} lines"
            );
        }
        round["answers"]["lineage"].clone()
    };
    let whole = home.json(&["lineage"], &b);
    assert_eq!(whole["descendants"].as_array().unwrap().len(), 1);

    let early = lineage_at("100");
    assert_eq!(early["descendants"], serde_json::json!([]));
    assert_eq!(early["missing"], 0);
    let usd = |v: &Value| v["chain_cost_usd"].as_f64().unwrap();
    assert!(0.0 < usd(&early) && usd(&early) < usd(&whole) / 2.0);

    // One line before the link, and with it.
    assert_eq!(lineage_at("797")["descendants"], serde_json::json!([]));
    assert_eq!(lineage_at("798")["descendants"], whole["descendants"]);
}

#[test]
fn a_verb_this_version_lacks_reports_its_error_and_the_others_answer() {
    let home = Home::new("unknown");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let round = home.json(&["round", "--verbs", "later,files"], &b);
    assert!(round["errors"]["later"]
        .as_str()
        .unwrap()
        .contains("no such verb"));
    assert_eq!(round["answers"]["files"], home.json(&["files"], &b));
}

/// CPU seconds of three runs, children included, as the shell counts them.
fn cpu(home: &Home, args: &[&str], session: &Path) -> f64 {
    let script = r#"for i in 1 2 3; do "$@" >/dev/null || exit 1; done; times"#;
    let out = Command::new("bash")
        .args(["-c", script, "bash", env!("CARGO_BIN_EXE_cctop"), "query"])
        .args(args)
        .arg("--session")
        .arg(session)
        .env("HOME", &home.0)
        .env("LC_ALL", "C")
        .env_remove("CCTOP_HOME")
        .env_remove("CCTOP_FAKE_NOW")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    // The second line: user and system time of the children, `0m1.234s`.
    let times = text.lines().nth(1).unwrap().split_whitespace();
    times
        .map(|t| {
            let (m, s) = t.trim_end_matches('s').split_once('m').unwrap();
            m.parse::<f64>().unwrap() * 60.0 + s.parse::<f64>().unwrap()
        })
        .sum()
}

#[test]
fn a_round_of_the_panes_verbs_costs_at_most_two_single_verbs() {
    let home = Home::new("cost");
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
    let pane = "summary,dashboard,overview,coach,tools,files,agents,advice,events";
    let one = cpu(&home, &["summary"], &b);
    let round = cpu(&home, &["round", "--verbs", pane], &b);
    println!("one verb {one:.2} s, a round {round:.2} s (three runs each)");
    assert!(
        round <= 2.0 * one,
        "one verb {one:.2} s, a round {round:.2} s"
    );
}
