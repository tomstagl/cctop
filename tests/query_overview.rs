//! `cctop query overview` end to end: the verb prints the overview object
//! for a fixture, and `--max-turns` cuts the per-turn charts.

use std::process::Command;

fn run(extra: &[&str]) -> std::process::Output {
    let home = std::env::temp_dir().join(format!(
        "cctop-it-overview-{}-{}",
        std::process::id(),
        extra.join("_")
    ));
    std::fs::create_dir_all(&home).unwrap();
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/session-b.jsonl");
    let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
        .args(["query", "overview", "--session", fixture])
        .args(extra)
        .env("HOME", &home)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    out
}

fn overview(extra: &[&str]) -> serde_json::Value {
    let out = run(extra);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn query_overview_rejects_zero_turns() {
    let out = run(&["--max-turns", "0"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("max-turns"));
}

#[test]
fn query_overview_prints_the_five_charts() {
    let v = overview(&[]);
    let ids: Vec<&str> = v["charts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["context", "spend", "cost_per_turn", "cache", "tool_calls"]
    );
    assert!(v["charts"][2]["label"].is_null());
    let v = overview(&["--max-turns", "2"]);
    assert_eq!(v["charts"][4]["label"], "last 2 turns");
    assert_eq!(
        v["charts"][3]["spec"]["series"][0]["points"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

/// A session continued from a parent that is still being written: the second
/// overview within a minute takes the parent's cost from the cache.
#[test]
fn a_growing_parent_is_not_read_again_within_a_minute() {
    const PARENT: &str = "0b6f1c52-7a7e-4c1e-9a55-3d7f0a1b2c3d";
    const CHILD: &str = "5d2e8f10-1c3b-4a6d-8e7f-9a0b1c2d3e4f";
    let home = std::env::temp_dir().join(format!("cctop-it-parent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join(".claude/projects/-work");
    std::fs::create_dir_all(&project).unwrap();
    let response = |session: &str, n: u32| {
        format!(
            r#"{{"type":"assistant","sessionId":"{session}","timestamp":"2026-01-01T00:00:0{n}Z","message":{{"id":"m{n}","model":"claude-opus-5","content":[],"usage":{{"input_tokens":1000000}}}}}}"#
        ) + "\n"
    };
    let parent = project.join(format!("{PARENT}.jsonl"));
    std::fs::write(&parent, response(PARENT, 1)).unwrap();
    let child = project.join(format!("{CHILD}.jsonl"));
    let derived = format!(
        r#"{{"type":"derived-from","sessionId":"{CHILD}","sessions":[{{"type":"claude_code_session","id":"{PARENT}","via":"clear"}}]}}"#
    );
    std::fs::write(&child, derived + "\n" + &response(CHILD, 3)).unwrap();
    let overview = || -> serde_json::Value {
        let out = Command::new(env!("CARGO_BIN_EXE_cctop"))
            .args(["query", "overview", "--session", child.to_str().unwrap()])
            .env("HOME", &home)
            .env_remove("CCTOP_HOME")
            .env_remove("CCTOP_FAKE_NOW")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let first = overview();
    let cache = home.join(".cctop/lineage-cache.json");
    let read = std::fs::read_to_string(&cache).expect("the parent was read");
    let grown = std::fs::read_to_string(&parent).unwrap() + &response(PARENT, 2);
    std::fs::write(&parent, grown).unwrap();
    assert_eq!(overview(), first);
    assert_eq!(
        std::fs::read_to_string(&cache).unwrap(),
        read,
        "not read again"
    );
    // A minute later it is.
    let mut old: serde_json::Value = serde_json::from_str(&read).unwrap();
    for e in old["entries"].as_object_mut().unwrap().values_mut() {
        e["read_at_ms"] = (e["read_at_ms"].as_i64().unwrap() - 60_000).into();
    }
    std::fs::write(&cache, old.to_string()).unwrap();
    assert_ne!(overview(), first);
    let _ = std::fs::remove_dir_all(&home);
}
