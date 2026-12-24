//! Answers that change only when data changes or a clock step is due (#72).
//!
//! Every verb of `cctop query round`, for every fixture at moments that are
//! idle, busy, waiting, on a warm 5-minute cache and a cold one, is asked at
//! two clocks 10 s apart: once inside a minute of the shown clock (whose
//! minutes count from the latest change, `summary.clock.from_ms`), once
//! across one.
//! A difference is allowed only in a field `cctop::clock::FIELDS` names, and
//! inside a minute only in one that moves with the shown clock or the cache
//! countdown. Every chart spec holds between the steps.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use cctop::clock::{self, Step};
use serde_json::Value;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// A temporary HOME for one call, removed when dropped: nothing of the
/// person's account is read, nothing is written to it, and no call sees the
/// coach state an earlier one left.
struct Home(PathBuf);

impl Home {
    fn new() -> Home {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cctop-it-clock-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One point in a fixture: its first `lines` lines (all with `None`) read at
/// `base`, the moment's own time.
#[derive(Debug, Clone)]
struct Moment {
    name: String,
    fixture: String,
    lines: Option<usize>,
    base: i64,
    /// When the 5-hour limit resets, for a session whose status line has
    /// limits (#109).
    resets: Option<i64>,
}

impl Moment {
    /// What the shim would have kept in `home`: a rise over the four minutes
    /// up to `base` that would reach 100 % 10 minutes after the reset, too
    /// late for a tip: a tip that goes is an event, as in [`crossed_expiry`].
    fn write_limits(&self, home: &Path) {
        let Some(resets) = self.resets else {
            return;
        };
        let pct = |at: i64| 100.0 - (resets + 600_000 - at) as f64 / 60_000.0;
        let series: Vec<(i64, f64)> = (0..3)
            .map(|i| self.base - (2 - i) * 120_000)
            .map(|at| (at, pct(at)))
            .collect();
        // A session given by its path has no id.
        let status = home.join(".cctop/status/.json");
        std::fs::create_dir_all(status.parent().unwrap()).unwrap();
        let text = serde_json::to_string(&series).unwrap();
        std::fs::write(cctop::status::series_path(&status), text).unwrap();
        let payload = serde_json::json!({"session_id": "", "rate_limits": {
            "five_hour": {"used_percentage": pct(self.base), "resets_at": resets / 1000},
            "seven_day": {"used_percentage": 20, "resets_at": self.base / 1000 + 4 * 86_400}}});
        std::fs::write(&status, payload.to_string()).unwrap();
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(self.base as u64);
        let f = std::fs::File::options().write(true).open(&status).unwrap();
        f.set_modified(at).unwrap();
    }
}

/// The newest timestamp among a fixture's first `lines` lines.
fn line_ms(fixture: &str, lines: Option<usize>) -> i64 {
    let text = std::fs::read_to_string(root().join(fixture)).unwrap();
    text.lines()
        .take(lines.unwrap_or(usize::MAX))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            v["timestamp"]
                .as_str()
                .and_then(cctop::metrics::cost::parse_ts_ms)
        })
        .max()
        .unwrap()
}

const PACED: &str = "B 738 +240s (the 5-hour limit resets)";

