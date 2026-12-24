//! The Tools page (#89): what the tools added to the context in each turn,
//! the three largest results with their turn and size, what to do about them
//! next time, and what is still broken. Words are finished here, geometry is
//! the surfaces' (`src/ui/tools_page.rs`, `plugin/hooks/views/tools-page.tsx`).
//! Tool names, command shapes, paths and counts only: no result, no argument
//! of a command and no prompt is in it.

use std::collections::HashMap;

use serde::Serialize;

use crate::advisor::rules::outcome::{
    error_words, sentence, test_name, DENIED_PROMPT, RUN_TESTS_PROMPT,
};
use crate::advisor::rules::token::{SMALL_OUTPUT_PROMPT, SUMMARY};
use crate::coach_page::{Press, TipButton};
use crate::failures::{self, Shape};
use crate::files_page::{self, thousands, BIG_READ};
use crate::phase::{is_doc_path, BashClass};
use crate::tools::Call;
use crate::transcript::DenialKind;
use crate::ui::files_page::name as shortened;
use crate::ui::State;

/// The most results with a line of their own.
const LARGE: usize = 3;
/// The most characters of a file's name in a prompt.
const PROMPT_NAME: usize = 60;
/// The most characters of a file's name in the line of what is broken.
const BROKEN_NAME: usize = 24;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ToolsPage {
    /// All there is to say before the first tool call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<&'static str>,
    pub headline: String,
    /// Over the chart; without one there is no chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<Caption>,
    /// Tokens the tools added, turn 1 first.
    pub turns: Vec<u64>,
    /// The largest results, by turn.
    pub large: Vec<Large>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advice: Option<Advised>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broken: Option<Broken>,
    /// The line that opens the table of every tool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
}

