//! Every page with double-width names (#111). A session is read twice: once
//! with its names in full-width letters (two cells each), once with each of
//! those letters written twice. The two take the same cells, so every figure
//! must stand in the same place. The pane draws the first one's pages and
//! must give the same rows (tests/pane/wide.test.ts reads the fixture this
//! test writes under `CCTOP_PINS_UPDATE=1`).

use std::path::Path;

use ratatui::text::Line;
use serde_json::{json, Value};

use crate::cells::Cells;
use crate::theme::{Caps, Theme};
use crate::transcript::Line as TLine;
use crate::ui::state::{SessionInfo, State};
use crate::ui::{advisor_page, agents_page, events_page, files_page, tools_page};

const WIDTHS: [u16; 6] = [46, 50, 62, 80, 105, 190];
const PIN: &str = "tests/pane/fixtures/wide-rows.json";

/// The full-width form of a small letter.
fn full(c: char) -> char {
    char::from_u32(c as u32 - 'a' as u32 + 'ａ' as u32).unwrap()
}

fn wide(name: &str) -> String {
    let of = |c: char| if c.is_ascii_lowercase() { full(c) } else { c };
    name.chars().map(of).collect()
}

/// The same cells without a double-width character.
fn twin(text: &str) -> String {
    let small = |c: char| ('a'..='z').find(|s| full(*s) == c);
    text.chars()
        .flat_map(|c| match small(c) {
            Some(s) => [Some(s), Some(s)],
            None => [Some(c), None],
        })
        .flatten()
        .collect()
}

/// The file names and MCP tool names of a line, written by `f`.
fn renamed(v: &mut Value, f: &dyn Fn(&str) -> String) {
    let file = |path: &str| -> String {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
        let dot = if end.is_empty() { "" } else { "." };
        let slash = if dir.is_empty() { "" } else { "/" };
        format!("{dir}{slash}{}{dot}{end}", f(stem))
    };
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| renamed(x, f)),
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                match x.as_str() {
                    Some(s) if ["file_path", "filePath", "path"].contains(&k.as_str()) => {
                        *x = file(s).into();
                    }
                    Some(s) if k == "name" && s.starts_with("mcp__") => {
                        let (server, tool) = s.rsplit_once("__").unwrap();
                        *x = format!("{server}__{}", f(tool)).into();
                    }
                    Some(_) => {}
                    None => renamed(x, f),
                }
            }
        }
        _ => {}
    }
}

/// Fixture B with its names written by `f`, and a few helpers beside it.
fn state(f: &dyn Fn(&str) -> String) -> State {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("fixtures/session-b.jsonl")).unwrap();
    let mut s = State::new(crate::metrics::Pricing::bundled());
    s.session = SessionInfo::from_fixture(Path::new("session-wide.jsonl"));
    for line in text.lines() {
        let mut v: Value = serde_json::from_str(line).unwrap();
        renamed(&mut v, f);
        s.apply(&TLine::parse(&v.to_string()).unwrap());
    }
    s.clock_override = true;
    s.set_clock(s.last_line_at_ms.unwrap() + 30_000);
    s
}

fn helpers(f: &dyn Fn(&str) -> String) -> State {
    use crate::agents_page::tests_support::{helper, session};
    session(14, |s, t| match t {
        2 => helper(s, 2, &f("map the tests"), "done", 40, 0.2),
        5 => helper(s, 5, &f("review the long diff again"), "failed", 90, 1.4),
        9 => helper(s, 9, &f("docs"), "running", 60, 0.3),
        _ => {}
    })
}

/// Large reads of files, one of them in a long name.
fn reads(f: &dyn Fn(&str) -> String) -> State {
    use crate::files_page::tests_support::{session, touch};
    session(14, |s, t| {
        let path = |name: &str| format!("src/{}.rs", f(name));
        touch(s, t, "Read", &path("part"), 6_000);
        match t {
            4 => touch(s, t, "Read", &path("metrics"), 14_000),
            9 => touch(s, t, "Read", &path("a long name of a state file"), 22_000),
            12 => touch(s, t, "Edit", &path("metrics"), 300),
            _ => {}
        }
    })
}

