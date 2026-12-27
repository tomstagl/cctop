//! The pane's chart boxes as Rust computes them (#77), pinned in
//! `tests/pane/fixtures/pane-boxes.json`: for each fixture, pane width and
//! screen (the Overview page, one of its details, or the Coach page), the part
//! of the overview the pane reads (an index into `overviews`; the coach's page
//! stands in its entry under `coach`), every box `cctop_tui::pane_draw::boxes` gives
//! its charts, the hash of the native cells drawn at that box in the dark and
//! the light palette, and the
//! pictures `pane_draw::plan` picks for three cell sizes. A node test
//! (`tests/pane/pane-boxes.test.ts`) compares the boxes and plans with the
//! pane's own `pageJobs`, `pictureJobs` and `imagePlan`, and the cells with the wasm's.
//! `CCTOP_PINS_UPDATE=1 cargo test --test pane_boxes` rewrites the pin.

use std::path::{Path, PathBuf};

use cctop::overview::{build_with, ChartSpec, Options, Palette, Raster};
use cctop::pane_draw::{boxes, coach_boxes, plan, CellPx, Holds, PaneBox, Screen, BODIES};
use cctop::ui::{overview_page::page_turns, overview_view::max_turns};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const WIDTHS: [u16; 9] = [59, 62, 80, 99, 105, 122, 140, 190, 340];
const CELLS: [(u32, u32); 3] = [(16, 32), (15, 32), (12, 32)];
const PIN: &str = "tests/pane/fixtures/pane-boxes.json";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The newest timestamp of a transcript: the fixture's clock, so the pin
/// does not depend on when the test runs and a warm cache shows its countdown.
fn last_ms(path: &Path) -> i64 {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            v["timestamp"]
                .as_str()
                .and_then(cctop::metrics::cost::parse_ts_ms)
        })
        .max()
        .unwrap()
}

/// The 300-turn session of `scripts/pane-fixtures.sh` (`overview-long.json`):
/// a prompt, one Bash call and an answer per turn.
fn long_session(dir: &Path) -> PathBuf {
    let path = dir.join("session-long.jsonl");
    let mut text = String::new();
    for i in 0..300 {
        let (h, m) = (10 + i / 60, i % 60);
        let ts = |s: u32| format!("2026-01-01T{h:02}:{m:02}:{s:02}.000Z");
        let lines = [
            json!({"type": "user", "timestamp": ts(0), "promptSource": "typed", "message": {"role": "user", "content": "go"}}),
            json!({"type": "assistant", "timestamp": ts(10), "message": {"id": format!("t{i}"), "model": "claude-opus-5", "content": [{"type": "tool_use", "id": format!("t{i}"), "name": "Bash", "input": {"command": "ls"}}], "usage": {"output_tokens": 1}}}),
            json!({"type": "user", "timestamp": ts(10), "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": format!("t{i}"), "content": "x".repeat(200)}]}}),
            json!({"type": "assistant", "timestamp": ts(20), "message": {"id": format!("r{i}"), "model": "claude-opus-5", "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn", "usage": {"input_tokens": 5, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 20000 + i * 500, "output_tokens": 10}}}),
        ];
        for l in lines {
            text.push_str(&l.to_string());
            text.push('\n');
        }
    }
    std::fs::write(&path, text).unwrap();
    path
}

/// A session whose tip is to start fresh: 14 turns of ten calls, from 50k to
/// 412k of context (`scripts/coach-session.py` writes the same shape).
fn fresh_session(dir: &Path) -> PathBuf {
    let path = dir.join("session-fresh.jsonl");
    let mut text = String::new();
    for i in 0..14u64 {
        let ts = |s: u64| format!("2026-01-01T10:{:02}:{s:02}.000Z", i * 2);
        let ctx = 50_000 + 362_000 * i * i / 169;
        let mut lines = vec![
            json!({"type": "user", "timestamp": ts(0), "promptSource": "typed", "message": {"role": "user", "content": "go"}}),
        ];
        lines.extend((0..10).map(|k| json!({"type": "assistant", "timestamp": ts(40 + k), "message": {"id": format!("r{i}-{k}"), "model": "claude-opus-5", "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn", "usage": {"input_tokens": 5, "cache_creation_input_tokens": 500, "cache_read_input_tokens": ctx - 505, "output_tokens": 10}}})));
        lines.push(json!({"type": "system", "subtype": "turn_duration", "timestamp": ts(50), "durationMs": 50000}));
        for l in lines {
            text.push_str(&l.to_string());
            text.push('\n');
        }
    }
    std::fs::write(&path, text).unwrap();
    path
}