/// Long and short.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Caption {
    pub all: [&'static str; 2],
    /// Where the first bar is the average of turns 1 to `{n}`.
    pub folded: [&'static str; 2],
    /// What the other colour is; none without a large result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<[&'static str; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Large {
    pub turn: usize,
    pub tokens: u64,
    /// The file, the command or the tool, longest name first.
    pub names: Vec<String>,
    /// `≈22k in one read`, and `≈22k`.
    pub size: [String; 2],
    pub advice: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advised {
    pub title: &'static str,
    pub rows: Vec<AdviceRow>,
    pub button: TipButton,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AdviceRow {
    pub names: Vec<String>,
    pub text: &'static str,
}

/// The newest failure that nothing has made good.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Broken {
    /// `git push denied`.
    pub what: String,
    /// After it: `, in turn 13, 2 more open`.
    pub said: String,
    pub turn: usize,
    pub button: TipButton,
}

pub fn page(state: &State) -> ToolsPage {
    let calls = &state.tools.calls;
    if calls.is_empty() {
        return ToolsPage {
            empty: Some("No tool calls yet."),
            ..ToolsPage::default()
        };
    }
    let last = calls.iter().map(|c| c.turn).max().unwrap_or(0);
    let mut turns = vec![0; last.max(state.agg.turns.len())];
    for c in calls {
        turns[c.turn.max(1) - 1] += c.result_tokens_est;
    }
    let total: u64 = turns.iter().sum();
    let mut largest: Vec<(usize, &Call)> = calls
        .iter()
        .enumerate()
        .filter(|(_, c)| c.result_tokens_est >= BIG_READ)
        .collect();
    largest.sort_by_key(|(i, c)| std::cmp::Reverse((c.result_tokens_est, *i)));
    largest.truncate(LARGE);
    largest.sort_by_key(|(i, c)| (c.turn, *i));
    let files = file_names(state);
    let large: Vec<Large> = largest
        .iter()
        .map(|(_, c)| Large {
            turn: c.turn,
            tokens: c.result_tokens_est,
            names: names(state, &files, c),
            size: size(c),
            advice: advice(c),
        })
        .collect();
    ToolsPage {
        empty: None,
        headline: headline(&large, total),
        caption: (total > 0).then(|| Caption {
            all: [
                "Tokens the tools added in each turn.",
                "Tokens in each turn.",
            ],
            folded: [
                "Tokens in each turn, turns 1 to {n} averaged.",
                "Tokens a turn, ‹{n} averaged.",
            ],
            key: (!large.is_empty()).then_some(["one large result", "large"]),
        }),
        turns,
        advice: advised(&large),
        broken: broken(state, &files),
        table: Some(table(state.tools.by_name().len(), calls.len())),
        large,
    }
}

fn headline(large: &[Large], total: u64) -> String {
    let these = match large.len() {
        0 if total == 0 => return "The tools have added no tokens yet".into(),
        0 => {
            return format!(
                "The tools added about {} tokens, no large result among them",
                thousands(total)
            )
        }
        1 => "One result",
        2 => "Two results",
        _ => "Three results",
    };
    let sum = large.iter().map(|l| l.tokens).sum();
    format!(
        "{these} brought in about {} of the {} tokens",
        thousands(sum),
        thousands(total)
    )
}

fn table(tools: usize, calls: usize) -> String {
    match (tools, calls) {
        (1, 1) => "1 tool and its 1 call".into(),
        (1, n) => format!("1 tool and its {n} calls"),
        (2, n) => format!("Both tools and their {n} calls"),
        (t, n) => format!("All {t} tools and their {n} calls"),
    }
}

/// How every file of the session is written, on this page and on the Files
/// page.
fn file_names(state: &State) -> HashMap<&str, Vec<String>> {
    let paths: Vec<&str> = state.files.files.keys().map(String::as_str).collect();
    let names = files_page::names(&paths, &state.session.cwd);
    paths.into_iter().zip(names).collect()
}

/// The file a call was about: a `cat` of one file is its read.
fn file_of(c: &Call) -> Option<&str> {
    let is_file = c.name != "Bash" || c.read_only;
    c.path.as_deref().filter(|_| is_file)
}

fn names(state: &State, files: &HashMap<&str, Vec<String>>, c: &Call) -> Vec<String> {
    if let Some(path) = file_of(c) {
        let key = match c.name.as_str() {
            "Bash" => state.files.key_of(path),
            _ => crate::files::plain(path),
        };
        return files.get(key.as_str()).cloned().unwrap_or_else(|| {
            files_page::names(&[&key], &state.session.cwd)
                .pop()
                .unwrap_or_default()
        });
    }
    if let (Some(server), Some(tool)) = (c.name.strip_prefix("mcp:"), &c.mcp_tool) {
        return vec![format!("{server} {tool}"), server.to_string()];
    }
    let shape = failures::output_of(c);
    vec![match shape.as_str() {
        "" => "a command".into(),
        _ => shape,
    }]
}

fn size(c: &Call) -> [String; 2] {
    let n = format!("≈{}", thousands(c.result_tokens_est));
    let how = match c.name.as_str() {
        "Read" => "in one read",
        "Bash" if file_of(c).is_some() => "in one read",
        "Bash" => "of output",
        _ => "in one result",
    };
    [format!("{n} {how}"), n]
}

/// Files without lines to choose from.
const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "heic", "ico",
];

fn has_ending(path: &str, any: &[&str]) -> bool {
    let end = path
        .rsplit_once('.')
        .map(|(_, end)| end.to_ascii_lowercase());
    end.is_some_and(|end| any.contains(&end.as_str()))
}

/// What to do next time, by the tool and the kind of command alone.
fn advice(c: &Call) -> &'static str {
    match (c.name.as_str(), file_of(c)) {
        ("Read" | "NotebookRead" | "Bash", Some(path)) if is_doc_path(path) => {
            "search first, then read only that part"
        }
        (_, Some(path)) if has_ending(path, IMAGES) => "scale it down or crop it first",
        (_, Some(path)) if has_ending(path, &["pdf"]) => {
            "read the pages you need, not the whole file"
        }
        ("Read" | "NotebookRead" | "Bash", Some(_)) => {
            "read the lines you need, not the whole file"
        }
        ("Bash", _) if c.bash_class == Some(BashClass::Test) => "show only the tests that failed",
        ("Bash", _) => "limit it with head or grep",
        _ => SUMMARY,
    }
}

