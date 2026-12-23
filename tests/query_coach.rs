//! `cctop query coach` end to end (#88): `--columns` sets the page's turns,
//! `--body coach` draws its charts, a snooze answers with the same page.

use std::process::Command;

use serde_json::Value;

fn coach(tag: &str, extra: &[&str]) -> Value {
    let home = std::env::temp_dir().join(format!("cctop-it-coach-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/session-a.jsonl");
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", "coach", "--session", fixture])
        .args(extra)
        .env("HOME", &home)
        .env_remove("CCTOP_HOME")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{why}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn slots(v: &Value) -> usize {
    v["page"]["slots"].as_array().unwrap().len()
}

/// The keys of the charts that carry a drawing.
fn drawn(v: &Value) -> Vec<String> {
    let charts = v["page"]["charts"].as_array().unwrap();
    let keys = charts.iter().filter_map(|c| c["drawn"]["key"].as_str());
    keys.map(String::from).collect()
}

#[test]
fn columns_sets_the_turns() {
    let turns = coach("turns", &[])["turn"].as_u64().unwrap() as usize;
    for columns in [30u16, 62, 100] {
        let v = coach(&format!("w{columns}"), &["--columns", &columns.to_string()]);
        let after = v["page"]["after"].is_object();
        let fits = cctop::ui::coach_page::layout(columns, after).slots;
        assert_eq!(slots(&v), turns.min(fits), "{columns}");
        // The Overview is what is open: the coach's charts are not drawn.
        assert!(drawn(&v).is_empty(), "{columns}");
    }
}

#[test]
fn body_coach_draws_its_boxes() {
    let v = coach("body", &["--columns", "62", "--body", "coach"]);
    let after = v["page"]["after"].is_object();
    let want: &[&str] = if after {
        &["coach-cost", "coach-after"]
    } else {
        &["coach-cost"]
    };
    assert_eq!(drawn(&v), want);
}

#[test]
fn a_snooze_answers_with_the_same_page_width() {
    let at = ["--columns", "40", "--body", "coach"];
    let before = coach("before", &at);
    let rule = before["nudge"]["id"]
        .as_str()
        .expect("fixture A has a nudge");
    let v = coach("snooze", &[&at[..], &["--snooze", rule]].concat());
    assert!(v["snooze"].is_string());
    assert_ne!(v["page"]["tip"]["rule"], before["page"]["tip"]["rule"]);
    assert!(!drawn(&v).is_empty() && slots(&v) <= 24, "{}", slots(&v));
}