fn moments() -> Vec<Moment> {
    let mut fixtures: Vec<String> = std::fs::read_dir(root().join("fixtures"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    fixtures.sort();
    assert!(fixtures.len() >= 10, "{fixtures:?}");
    let at = |name: String, fixture: &str, lines: Option<usize>, plus_s: i64| Moment {
        name,
        fixture: format!("fixtures/{fixture}"),
        lines,
        base: line_ms(&format!("fixtures/{fixture}"), lines) + plus_s * 1000,
        resets: None,
    };
    let mut out: Vec<Moment> = fixtures
        .iter()
        .map(|f| at(format!("{f} +240s"), f, None, 240))
        .collect();
    let b = "session-b.jsonl";
    out.push(at("B 214 +20s (a turn runs)".into(), b, Some(214), 20));
    out.push(at("B 738 +240s (idle)".into(), b, Some(738), 240));
    out.push(at("B 788 +240s (waiting)".into(), b, Some(788), 240));
    let r = "session-r.jsonl";
    out.push(at("R +30s (5m cache warm)".into(), r, None, 30));
    out.push(at("R +400s (5m cache cold)".into(), r, None, 400));
    let now: i64 = std::fs::read_to_string(root().join("fixtures/session-w-live.now"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    out.push(Moment {
        name: "W-live at its .now (a turn runs)".into(),
        fixture: "fixtures/session-w-live.jsonl".into(),
        lines: None,
        base: now,
        resets: None,
    });
    // The limit resets between the clocks of the pair across a
    // minute ([`clocks`]).
    let mut paced = at(PACED.into(), b, Some(738), 240);
    let minute = clock::stepped(paced.base, from_ms(&paced), clock::MINUTE_MS);
    paced.resets = Some(minute + 118_000);
    out.push(paced);
    out
}

/// `cctop query round` over every verb at `clock`, as bytes.
fn round(m: &Moment, clock: i64) -> Vec<u8> {
    // Every verb `cctop query` answers: a new one is compared from the start.
    round_of(m, clock, &cctop::query::VERBS.join(","))
}

/// `cctop query round` over `verbs` at `clock`, as bytes.
fn round_of(m: &Moment, clock: i64, verbs: &str) -> Vec<u8> {
    let home = Home::new();
    m.write_limits(&home.0);
    let mut c = Command::new(env!("CARGO_BIN_EXE_cctop"));
    c.current_dir(root())
        .args(["query", "round", "--verbs", verbs, "--session", &m.fixture])
        .env("HOME", &home.0)
        .env_remove("CCTOP_HOME")
        .env("CCTOP_FAKE_NOW", clock.to_string());
    if let Some(n) = m.lines {
        c.args(["--lines", &n.to_string()]);
    }
    let out = c.output().unwrap();
    assert!(
        out.status.success(),
        "{}: {}",
        m.name,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// The moment the shown clock's steps count from at `m`'s own time.
fn from_ms(m: &Moment) -> Option<i64> {
    let v: Value = serde_json::from_slice(&round_of(m, m.base, "summary")).unwrap();
    v["answers"]["summary"]["clock"]["from_ms"].as_i64()
}

/// The two clocks of a pair: `inside` a minute of the shown clock (a whole
/// minute from `from` plus 20 s and 10 s later) or `across` one (plus 55 s
/// and 10 s later), a minute or two after `base`.
fn clocks(base: i64, from: Option<i64>, across: bool) -> (i64, i64) {
    let start =
        clock::stepped(base, from, clock::MINUTE_MS) + if across { 115_000 } else { 80_000 };
    (start, start + 10_000)
}

/// One moment asked at both clocks of a pair.
struct Pair {
    moment: Moment,
    clocks: (i64, i64),
    bytes: (Vec<u8>, Vec<u8>),
    json: (Value, Value),
}

fn pairs(across: bool) -> Vec<Pair> {
    let all = moments();
    let mut out = Vec::new();
    // At most four processes at once.
    for chunk in all.chunks(2) {
        let done: Vec<Pair> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|m| {
                    s.spawn(move || {
                        let (c1, c2) = clocks(m.base, from_ms(m), across);
                        let (b1, b2) = std::thread::scope(|s| {
                            let one = s.spawn(|| round(m, c1));
                            let two = s.spawn(|| round(m, c2));
                            (one.join().unwrap(), two.join().unwrap())
                        });
                        let json = (
                            serde_json::from_slice(&b1).unwrap(),
                            serde_json::from_slice(&b2).unwrap(),
                        );
                        Pair {
                            moment: m.clone(),
                            clocks: (c1, c2),
                            bytes: (b1, b2),
                            json,
                        }
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        out.extend(done);
    }
    out
}

/// The pairs inside a minute and across one, each asked once for both
/// tests: one set at a time, so at most four processes run.
fn inside() -> &'static [Pair] {
    static PAIRS: OnceLock<Vec<Pair>> = OnceLock::new();
    PAIRS.get_or_init(|| pairs(false))
}

fn across() -> &'static [Pair] {
    static PAIRS: OnceLock<Vec<Pair>> = OnceLock::new();
    PAIRS.get_or_init(|| pairs(true))
}

/// Every leaf of `v` by path (see `cctop::clock::Field`): an array element
/// that is an object with a string `id` is named by its id when the ids of
/// the array are unique, any other by its index. Empty containers are leaves.
fn flatten(path: &str, v: &Value, out: &mut BTreeMap<String, Value>) {
    let join = |seg: &str| {
        if path.is_empty() {
            seg.to_string()
        } else {
            format!("{path}.{seg}")
        }
    };
    match v {
        Value::Array(items) if !items.is_empty() => {
            let ids: Vec<Option<&str>> = items.iter().map(|i| i["id"].as_str()).collect();
            let mut unique: Vec<&str> = ids.iter().flatten().copied().collect();
            unique.sort_unstable();
            unique.dedup();
            let by_id = ids.iter().all(Option::is_some) && unique.len() == ids.len();
            for (n, item) in items.iter().enumerate() {
                let seg = if by_id {
                    ids[n].unwrap().to_string()
                } else {
                    n.to_string()
                };
                flatten(&join(&seg), item, out);
            }
        }
        Value::Object(map) if !map.is_empty() => {
            for (k, item) in map {
                flatten(&join(k), item, out);
            }
        }
        _ => {
            out.insert(path.to_string(), v.clone());
        }
    }
}

/// `(verb, path, one, two)` for every path whose value differs between two
/// rounds or exists in one only.
fn diff(one: &Value, two: &Value) -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    let verbs: std::collections::BTreeSet<&String> = one["answers"]
        .as_object()
        .unwrap()
        .keys()
        .chain(two["answers"].as_object().unwrap().keys())
        .collect();
    for verb in verbs {
        let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
        flatten("", &one["answers"][verb], &mut a);
        flatten("", &two["answers"][verb], &mut b);
        let paths: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        for p in paths {
            if a.get(p) != b.get(p) {
                let show = |v: Option<&Value>| {
                    let s = v.map_or("(absent)".to_string(), Value::to_string);
                    s.chars().take(120).collect::<String>()
                };
                out.push((verb.clone(), p.clone(), show(a.get(p)), show(b.get(p))));
            }
        }
    }
    out
}

/// The prompt cache expired between the two clocks: its countdown's last
/// step, after which the coach's rules and every cold-cache figure change
/// (a clock event, but not one a list of fields can name).
fn crossed_expiry(p: &Pair) -> bool {
    let warm = |v: &Value| v["answers"]["summary"]["cache"]["warm"]["value"].clone();
    warm(&p.json.0) != warm(&p.json.1)
}

fn step_of(v: &Value) -> Option<i64> {
    v["answers"]["summary"]["clock"]["step_ms"].as_i64()
}

fn report(bad: &[(String, String, String, String, String)]) -> String {
    bad.iter()
        .map(|(m, verb, p, a, b)| format!("{m}: {verb} {p}\n    {a}\n    {b}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn answers_differ_only_in_clock_fields() {
    let inside = inside();
    // The fields first, so a failure names everything that moved.
    let mut bad = Vec::new();
    for p in inside {
        let m = &p.moment.name;
        assert!(
            p.json.0["errors"].as_object().is_none_or(|e| e.is_empty()),
            "{m}: {}",
            p.json.0["errors"]
        );
        if crossed_expiry(p) {
            eprintln!("{m}: the cache expired between the clocks; not compared");
            continue;
        }
        for (verb, path, a, b) in diff(&p.json.0, &p.json.1) {
            let ok = clock::field(&verb, &path)
                .is_some_and(|f| matches!(f.step, Step::Clock | Step::Countdown));
            if !ok {
                bad.push((m.clone(), verb, path, a, b));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "inside a minute, these fields moved and are not Clock or Countdown fields of src/clock.rs FIELDS:\n{}",
        report(&bad)
    );
    // Idle: nothing moves within a minute.
    let mut steps: BTreeMap<i64, usize> = BTreeMap::new();
    for p in inside {
        let m = &p.moment.name;
        let step = step_of(&p.json.0).unwrap_or_else(|| panic!("{m}: no clock.step_ms"));
        *steps.entry(step).or_default() += 1;
        for (json, at) in [(&p.json.0, p.clocks.0), (&p.json.1, p.clocks.1)] {
            let shown = json["answers"]["summary"]["clock"]["now_ms"]
                .as_i64()
                .unwrap();
            let step = step_of(json).unwrap();
            let from = json["answers"]["summary"]["clock"]["from_ms"].as_i64();
            assert!(
                from.is_none_or(|f| f <= at),
                "{m}: from {from:?} after {at}"
            );
            assert_eq!(
                shown,
                clock::stepped(at, from, step),
                "{m}: the shown clock at {at}"
            );
        }
        if step_of(&p.json.0) == Some(60_000) && step_of(&p.json.1) == Some(60_000) {
            assert!(
                p.bytes.0 == p.bytes.1,
                "{m}: idle within a minute, but the answers differ"
            );
        }
    }
    assert!(steps.get(&60_000).copied().unwrap_or(0) >= 3, "{steps:?}");
    assert!(steps.get(&5_000).copied().unwrap_or(0) >= 1, "{steps:?}");
    assert!(steps.get(&1_000).copied().unwrap_or(0) >= 1, "{steps:?}");
    let mut bad = Vec::new();
    let mut expired = 0;
    for p in across() {
        if crossed_expiry(p) {
            eprintln!(
                "{}: the cache expired between the clocks; not compared",
                p.moment.name
            );
            expired += 1;
            continue;
        }
        for (verb, path, a, b) in diff(&p.json.0, &p.json.1) {
            if clock::field(&verb, &path).is_none() {
                bad.push((p.moment.name.clone(), verb, path, a, b));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "across a minute, these fields moved and are not in src/clock.rs FIELDS:\n{}",
        report(&bad)
    );
    // The projection was there and went, so its fields were compared.
    let paced = across().iter().find(|p| p.moment.name == PACED).unwrap();
    let runs_out = |v: &Value| v["answers"]["summary"]["limits"]["exhaustion_ms"]["value"].as_i64();
    assert!(runs_out(&paced.json.0).is_some());
    assert_eq!(runs_out(&paced.json.1), None);
    // An expiry skips a pair only where the cache really ran out.
    assert!(expired <= 2, "{expired} pairs crossed an expiry");
}

fn ceil_div(a: i64, b: i64) -> i64 {
    (a + b - 1).div_euclid(b)
}

#[test]
fn chart_specs_hold_between_steps() {
    let mut held_bars = 0;
    for p in inside() {
        let m = &p.moment.name;
        let (one, two) = (&p.json.0["answers"], &p.json.1["answers"]);
        let charts = |a: &Value| a["overview"]["charts"].as_array().cloned().unwrap();
        let (c1, c2) = (charts(one), charts(two));
        assert_eq!(c1.len(), c2.len(), "{m}");
        for (a, b) in c1.iter().zip(&c2) {
            let id = a["id"].as_str().unwrap();
            for key in ["spec", "fallback_cells"] {
                assert_eq!(
                    a[key].to_string(),
                    b[key].to_string(),
                    "{m}: chart {id} {key} moved within a minute"
                );
            }
            if a["bar"].is_null() && b["bar"].is_null() {
                continue;
            }
            let ttl = match one["summary"]["cache"]["ttl"]["value"].as_str() {
                Some("1h") => 3_600_000,
                _ => 300_000,
            };
            let s = clock::countdown_step_ms(ttl);
            for c in [a, b] {
                if let Some(x) = c["bar"]["series"][0]["points"][0]["x"].as_f64() {
                    assert_eq!(x % s as f64, 0.0, "{m}: chart {id} bar at {x}");
                }
            }
            let left = |ans: &Value| {
                let exp = ans["summary"]["cache"]["expires_at_ms"].as_i64().unwrap();
                let now = ans["summary"]["clock"]["now_ms"].as_i64().unwrap();
                ceil_div(exp - now, s)
            };
            if left(one) == left(two) {
                for key in ["bar", "bar_fallback_cells"] {
                    assert_eq!(
                        a[key].to_string(),
                        b[key].to_string(),
                        "{m}: chart {id} {key} moved within a countdown step"
                    );
                }
                held_bars += 1;
            }
        }
    }
    assert!(
        held_bars > 0,
        "no moment had a bar that held: the check proves nothing"
    );
    let moved = across().iter().any(|p| {
        let spend = |v: &Value| {
            v["answers"]["overview"]["charts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "spend")
                .map(|c| c["spec"].to_string())
        };
        spend(&p.json.0) != spend(&p.json.1)
    });
    assert!(
        moved,
        "the spend chart moved across no minute: the check proves nothing"
    );
}

/// The seconds figures in a text: `0:12`, `8s`, `45 seconds` (a
/// duration's `1.4s` too: data that never moves with the clock).
fn seconds_in(text: &str) -> Vec<String> {
    let re = regex::Regex::new(r"(^|[^\d.:])(\d+:\d\d|\d+s|\d+ seconds?)\b").unwrap();
    re.captures_iter(text).map(|c| c[2].to_string()).collect()
}

/// While the clock moves by the minute, ages and countdowns print whole
/// minutes (#72: "minutes while idle"): across a minute, a text may move,
/// but never a seconds figure in it, which would stand still for a minute
/// and then jump.
#[test]
fn ages_print_whole_minutes_while_the_clock_moves_by_the_minute() {
    let mut bad = Vec::new();
    let mut seen = 0;
    for p in across() {
        let m = &p.moment.name;
        if step_of(&p.json.0) != Some(60_000) || step_of(&p.json.1) != Some(60_000) {
            continue;
        }
        if crossed_expiry(p) {
            continue;
        }
        seen += 1;
        for (verb, path, a, b) in diff(&p.json.0, &p.json.1) {
            // The events body's time of day (`10:22`) moves by the minute.
            if verb == "dashboard" && clock::matches("bodies.events.rows.*.1.text", &path) {
                continue;
            }
            if seconds_in(&a) != seconds_in(&b) {
                bad.push((m.clone(), verb, path, a, b));
            }
        }
    }
    assert!(seen >= 3, "only {seen} moments moved by the minute");
    assert!(
        bad.is_empty(),
        "idle, these texts print seconds that move with the clock:\n{}",
        report(&bad)
    );
}