fn advised(large: &[Large]) -> Option<Advised> {
    let mut rows: Vec<AdviceRow> = Vec::new();
    for l in large {
        let row = AdviceRow {
            names: l.names.clone(),
            text: l.advice,
        };
        // The same file twice is one thing to do better.
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    if rows.is_empty() {
        return None;
    }
    let each: Vec<String> = rows
        .iter()
        .map(|r| format!("for {}, {}", shortened(&r.names, PROMPT_NAME), r.text))
        .collect();
    let text = format!("{SMALL_OUTPUT_PROMPT} Next time: {}.", each.join("; "));
    Some(Advised {
        title: "What to do next time",
        rows,
        button: button("Tell Claude to read less", "Tell Claude", text),
    })
}

fn button(label: &str, short: &'static str, text: String) -> TipButton {
    TipButton {
        label: label.into(),
        short,
        kind: Press::Fill,
        text,
    }
}

fn broken(state: &State, files: &HashMap<&str, Vec<String>>) -> Option<Broken> {
    let open = failures::open(state);
    let c = *open.first()?;
    // `Edit of state.rs`: the tool alone would not say what is broken.
    let file = (c.name != "Bash")
        .then(|| file_of(c))
        .flatten()
        .map(|_| names(state, files, c))
        .filter(|n| !n.is_empty());
    // The shortest for the line; the prompt has room to say which file it is.
    let short = file
        .as_ref()
        .map(|n| shortened(&n[n.len() - 1..], BROKEN_NAME));
    let full = file.as_ref().map(|n| shortened(n, PROMPT_NAME));
    let mut shape = failures::shape_of(c);
    if file.is_none() && c.name.starts_with("mcp:") {
        shape.name = names(state, files, c).swap_remove(0);
    }
    let name = &shape.name;
    let what = match (&short, name.as_str()) {
        (Some(file), _) => format!("{name} of {file}"),
        (None, "") => "A command".into(),
        // `python3` works, what it ran does not.
        (None, _) if shape.is_script => format!("A {name} script"),
        (None, _) => name.clone(),
    };
    let how = if c.denial.is_some() {
        "denied"
    } else {
        "failed"
    };
    let more = match open.len() - 1 {
        0 => String::new(),
        n => format!(", {n} more open"),
    };
    Some(Broken {
        what: format!("{what} {how}"),
        said: format!(", in turn {}{more}", c.turn),
        turn: c.turn,
        button: fix(c, &shape, full.as_deref()),
    })
}

/// What to ask Claude for about an open failure: the advisor's own words
/// where it has some.
fn fix(c: &Call, named: &Shape, file: Option<&str>) -> TipButton {
    let shape = named.name.as_str();
    // `Run` a command, `Use` a tool; the call itself when its name is not all
    // of it: `npm run` alone does something else.
    let again = match (shape, file) {
        ("", _) => format!("Run the command from turn {} again", c.turn),
        _ if !named.is_whole => {
            format!("Run the `{shape}` command from turn {} again", c.turn)
        }
        (_, Some(file)) => format!("Use `{shape}` on `{file}` again"),
        _ if c.name == "Bash" => format!("Run `{shape}` again"),
        _ => format!("Use `{shape}` again"),
    };
    let ask = |text| button("Ask for the fix", "Ask for the fix", text);
    match c.denial {
        Some(DenialKind::PermissionRule) => {
            let it = if shape.is_empty() { "this" } else { shape };
            return button(
                "Ask for another way",
                "Another way",
                DENIED_PROMPT.replace("{shape}", it),
            );
        }
        Some(_) => {
            let label = match shape {
                "git push" => "Push again",
                _ => "Try it again",
            };
            return button(
                label,
                "Try again",
                format!("{again}; I will allow it this time."),
            );
        }
        None => {}
    }
    if let Some(test) = test_name(c).filter(|_| named.is_test) {
        return ask(RUN_TESTS_PROMPT.replace("{test}", &test));
    }
    let words = error_words(c);
    if shape.is_empty() || matches!(words.id, "command_failed" | "other") {
        return ask(format!("{again} and fix what it reports."));
    }
    let on = file.map_or(String::new(), |f| format!(" on `{f}`"));
    let what = match named.is_whole {
        true => format!("`{shape}`"),
        false => format!("The `{shape}` command from turn {}", c.turn),
    };
    ask(format!(
        "{what} failed{on}: {}. {}.",
        words.label,
        sentence(words.fix)
    ))
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::witness::{automode_blocked, bash, call};
    pub use crate::files_page::tests_support::{at, empty, session, touch};
    use crate::ui::State;

    /// Reads of `/p/src/part<n>.rs` that add up to `tokens`, none of them large.
    fn small(s: &mut State, t: usize, mut tokens: usize) {
        while tokens > 0 {
            let n = tokens.min(2_500);
            let file = format!("src/part{}.rs", s.tools.calls.len() % 7);
            touch(s, t, "Read", &file, n);
            tokens -= n;
        }
    }

    /// A test run that passed, with `tokens` of output.
    pub fn tests_ran(s: &mut State, t: usize, tokens: usize) {
        let out = format!("{:x<w$}", "3 passed, 0 failed ", w = tokens * 4);
        let id = format!("c{}", s.tools.calls.len());
        bash(s, &id, &at(t, 45), "cargo test", &out, "");
    }

    pub fn blocked(s: &mut State, t: usize, cmd: &str) {
        let id = format!("c{}", s.tools.calls.len());
        automode_blocked(s, &id, &at(t, 48), cmd);
    }

    /// A command that ended with an error.
    pub fn fails(s: &mut State, t: usize, cmd: &str, out: &str) {
        let id = format!("c{}", s.tools.calls.len());
        let input = serde_json::json!({ "command": cmd }).to_string();
        call(
            s,
            &id,
            &at(t, 47),
            "Bash",
            &input,
            out,
            r#","is_error":true"#,
        );
    }

    /// What the tools added in each turn of the drawing, without the three
    /// large results.
    const SMALL: [usize; 14] = [
        2_500, 5_000, 7_500, 3_000, 10_000, 7_500, 10_000, 7_500, 7_000, 5_000, 6_500, 10_000,
        7_500, 10_000,
    ];

    fn drawn(turns: usize, large: [usize; 3], root: &str) -> State {
        session(turns, |s, t| {
            small(s, t, SMALL[(t - 1) % SMALL.len()]);
            if t == large[0] {
                touch(s, t, "Read", &format!("{root}docs/metrics.md"), 14_000);
            }
            if t == large[1] {
                touch(s, t, "Read", &format!("{root}src/state.rs"), 22_000);
            }
            if t == large[2] {
                tests_ran(s, t, 18_000);
            }
            if t + 1 == turns {
                blocked(s, t, "git push");
            }
        })
    }

    /// The drawing's session: 153k tokens in 14 turns, 14k of them in one read
    /// in turn 4, 22k in turn 9, 18k of a test run in turn 11, and a push that
    /// auto mode blocked in turn 13.
    pub fn drawing() -> State {
        drawn(14, [4, 9, 11], "")
    }

    /// 120 turns, the large results at both ends, files far down in a tree.
    pub fn long() -> State {
        let root = "packages/server/internal/platform/observability/";
        drawn(120, [3, 4, 118], root)
    }

    /// No large result, nothing broken.
    pub fn calm() -> State {
        session(5, |s, t| small(s, t, 1_500 * t))
    }

    /// Three failures nobody solved, no large result.
    pub fn broken() -> State {
        session(8, |s, t| {
            small(s, t, 2_000);
            match t {
                3 => fails(s, t, "make site", "Exit code 2"),
                5 => blocked(s, t, "gh pr create --fill"),
                7 => fails(s, t, "cargo test --workspace", "Exit code 101"),
                _ => {}
            }
        })
    }

    pub fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    /// Every fixture, every witness and the made-up sessions.
    pub fn sessions() -> Vec<(String, State)> {
        let names = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"];
        let mut all: Vec<(String, State)> =
            names.iter().map(|n| (n.to_string(), fixture(n))).collect();
        all.extend(
            crate::advisor::rules::witness::all()
                .into_iter()
                .map(|(n, s)| (n.to_string(), s)),
        );
        for (name, s) in [
            ("drawing", drawing()),
            ("long", long()),
            ("calm", calm()),
            ("broken", broken()),
            ("empty", empty()),
        ] {
            all.push((name.into(), s));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::outcome::{DenialStreak, VerifyGap, ERROR_WORDS};
    use crate::advisor::rules::token::RunawayResult;
    use crate::advisor::rules::witness::call;
    use crate::advisor::Rule;
    use crate::transcript::Line;

    /// A session of one turn with one call and its result.
    fn one(name: &str, input: &str, tokens: usize) -> State {
        session(1, |s, t| {
            let id = format!("c{}", s.tools.calls.len());
            call(s, &id, &at(t, 20), name, input, &"x".repeat(tokens * 4), "");
        })
    }

    fn sh(cmd: &str) -> String {
        serde_json::json!({ "command": cmd }).to_string()
    }

    fn prompt_of(s: &State) -> String {
        page(s).advice.unwrap().button.text
    }

    #[test]
    fn the_page_is_the_drawings() {
        let p = page(&drawing());
        assert_eq!(
            p.headline,
            "Three results brought in about 54k of the 153k tokens"
        );
        let caption = p.caption.as_ref().unwrap();
        assert_eq!(caption.all[0], "Tokens the tools added in each turn.");
        assert_eq!(caption.key, Some(["one large result", "large"]));
        let k: Vec<f64> = p
            .turns
            .iter()
            .map(|t| (*t as f64 / 100.0).round() / 10.0)
            .collect();
        assert_eq!(
            k,
            [2.5, 5.0, 7.5, 17.0, 10.0, 7.5, 10.0, 7.5, 29.0, 5.0, 24.5, 10.0, 7.5, 10.0]
        );
        let large: Vec<_> = p
            .large
            .iter()
            .map(|l| (l.turn, l.names[0].as_str(), l.size[0].as_str(), l.advice))
            .collect();
        assert_eq!(
            large,
            [
                (
                    4,
                    "docs/metrics.md",
                    "≈14k in one read",
                    "search first, then read only that part"
                ),
                (
                    9,
                    "src/state.rs",
                    "≈22k in one read",
                    "read the lines you need, not the whole file"
                ),
                (
                    11,
                    "cargo test",
                    "≈18k of output",
                    "show only the tests that failed"
                ),
            ]
        );
        let a = p.advice.as_ref().unwrap();
        assert_eq!(a.title, "What to do next time");
        let rows: Vec<_> = a
            .rows
            .iter()
            .map(|r| (r.names[0].as_str(), r.text))
            .collect();
        assert_eq!(rows, large.iter().map(|l| (l.1, l.3)).collect::<Vec<_>>());
        assert_eq!(a.button.label, "Tell Claude to read less");
        assert!(a.button.text.ends_with(" Next time: for docs/metrics.md, search first, then read only that part; for src/state.rs, read the lines you need, not the whole file; for cargo test, show only the tests that failed."), "{}", a.button.text);
        let b = p.broken.as_ref().unwrap();
        assert_eq!(
            format!("{}{}", b.what, b.said),
            "git push denied, in turn 13"
        );
        assert_eq!(b.button.label, "Push again");
        assert_eq!(
            b.button.text,
            "Run `git push` again; I will allow it this time."
        );
        assert_eq!(p.table.as_deref(), Some("Both tools and their 45 calls"));
    }

    #[test]
    fn each_large_result_has_turn_size_and_advice() {
        for (name, s) in sessions() {
            let p = page(&s);
            assert!(p.large.len() <= 3, "{name}");
            for l in &p.large {
                assert!((1..=p.turns.len()).contains(&l.turn), "{name}");
                assert!(
                    l.tokens >= BIG_READ && l.tokens <= p.turns[l.turn - 1],
                    "{name}"
                );
                assert!(!l.names[0].is_empty(), "{name}");
                assert!(l.size[0].starts_with(&l.size[1]), "{name}");
                let rows = &p.advice.as_ref().unwrap().rows;
                assert!(
                    rows.iter()
                        .any(|r| r.names == l.names && r.text == l.advice),
                    "{name}"
                );
            }
            assert_eq!(p.advice.is_some(), !p.large.is_empty(), "{name}");
        }
    }

    #[test]
    fn the_advice_follows_the_tool_and_the_command() {
        let read = |p: &str| format!(r#"{{"file_path":"/p/{p}"}}"#);
        for (tool, input, name, how, advice) in [
            (
                "Read",
                read("README.md"),
                "README.md",
                "in one read",
                "search first, then read only that part",
            ),
            (
                "Bash",
                sh("cat README.md"),
                "README.md",
                "in one read",
                "search first, then read only that part",
            ),
            (
                "Read",
                read("src/a.rs"),
                "src/a.rs",
                "in one read",
                "read the lines you need, not the whole file",
            ),
            (
                "Bash",
                sh("cat src/a.rs"),
                "src/a.rs",
                "in one read",
                "read the lines you need, not the whole file",
            ),
            (
                "Bash",
                sh("npm test 2>&1"),
                "npm test",
                "of output",
                "show only the tests that failed",
            ),
            (
                "Bash",
                sh("git log -p"),
                "git log",
                "of output",
                "limit it with head or grep",
            ),
            (
                "Bash",
                sh("\"$X\" y"),
                "a command",
                "of output",
                "limit it with head or grep",
            ),
            (
                "Grep",
                r#"{"pattern":"x"}"#.into(),
                "Grep",
                "in one result",
                SUMMARY,
            ),
            (
                "mcp__github__get_issue",
                "{}".into(),
                "github get_issue",
                "in one result",
                SUMMARY,
            ),
            (
                "Agent",
                r#"{"prompt":"x"}"#.into(),
                "Agent",
                "in one result",
                SUMMARY,
            ),
        ] {
            let l = page(&one(tool, &input, 6_000)).large.remove(0);
            assert_eq!(l.names[0], name);
            assert_eq!(l.size, [format!("≈6k {how}"), "≈6k".into()], "{name}");
            assert_eq!(l.advice, advice, "{name}");
        }
        let mcp = page(&one("mcp__github__get_issue", "{}", 6_000));
        assert_eq!(mcp.large[0].names, ["github get_issue", "github"]);
    }

    /// A picture has no lines to choose from, a PDF has pages.
    #[test]
    fn a_picture_is_not_read_by_lines() {
        for (path, advice) in [
            ("shot.png", "scale it down or crop it first"),
            ("a.b/Photo.JPEG", "scale it down or crop it first"),
            ("paper.pdf", "read the pages you need, not the whole file"),
            ("logo.svg", "read the lines you need, not the whole file"),
            ("png", "read the lines you need, not the whole file"),
        ] {
            let read = format!(r#"{{"file_path":"/p/{path}"}}"#);
            let s = one("Read", &read, 6_000);
            assert_eq!(page(&s).large[0].advice, advice, "{path}");
            assert!(prompt_of(&s).ends_with(&format!("{path}, {advice}.")));
        }
        let t = page(&fixture("t"));
        assert_eq!(t.large[0].advice, "scale it down or crop it first");
    }

    #[test]
    fn no_file_contents_and_no_prompt_text() {
        const SECRET: &str = "zebra";
        let mut s = State::new(crate::metrics::Pricing::bundled());
        s.apply(&Line::parse(&format!(r#"{{"type":"user","timestamp":"{}","promptSource":"typed","message":{{"role":"user","content":"ok {SECRET}"}}}}"#, at(1, 0))).unwrap());
        let big = SECRET.repeat(8_000);
        for (tool, input, extra) in [
            ("Read", r#"{"file_path":"/p/a.rs"}"#.to_string(), ""),
            ("Bash", sh("python3 zebra.py --key=zebra; echo zebra"), ""),
            ("Grep", r#"{"pattern":"zebra"}"#.into(), ""),
            (
                "Agent",
                r#"{"prompt":"zebra","description":"zebra"}"#.into(),
                r#","is_error":true"#,
            ),
            ("Bash", sh("cargo test zebra"), r#","is_error":true"#),
            (
                "Edit",
                r#"{"file_path":"/p/b.rs","old_string":"zebra","new_string":"zebra"}"#.into(),
                r#","is_error":true"#,
            ),
            (
                "Bash",
                sh("git push origin zebra"),
                r#","is_error":true,"toolDenialKind":"automode-blocked""#,
            ),
        ] {
            let id = format!("c{}", s.tools.calls.len());
            call(&mut s, &id, &at(1, 10), tool, &input, &big, extra);
            let all = serde_json::to_string(&page(&s)).unwrap();
            assert!(!all.contains(SECRET), "{tool}: {all}");
            if !extra.is_empty() {
                assert!(page(&s).broken.is_some(), "{tool}");
            }
        }
    }

    #[test]
    fn the_prompts_fit_the_question() {
        let dir = "deep/".repeat(38);
        let s = session(3, |s, t| {
            touch(s, t, "Read", &format!("{dir}file{t}.md"), 6_000);
        });
        let text = prompt_of(&s);
        assert!(text.chars().count() <= crate::ask::MAX_CHARS, "{text}");
        for t in 1..=3 {
            assert!(
                text.contains(&format!("/file{t}.md, search first")),
                "{text}"
            );
        }
    }

    #[test]
    fn the_prompts_are_the_advisors() {
        let a03 = RunawayResult.words()[0];
        assert!(prompt_of(&drawing()).starts_with(a03.fix_prompt.unwrap()));
        assert!(a03.body.ends_with(&format!("{SUMMARY}.")));
        let fix = |cmd: &str, out: &str, kind: &str| {
            let s = session(1, |s, t| {
                let extra = format!(r#","is_error":true{kind}"#);
                call(s, "c", &at(t, 10), "Bash", &sh(cmd), out, &extra);
            });
            page(&s).broken.unwrap()
        };
        let rule = r#","toolDenialKind":"permission-rule""#;
        let denied = fix("git reset --hard", "no", rule);
        assert_eq!(denied.button.label, "Ask for another way");
        let a45 = DenialStreak.words()[0].fix_prompt.unwrap();
        assert_eq!(denied.button.text, a45.replace("{shape}", "git reset"));
        let test = fix("cargo test -q", "Exit code 101", "");
        assert_eq!(test.what, "cargo test failed");
        let a32 = VerifyGap.words()[0].fix_prompt.unwrap();
        assert_eq!(test.button.text, a32.replace("{test}", "cargo test"));
        let push = fix(
            "git push",
            "Exit code 1 ! [rejected] main (fetch first)",
            "",
        );
        let words = ERROR_WORDS
            .iter()
            .find(|w| w.id == "rejected_non_ff")
            .unwrap();
        assert_eq!(
            push.button.text,
            format!(
                "`git push` failed: {}. {}.",
                words.label,
                sentence(words.fix)
            )
        );
        let other = fix("make site", "Exit code 2", "");
        assert_eq!(other.button.label, "Ask for the fix");
        assert_eq!(
            other.button.text,
            "Run `make site` again and fix what it reports."
        );
        let nameless = fix("$X", "Exit code 2", "");
        assert_eq!(nameless.what, "A command failed");
        assert_eq!(
            nameless.button.text,
            "Run the command from turn 1 again and fix what it reports."
        );
    }

    /// A command that is more than its name is never asked for by the name.
    #[test]
    fn the_button_asks_for_the_command_that_failed() {
        for (cmd, what, run) in [
            ("npm run build", "npm run build", "`npm run build`"),
            (
                "npm run build:web",
                "npm run",
                "the `npm run` command from turn 1",
            ),
            (
                "npm run lint -- --fix",
                "npm run lint",
                "the `npm run lint` command from turn 1",
            ),
            (
                "python3 scripts/build.py",
                "A python3 script",
                "the `python3` command from turn 1",
            ),
            (
                "node build.js",
                "A node script",
                "the `node` command from turn 1",
            ),
            (
                "bash scripts/x.sh",
                "A bash script",
                "the `bash` command from turn 1",
            ),
            (
                "python3 -c 'a()'",
                "A python3 script",
                "the `python3` command from turn 1",
            ),
            ("npx tsc", "npx", "the `npx` command from turn 1"),
            (
                "gh pr create --fill",
                "gh pr",
                "the `gh pr` command from turn 1",
            ),
            ("cp a b", "cp", "the `cp` command from turn 1"),
            (
                "FAST=1 make site",
                "make site",
                "the `make site` command from turn 1",
            ),
            (
                "timeout 60 make site",
                "make site",
                "the `make site` command from turn 1",
            ),
            ("cd x && make site > log 2>&1", "make site", "`make site`"),
            ("cargo test; make site", "make site", "`make site`"),
        ] {
            let b = page(&session(1, |s, t| fails(s, t, cmd, "Exit code 2")))
                .broken
                .unwrap();
            assert_eq!(b.what, format!("{what} failed"), "{cmd}");
            assert_eq!(
                b.button.text,
                format!("Run {run} again and fix what it reports."),
                "{cmd}"
            );
        }
        let denied = page(&session(1, |s, t| blocked(s, t, "git push origin main")));
        assert_eq!(
            denied.broken.unwrap().button.text,
            "Run the `git push` command from turn 1 again; I will allow it this time."
        );
        let rejected = "Exit code 1 ! [rejected] main (fetch first)";
        let push = page(&session(1, |s, t| {
            fails(s, t, "git push origin main", rejected)
        }));
        let text = push.broken.unwrap().button.text;
        assert!(
            text.starts_with("The `git push` command from turn 1 failed: "),
            "{text}"
        );
    }

    #[test]
    fn a_broken_edit_names_its_file() {
        let s = session(2, |s, t| {
            let input = r#"{"file_path":"/p/src/state.rs"}"#;
            if t == 1 {
                call(
                    s,
                    "e",
                    &at(t, 9),
                    "Edit",
                    input,
                    "String to replace not found",
                    r#","is_error":true"#,
                );
            }
        });
        let b = page(&s).broken.unwrap();
        assert_eq!(b.what, "Edit of …/state.rs failed");
        // The line is short, the prompt says which file it is.
        let long = session(1, |s, t| {
            for dir in ["a", "b"] {
                let input =
                    format!(r#"{{"file_path":"/p/src/{dir}/very_long_directory/deeper/mod.rs"}}"#);
                let extra = if dir == "b" {
                    r#","is_error":true"#
                } else {
                    ""
                };
                call(
                    s,
                    dir,
                    &at(t, 9),
                    "Edit",
                    &input,
                    "String to replace not found",
                    extra,
                );
            }
        });
        let text = page(&long).broken.unwrap().button.text;
        assert!(
            text.contains("b/very_long_directory/deeper/mod.rs`"),
            "{text}"
        );
        assert_eq!(b.button.text, "`Edit` failed on `src/state.rs`: the text to replace has changed. Re-read the file before the next edit.");
    }

    #[test]
    fn without_a_large_result_the_advice_is_left_out() {
        for s in [
            one("Grep", "{}", BIG_READ as usize - 1),
            fixture("b"),
            calm(),
        ] {
            let p = page(&s);
            assert!(p.large.is_empty() && p.advice.is_none());
            assert_eq!(p.caption.as_ref().unwrap().key, None);
            assert!(p.turns.iter().sum::<u64>() > 0);
            assert!(
                p.headline.ends_with(", no large result among them"),
                "{}",
                p.headline
            );
        }
    }

    #[test]
    fn one_and_two_results() {
        let p = page(&one("Grep", "{}", 5_000));
        assert_eq!(
            p.headline,
            "One result brought in about 5k of the 5k tokens"
        );
        let two = session(2, |s, t| touch(s, t, "Read", "a.rs", 6_000));
        assert!(page(&two)
            .headline
            .starts_with("Two results brought in about 12k"));
        // Of equal ones the later.
        let five = session(5, |s, t| touch(s, t, "Read", &format!("{t}.rs"), 6_000));
        let turns: Vec<usize> = page(&five).large.iter().map(|l| l.turn).collect();
        assert_eq!(turns, [3, 4, 5]);
    }

    #[test]
    fn the_same_file_twice_is_advised_once() {
        let two = session(2, |s, t| touch(s, t, "Read", "a.rs", 6_000));
        let p = page(&two);
        assert_eq!(p.large.len(), 2);
        let a = p.advice.unwrap();
        assert_eq!(a.rows.len(), 1);
        assert_eq!(a.button.text.matches("a.rs").count(), 1);
    }

    #[test]
    fn a_cleared_result_counts_nothing() {
        let s = session(1, |s, t| {
            let cleared = "[Old tool result content cleared]";
            call(s, "c", &at(t, 9), "Grep", "{}", cleared, "");
        });
        let p = page(&s);
        assert_eq!(p.headline, "The tools have added no tokens yet");
        assert_eq!((p.caption, p.turns), (None, vec![0]));
    }

    #[test]
    fn only_a_running_call() {
        let mut s = session(1, |_, _| {});
        s.apply(&Line::parse(r#"{"type":"assistant","timestamp":"2026-01-01T10:01:30Z","message":{"id":"r","model":"claude-opus-5","content":[{"type":"tool_use","id":"r","name":"Bash","input":{"command":"ls"}}],"usage":{"output_tokens":1}}}"#).unwrap());
        let p = page(&s);
        assert_eq!(p.headline, "The tools have added no tokens yet");
        assert_eq!((p.caption, p.broken), (None, None));
        assert_eq!(p.table.as_deref(), Some("1 tool and its 1 call"));
    }

    #[test]
    fn the_bars_add_up() {
        for (name, s) in sessions() {
            let p = page(&s);
            assert_eq!(
                p.turns.iter().sum::<u64>(),
                s.tools.tokens_to_ctx(),
                "{name}"
            );
        }
    }

    #[test]
    fn files_and_tools_write_one_file_alike() {
        let mut s = drawing();
        for _ in 0..9 {
            touch(&mut s, 14, "Read", "tests/state.rs", 30_000);
            touch(&mut s, 14, "Read", "src/state.rs", 40_000);
        }
        let of = |p: &ToolsPage| p.large.iter().map(|l| l.names.clone()).collect::<Vec<_>>();
        let files = files_page::page(&s).read.unwrap().rows;
        for n in of(&page(&s)) {
            assert!(files.iter().any(|r| r.names == n), "{n:?}");
        }
        // Whichever way a command spells it.
        let cat = page(&one("Bash", &sh("cat ./src/../src/a.rs"), 6_000));
        assert_eq!(
            of(&cat),
            [vec!["src/a.rs".to_string(), "…/a.rs".to_string()]]
        );
    }

    #[test]
    fn open_failures_are_counted_behind_the_newest() {
        let b = page(&tests_support::broken()).broken.unwrap();
        assert_eq!(
            format!("{}{}", b.what, b.said),
            "cargo test failed, in turn 7, 2 more open"
        );
    }

    #[test]
    fn empty_state() {
        let p = page(&empty());
        let only = ToolsPage {
            empty: Some("No tool calls yet."),
            ..ToolsPage::default()
        };
        assert_eq!(p, only);
    }
}