fn sha(text: &str) -> String {
    use std::fmt::Write;
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// The Overview's boxes for `screen`, what the pane reads of it, and each
/// box's cells by hash.
fn overview_of(
    state: &cctop::ui::State,
    columns: u16,
    screen: Screen,
    hashes: impl Fn(&PaneBox, &ChartSpec) -> Value,
) -> (Vec<PaneBox>, Value, Vec<Value>) {
    let o = build_with(
        state,
        &Options {
            max_turns: max_turns(columns),
            page_slots: Some(page_turns(columns)),
            chain_usd: state.chain_usd(),
            fallback_cells: false,
            palette: Palette::Dark,
        },
    );
    let b = boxes(&o, columns, screen);
    // What this screen reads: the page, or the charts behind it.
    let mut overview = serde_json::to_value(&o).unwrap();
    let all = overview["charts"].take();
    overview["charts"] = all
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            b.iter()
                .any(|b| matches!(b.holds, Holds::Chart(n) if n == *i))
        })
        .map(|(_, c)| c.clone())
        .collect();
    if screen != Screen::Page {
        overview.as_object_mut().unwrap().remove("page");
    }
    for c in overview["charts"].as_array_mut().unwrap() {
        let c = c.as_object_mut().unwrap();
        c.remove("fallback_cells");
        c.remove("bar_fallback_cells");
    }
    let drawn = b.iter().map(|x| hashes(x, x.holds.spec(&o))).collect();
    (b, overview, drawn)
}

/// The entries, the distinct overviews they name by index (a fixture with
/// fewer turns than a width keeps reads the same at every width), and the Coach
/// page's entries, each with its page.
fn entries(home: &Path) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let fixtures = [
        ("a", root().join("fixtures/session-a.jsonl")),
        ("b", root().join("fixtures/session-b.jsonl")),
        ("d", root().join("fixtures/session-d.jsonl")),
        ("w", root().join("fixtures/session-w.jsonl")),
        ("long", long_session(home)),
        ("fresh", fresh_session(home)),
    ];
    let (mut out, mut overviews) = (Vec::new(), Vec::<Value>::new());
    let mut coach = Vec::new();
    for (name, path) in fixtures {
        // One test in this binary: nothing else reads the environment meanwhile.
        std::env::set_var("CCTOP_FAKE_NOW", last_ms(&path).to_string());
        let state =
            cctop::load::state_from(&path, cctop::ui::state::SessionInfo::from_fixture(&path));
        let screens = std::iter::once(None).chain(BODIES.map(Some));
        for (columns, body) in WIDTHS
            .into_iter()
            .flat_map(|w| screens.clone().map(move |b| (w, b)))
        {
            let screen = Screen::of(body).unwrap();
            // Only the Coach page has something of its own for it.
            if name == "fresh" && screen != Screen::Coach {
                continue;
            }
            let hashes = |x: &PaneBox, spec: &ChartSpec| {
                let of = |p| sha(&Raster::of(spec, x.cols, x.rows, p).cells);
                json!({
                    "key": x.key,
                    "cols": x.cols,
                    "rows": x.rows,
                    "widest": x.widest,
                    "cells_only": x.cells_only,
                    "sha256": of(Palette::Dark),
                    "sha256_light": of(Palette::Light),
                })
            };
            let (b, overview, drawn): (_, _, Vec<Value>) = if screen == Screen::Coach {
                let engine = cctop::advisor::Engine::for_state(&state);
                let page = cctop::coach::snapshot_at(&state, &engine, Some(columns)).page;
                let b = coach_boxes(&page, columns);
                let drawn = b.iter().zip(&page.charts);
                let drawn = drawn.map(|(x, c)| hashes(x, &c.spec)).collect();
                (b, json!(page), drawn)
            } else {
                overview_of(&state, columns, screen, hashes)
            };
            let plans: serde_json::Map<String, Value> = CELLS
                .iter()
                .map(|&(w, h)| (format!("{w}x{h}"), json!(plan(&b, Some(CellPx { w, h })))))
                .collect();
            if screen == Screen::Coach {
                coach.push(json!({
                    "fixture": name,
                    "columns": columns,
                    "page": overview,
                    "boxes": drawn,
                    "plan": plans,
                }));
                continue;
            }
            let at = overviews
                .iter()
                .position(|v| *v == overview)
                .unwrap_or_else(|| {
                    overviews.push(overview);
                    overviews.len() - 1
                });
            out.push(json!({
                "fixture": name,
                "columns": columns,
                "body": body,
                "overview": at,
                "boxes": drawn,
                "plan": plans,
            }));
        }
    }
    std::env::remove_var("CCTOP_FAKE_NOW");
    (out, overviews, coach)
}

#[test]
fn pane_boxes_are_pinned() {
    let home = std::env::temp_dir().join(format!("cctop-it-boxes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("CCTOP_HOME", home.join(".cctop"));
    let (got, overviews, coach) = entries(&home);
    let _ = std::fs::remove_dir_all(&home);
    // One entry or overview a line: a change shows as the lines it moved.
    let lines = |v: &[Value]| {
        v.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(",\n")
    };
    let text = format!(
        "{{\"overviews\": [\n{}\n],\n\"entries\": [\n{}\n],\n\"coach\": [\n{}\n]}}\n",
        lines(&overviews),
        lines(&got),
        lines(&coach)
    );
    let pin = root().join(PIN);
    if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
        std::fs::write(&pin, &text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&pin).unwrap_or_default();
    assert!(
        want == text,
        "{PIN} is stale: run CCTOP_PINS_UPDATE=1 cargo test --test pane_boxes"
    );
}