/// Edits that failed: one is still open, one worked later.
fn failures(f: &dyn Fn(&str) -> String) -> State {
    use crate::advisor::rules::witness::call;
    use crate::files_page::tests_support::{at, session};
    session(14, |s, t| {
        let edit = |s: &mut State, name: &str, is_error: bool| {
            let input = json!({"file_path": format!("/p/src/{}.rs", f(name))}).to_string();
            let (said, extra) = match is_error {
                true => ("String to replace not found", r#","is_error":true"#),
                false => ("ok", ""),
            };
            call(
                s,
                &format!("e{t}{name}"),
                &at(t, 40),
                "Edit",
                &input,
                said,
                extra,
            );
        };
        match t {
            3 => edit(s, "metrics", true),
            6 => edit(s, "metrics", false),
            10 => edit(s, "state of a long name", true),
            _ => {}
        }
    })
}

fn texts(lines: Vec<Line>) -> Vec<String> {
    let text = |l: &Line| -> String { l.spans.iter().map(|s| s.content.as_ref()).collect() };
    let mut rows: Vec<String> = lines
        .iter()
        .map(|l| text(l).trim_end().to_string())
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// Every page of the session: its name, what it is drawn from, its rows at each width.
type Pages = Vec<(&'static str, Value, Vec<(u16, Vec<String>)>)>;

fn pages(f: &dyn Fn(&str) -> String) -> Pages {
    let t = Theme::bundled("default-dark")
        .unwrap()
        .for_caps(Caps::full());
    let at = |rows: &dyn Fn(u16) -> Vec<Line<'static>>| -> Vec<(u16, Vec<String>)> {
        WIDTHS.map(|w| (w, texts(rows(w)))).to_vec()
    };
    let s = state(f);
    let read = reads(f);
    use crate::advisor_page::tests_support::{page_with, tip_of};
    let files = crate::files_page::page(&s);
    let tools = crate::tools_page::page(&read);
    let events = crate::events_page::page(&failures(f));
    let agents = crate::agents_page::page(&helpers(f));
    let advisor = page_with(&read, &[tip_of("A04", &read)], &[]);
    vec![
        (
            "files",
            json!(files),
            at(&|w| files_page::page_rows(&t, &files, w)),
        ),
        (
            "tools",
            json!(tools),
            at(&|w| tools_page::page_rows(&t, &tools, w)),
        ),
        (
            "events",
            json!(events),
            at(&|w| events_page::page_rows(&t, &events, w)),
        ),
        (
            "agents",
            json!(agents),
            at(&|w| agents_page::page_rows(&t, &agents, w)),
        ),
        (
            "advisor",
            json!(advisor),
            at(&|w| advisor_page::page_rows(&t, &advisor, w)),
        ),
    ]
}

#[test]
fn double_width_names_leave_every_figure_in_its_cell() {
    let (got, want) = (pages(&wide), pages(&|n| twin(&wide(n))));
    for ((name, _, rows), (_, _, plain)) in got.iter().zip(&want) {
        let mut here = 0;
        for ((w, rows), (_, plain)) in rows.iter().zip(plain) {
            assert_eq!(
                rows.len(),
                plain.len(),
                "{name} at {w}\n{rows:#?}\n{plain:#?}"
            );
            let mut was_cut = false;
            for (a, b) in rows.iter().zip(plain) {
                here += usize::from(twin(a) != *a);
                assert!(a.cells() < *w as usize, "{name} at {w}: {a}");
                // A cut may leave the cell half a character would take, and
                // the sentence wrap one word earlier.
                let is_cut = a.contains('…') || b.contains('…');
                let is_after = std::mem::replace(&mut was_cut, is_cut);
                if is_cut || is_after {
                    continue;
                }
                assert_eq!(&twin(a), b, "{name} at {w}");
            }
        }
        // The advisor's page names no file.
        assert_eq!(here == 0, *name == "advisor", "{name}: {here}");
    }
}

#[test]
fn the_pane_reads_the_rows_with_double_width_names() {
    let mut out = serde_json::Map::new();
    for (name, page, rows) in pages(&wide) {
        let rows: serde_json::Map<String, Value> = rows
            .into_iter()
            .map(|(w, r)| (w.to_string(), json!(r)))
            .collect();
        out.insert(name.into(), json!({"page": page, "rows": rows}));
    }
    let got = format!("{}\n", serde_json::to_string_pretty(&out).unwrap());
    let pin = Path::new(env!("CARGO_MANIFEST_DIR")).join(PIN);
    if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
        std::fs::write(&pin, &got).unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(&pin).unwrap_or_default() == got,
        "wide-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test --lib ui::wide"
    );
}
