//! The Files page (#91): the file Claude reads over and over, why it stands
//! out and what to ask for; what was read most often; what changed most; the
//! edits no test has seen. Words are finished here, geometry is the surfaces'
//! (`src/ui/files_page.rs`, `plugin/hooks/views/files-page.tsx`). Which file
//! stands out is rule A04's choice ([`reread`]). Paths and counts only: no
//! file's text and no prompt is read for it.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path};

use serde::Serialize;

use crate::advisor::rules::token::{reread, Reread, CHURN_PROMPT, REREAD_PROMPT};
use crate::coach_page::{Press, TipButton};
use crate::files::{FileStats, LineCounts};
use crate::ui::fmt;
use crate::ui::State;

/// The most rows of a section.
const ROWS: usize = 5;
/// From how many reads a file has a row.
pub(crate) const READ_OFTEN: usize = 3;
/// From how many tokens one result is worth a word, here and on the Tools
/// page.
pub(crate) const BIG_READ: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FilesPage {
    /// All there is to say before Claude touched a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<&'static str>,
    /// The file that stands out; none when nothing does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<FileTip>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<Section>,
    /// The files in neither section nor its rest; where both show all their
    /// files, how many there are, so that a line to press is always there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untested: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileTip {
    /// The file's name, longest first ([`names`]).
    pub names: Vec<String>,
    /// After it: ` was read 6 times`.
    pub said: String,
    pub why: String,
    /// What to ask Claude for; the surfaces write `Next:` before it.
    pub next: &'static str,
    pub button: TipButton,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    pub title: &'static str,
    /// Over the numbers, and over the notes.
    pub unit: &'static str,
    pub note: &'static str,
    pub rows: Vec<Row>,
    /// The section's files without a row, counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<String>,
    /// Why there are no line counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub names: Vec<String>,
    /// None: git has no count for it.
    pub value: Option<u64>,
    /// Of the section's largest value, 0 to 1.
    pub share: f64,
    pub note: String,
    /// The file that stands out: a mark, and the bar in another colour.
    pub marked: bool,
}

/// The largest result of one read of a file that is still in the
/// conversation: its tokens and its turn.
type BigReads = HashMap<String, (u64, usize)>;

pub fn page(state: &State) -> FilesPage {
    let files: Vec<&FileStats> = state.files.files.values().collect();
    let mut page = FilesPage {
        empty: None,
        tip: None,
        read: None,
        changed: None,
        more: None,
        untested: untested(state.edits_since_check()),
    };
    if files.is_empty() {
        page.empty = Some("Claude has not opened a file yet.");
        return page;
    }
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let names: HashMap<&str, Vec<String>> = paths
        .iter()
        .copied()
        .zip(names(&paths, &state.session.cwd))
        .collect();
    let big = big_reads(state);
    let standout = reread(&state.files);
    let marked = standout.as_ref().map(|(f, _)| f.path.as_str());
    page.tip = standout.map(|(f, why)| tip(f, why, &names[f.path.as_str()], big.get(&f.path)));
    page.read = read_section(&files, &names, &big, marked);
    page.changed = changed_section(&files, &names, state.files.counts);
    let others = files.iter().filter(|f| f.reads == 0 && !f.edited()).count();
    let sections = [&page.read, &page.changed];
    let has_rest = sections.into_iter().flatten().any(|s| s.rest.is_some());
    page.more = match others {
        0 if has_rest => None,
        0 => Some(format!("{} touched in all", counted(files.len(), ""))),
        n => {
            let more = if n < files.len() { "more " } else { "" };
            Some(format!("{} touched", counted(n, more)))
        }
    };
    page
}

/// An estimate, so without the tenths `fmt::tokens` gives small ones.
pub(crate) fn thousands(tokens: u64) -> String {
    match tokens {
        1_000..=9_999 => format!("{}k", (tokens + 500) / 1_000),
        n => fmt::tokens(n),
    }
}

fn untested(edits: usize) -> Option<String> {
    match edits {
        0 => None,
        1 => Some("1 edit is not tested yet".into()),
        n => Some(format!("{n} edits are not tested yet")),
    }
}

/// `1 more file`, `3 files`.
fn counted(n: usize, more: &str) -> String {
    format!("{n} {more}file{}", if n == 1 { "" } else { "s" })
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

fn tip(f: &FileStats, why: Reread, names: &[String], big: Option<&(u64, usize)>) -> FileTip {
    let big = big.filter(|(tokens, _)| *tokens >= BIG_READ);
    let shown = names.first().map_or(f.path.as_str(), String::as_str);
    let (next, prompt) = match why {
        Reread::Churn => (
            "ask Claude to trust the result of its own edits.",
            CHURN_PROMPT.to_string(),
        ),
        Reread::Whole => (
            "ask Claude to read only the lines it needs.",
            REREAD_PROMPT.replace("{file}", shown),
        ),
    };
    let why = match (big, why) {
        (Some((tokens, turn)), _) => {
            let turn = match turn {
                0 => String::new(),
                n => format!(", in turn {n}"),
            };
            format!(
                "One read alone took about {} tokens{turn}.",
                thousands(*tokens)
            )
        }
        (None, Reread::Whole) => {
            format!(
                "There was no edit between the last {} reads.",
                f.reads_since_edit
            )
        }
        (None, Reread::Churn) => format!(
            "Claude read it again between its own edits, {}.",
            times(f.edit_reread_edit)
        ),
    };
    FileTip {
        names: names.to_vec(),
        said: format!(" was read {}", times(f.reads)),
        why,
        next,
        button: TipButton {
            label: "Put the prompt in the box".into(),
            short: "Put in the box",
            kind: Press::Fill,
            text: prompt,
        },
    }
}

fn big_reads(state: &State) -> BigReads {
    let mut out = BigReads::new();
    for c in &state.tools.calls {
        let Some(path) = c.path.as_deref().filter(|_| !c.cleared && !c.is_error) else {
            continue;
        };
        let key = match c.name.as_str() {
            "Read" => crate::files::plain(path),
            // One file's `cat` is its read; the command spells it as it likes.
            "Bash" if c.read_only => state.files.key_of(path),
            _ => continue,
        };
        let best = out.entry(key).or_default();
        if c.result_tokens_est > best.0 {
            *best = (c.result_tokens_est, c.turn);
        }
    }
    out
}

/// Git says it is as it was, and nobody was seen changing it.
fn never_changed(f: &FileStats) -> bool {
    f.is_same && !f.edited() && !f.changed_outside && f.ide_edits == 0
}

/// `value` of `largest`, 0 without one.
fn share(value: u64, largest: u64) -> f64 {
    value as f64 / largest.max(1) as f64
}

fn read_section(
    files: &[&FileStats],
    names: &HashMap<&str, Vec<String>>,
    big: &BigReads,
    marked: Option<&str>,
) -> Option<Section> {
    let size = |f: &FileStats| big.get(&f.path).map_or(0, |b| b.0);
    let mut all: Vec<&FileStats> = files.iter().copied().filter(|f| f.reads > 0).collect();
    if all.is_empty() {
        return None;
    }
    all.sort_by(|a, b| {
        let by = |f: &FileStats| std::cmp::Reverse((f.reads, size(f)));
        by(a).cmp(&by(b)).then_with(|| a.path.cmp(&b.path))
    });
    let is_marked = |f: &FileStats| marked == Some(f.path.as_str());
    let mut top = all.iter().filter(|f| f.reads >= READ_OFTEN).count();
    top = top.min(ROWS);
    // The file that stands out has its row, wherever it is in the order.
    let mut rows: Vec<&FileStats> = all[..top].to_vec();
    if let Some(f) = all[top..].iter().find(|f| is_marked(f)) {
        rows.truncate(ROWS - 1);
        rows.push(f);
    }
    let rest: Vec<usize> = all
        .iter()
        .filter(|f| !rows.iter().any(|r| r.path == f.path))
        .map(|f| f.reads)
        .collect();
    let largest = rows.iter().map(|f| f.reads as u64).max().unwrap_or(0);
    let row = |f: &&FileStats| Row {
        names: names[f.path.as_str()].clone(),
        value: Some(f.reads as u64),
        share: share(f.reads as u64, largest),
        note: match size(f) {
            // In the 16 cells of a note.
            n if n >= 100_000 => format!("≈{} at once", thousands(n)),
            n if n >= BIG_READ => format!("≈{} in one read", thousands(n)),
            _ if never_changed(f) => "never changed".into(),
            _ => String::new(),
        },
        marked: is_marked(f),
    };
    Some(Section {
        title: "Read most often",
        // Over no number, no heading for one.
        unit: if rows.is_empty() { "" } else { "Reads" },
        note: "",
        rows: rows.iter().map(row).collect(),
        rest: read_rest(&rest, rows.is_empty()),
        why: None,
    })
}

/// `8 more files, read once or twice`; `alone`: with no row above it.
fn read_rest(reads: &[usize], alone: bool) -> Option<String> {
    let (least, most) = (*reads.iter().min()?, *reads.iter().max()?);
    let often = match most {
        n if n == least => times(n),
        2 => "once or twice".into(),
        n => format!("up to {}", times(n)),
    };
    let more = if alone { "" } else { "more " };
    Some(format!("{}, read {often}", counted(reads.len(), more)))
}

fn changed_section(
    files: &[&FileStats],
    names: &HashMap<&str, Vec<String>>,
    counts: LineCounts,
) -> Option<Section> {
    let mut all: Vec<&FileStats> = files.iter().copied().filter(|f| f.edited()).collect();
    if all.is_empty() {
        return None;
    }
    let edits = |f: &FileStats| (f.edits + f.writes) as u64;
    let lines = |f: &FileStats| f.lines().map(|(a, d)| a + d);
    let has_lines = all.iter().any(|f| f.lines().is_some());
    // Without a single count the edits are what there is to compare. A file
    // without one comes after those that have theirs.
    let value = |f: &FileStats| match has_lines {
        true => lines(f),
        false => Some(edits(f)),
    };
    all.sort_by(|a, b| {
        let by = |f: &FileStats| std::cmp::Reverse((value(f), edits(f)));
        by(a).cmp(&by(b)).then_with(|| a.path.cmp(&b.path))
    });
    let largest = all.first().and_then(|f| value(f)).unwrap_or(0);
    let row = |f: &&FileStats| Row {
        names: names[f.path.as_str()].clone(),
        value: value(f),
        share: share(value(f).unwrap_or(0), largest),
        note: match f.lines() {
            _ if !has_lines => String::new(),
            None => "no line count".into(),
            // New and empty, or made and removed.
            Some((0, 0)) if f.created => "no lines".into(),
            // Put back, refused, or still waiting for a yes.
            Some((0, 0)) => "no change".into(),
            Some((a, 0)) => format!("+{a}"),
            Some((0, d)) => format!("−{d}"),
            Some((a, d)) => format!("+{a}  −{d}"),
        },
        marked: false,
    };
    let left = all.len().saturating_sub(ROWS);
    Some(Section {
        title: "Changed most",
        unit: if has_lines { "Lines" } else { "Edits" },
        note: if has_lines { "Added, removed" } else { "" },
        rows: all.iter().take(ROWS).map(row).collect(),
        rest: (left > 0).then(|| format!("{} changed", counted(left, "more "))),
        why: (!has_lines).then_some(match counts {
            LineCounts::NoRepo => "No line counts: this folder is not a git repository.",
            LineCounts::NoFolder => "No line counts: the session's folder is gone.",
            LineCounts::Elsewhere => {
                "No line counts: these files are not in the checkout the session started in."
            }
            LineCounts::Known => "No line counts: git has none for these files.",
            LineCounts::Unread => "No line counts: git did not answer.",
            LineCounts::NotAsked => "No line counts: git was not asked.",
        }),
    })
}

/// The last `n` parts of a path.
fn tail(parts: &[String], n: usize) -> String {
    parts[parts.len() - n..].join("/")
}

/// How each path is written, longest first, each shorter than the one before
/// and all ending in the file's name: from the session's folder (else with
/// `~`, else whole), then with fewer and fewer folders after a `…/`, then for
/// a file with namesakes the one folder that tells it apart. No form of one
/// file is also another's.
pub fn names(paths: &[&str], cwd: &Path) -> Vec<Vec<String>> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    // What cannot be drawn in a cell of its own is no part of a name.
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| if c.is_control() { '?' } else { c })
            .collect()
    };
    let parts_of = |p: &Path| -> Vec<String> {
        p.components()
            .filter(|c| !matches!(c, Component::RootDir))
            .map(|c| clean(&c.as_os_str().to_string_lossy()))
            .collect()
    };
    let all: Vec<Vec<String>> = paths.iter().map(|p| parts_of(Path::new(p))).collect();
    let mut ends: HashMap<String, usize> = HashMap::new();
    // By name: how many files have it, and how many of them each folder.
    let mut namesakes: HashMap<&str, (usize, HashMap<&str, usize>)> = HashMap::new();
    for parts in &all {
        for n in 1..=parts.len() {
            *ends.entry(tail(parts, n)).or_default() += 1;
        }
        if let Some(name) = parts.last() {
            let of = namesakes.entry(name).or_default();
            of.0 += 1;
            let folders: HashSet<&str> = parts[..parts.len() - 1].iter().map(|f| &**f).collect();
            for f in folders {
                *of.1.entry(f).or_default() += 1;
            }
        }
    }
    let form = |(i, path): (usize, &&str)| {
        let (path, parts) = (Path::new(path), &all[i]);
        let whole = || clean(&path.to_string_lossy());
        let Some(name) = parts.last() else {
            return vec![whole()];
        };
        let inside = |of: &Path| {
            let rel = path.strip_prefix(of).ok().map(parts_of);
            rel.filter(|r| !r.is_empty() && !of.as_os_str().is_empty())
        };
        let (full, shown) = match (inside(cwd), home.as_deref().map(Path::new).and_then(inside)) {
            (Some(rel), _) => (rel.join("/"), rel.len()),
            (None, Some(rel)) => (format!("~/{}", rel.join("/")), rel.len()),
            (None, None) => (whole(), parts.len()),
        };
        let mut out = vec![full];
        let mut push = |s: String| {
            if out
                .last()
                .is_some_and(|l| s.chars().count() < l.chars().count())
            {
                out.push(s);
            }
        };
        for n in (1..shown).rev() {
            let end = tail(parts, n);
            if ends[&end] == 1 {
                push(format!("…/{end}"));
            }
        }
        let (files, holding) = &namesakes[name.as_str()];
        if *files > 1 {
            let folders = parts[parts.len() - shown..parts.len() - 1].iter().rev();
            // Not the folder it is in: that form stands above already.
            if let Some(own) = folders.skip(1).find(|f| holding[f.as_str()] == 1) {
                push(format!("…/{own}/…/{name}"));
            }
        }
        out
    };
    paths.iter().enumerate().map(form).collect()
}

/// Made-up sessions of the page's tests, here, in the TUI's and in the pane's.
#[cfg(test)]
pub(crate) mod tests_support {
    use crate::advisor::rules::fixtures::{prompt, response, tool};
    use crate::advisor::rules::witness::bash;
    use crate::files::LineCounts;
    use crate::metrics::Pricing;
    use crate::ui::State;
    use std::path::Path;

    /// The time of second `sec` in turn `n`.
    pub fn at(n: usize, sec: usize) -> String {
        format!("2026-01-01T{}:{:02}:{sec:02}.000Z", 10 + n / 60, n % 60)
    }

    /// `turns` turns of a session in `/p`; `more` adds to one.
    pub fn session(turns: usize, more: impl Fn(&mut State, usize)) -> State {
        let mut s = State::new(Pricing::bundled());
        s.session.alive = true;
        s.session.cwd = "/p".into();
        for t in 1..=turns {
            s.apply(&prompt(&at(t, 0)));
            more(&mut s, t);
            s.apply(&response(&format!("m{t}"), &at(t, 50), 5, 500, 50_000));
        }
        s.now_ms = crate::metrics::cost::parse_ts_ms(&at(turns + 1, 0)).unwrap();
        s.clock_override = true;
        s
    }

    /// One call of `name` on `/p/<path>` in turn `t` with a result of `tokens`.
    pub fn touch(s: &mut State, t: usize, name: &str, path: &str, tokens: usize) {
        let id = format!("c{}", s.tools.calls.len());
        let path = match path.starts_with('/') {
            true => path.to_string(),
            false => format!("/p/{path}"),
        };
        let sec = 10 + s.tools.calls.len() % 40;
        for l in tool(&id, &at(t, sec), name, &path, tokens * 4) {
            s.apply(&l);
        }
    }

    /// The lines the drawing has for its five changed files.
    const LINES: [(&str, u64, u64); 5] = [
        ("src/state.rs", 142, 38),
        ("src/hooks.rs", 88, 51),
        ("tests/hooks.rs", 120, 0),
        ("docs/hooks.md", 14, 2),
        ("src/main.rs", 9, 4),
    ];

    fn drawn(root: &str) -> State {
        let mut s = session(9, |s, t| {
            let touch = |s: &mut State, name: &str, path: &str, tokens| {
                touch(s, t, name, &format!("{root}{path}"), tokens)
            };
            match t {
                1 => {
                    for f in [
                        "src/hooks.rs",
                        "src/hooks.rs",
                        "docs/metrics.md",
                        "src/tail.rs",
                    ] {
                        touch(s, "Read", f, 900);
                    }
                    for f in ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "Cargo.toml"] {
                        touch(s, "Read", f, 300);
                    }
                }
                2 => {
                    for f in ["src/state.rs", "docs/hooks.md", "src/main.rs"] {
                        touch(s, "Edit", f, 10);
                    }
                    touch(s, "Read", "src/a.rs", 300);
                }
                3 => bash(
                    s,
                    "tests",
                    &at(t, 45),
                    "cargo test",
                    "3 passed, 0 failed",
                    "",
                ),
                4..=8 => {
                    touch(s, "Read", "src/state.rs", 1_200);
                    if t < 6 {
                        touch(s, "Read", "docs/metrics.md", 900);
                        touch(s, "Read", "src/tail.rs", 900);
                        touch(s, "Read", "src/hooks.rs", 900);
                    }
                    if t == 6 {
                        for f in ["src/main.rs", "README.md", "src/lib.rs"] {
                            touch(s, "Read", f, 300);
                        }
                    }
                }
                _ => {
                    touch(s, "Read", "src/state.rs", 22_000);
                    touch(s, "Edit", "src/hooks.rs", 10);
                    touch(s, "Edit", "docs/hooks.md", 10);
                    touch(s, "Write", "tests/hooks.rs", 10);
                    touch(s, "Edit", "src/main.rs", 10);
                }
            }
        });
        let lines = LINES.map(|(p, a, d)| (format!("{root}{p}"), a, d));
        s.files.apply_numstat(Path::new("/p"), &lines);
        s
    }

    /// The drawing's session: twelve files read, `src/state.rs` six times and
    /// once with 22k tokens in turn 9, five changed, three edits of source
    /// since the tests passed.
    pub fn drawing() -> State {
        drawn("")
    }

    /// The same outside a repository.
    pub fn edits() -> State {
        let mut s = drawing();
        s.files.apply_numstat(Path::new("/p"), &[]);
        s.files.counts = LineCounts::NoRepo;
        for f in s.files.files.values_mut() {
            f.is_same = false;
        }
        s
    }

    /// The same far down in a tree, with three files of one name.
    pub fn long() -> State {
        let root = "packages/server/internal/platform/observability/";
        let mut s = drawn(root);
        for (i, dir) in ["ingest/reader", "export/reader", "reader"]
            .iter()
            .enumerate()
        {
            for _ in 0..5 - i {
                touch(&mut s, 9, "Read", &format!("{root}{dir}/handler.rs"), 6_000);
            }
        }
        for f in ["src/lib.rs", "/srv/shared/settings/handler.rs"] {
            touch(&mut s, 9, "Edit", f, 10);
        }
        s
    }

    /// Nothing stands out.
    pub fn calm() -> State {
        let mut s = session(3, |s, t| match t {
            1 => {
                for _ in 0..2 {
                    touch(s, t, "Read", "src/a.rs", 700);
                }
                touch(s, t, "Read", "src/b.rs", 700);
            }
            2 => touch(s, t, "Edit", "src/a.rs", 10),
            _ => touch(s, t, "Read", "src/a.rs", 700),
        });
        s.files
            .apply_numstat(Path::new("/p"), &[("src/a.rs".into(), 0, 7)]);
        s
    }

    /// Two files changed and a third only read: both tables show all theirs.
    pub fn few() -> State {
        let mut s = session(1, |s, t| {
            for _ in 0..3 {
                touch(s, t, "Read", "src/a.rs", 700);
            }
            touch(s, t, "Edit", "src/b.rs", 10);
            touch(s, t, "Edit", "src/c.rs", 10);
        });
        let lines = [("src/b.rs".into(), 9, 2), ("src/c.rs".into(), 4, 0)];
        s.files.apply_numstat(Path::new("/p"), &lines);
        s
    }

    /// Before the first file.
    pub fn empty() -> State {
        session(1, |_, _| {})
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use crate::advisor::rules::token::Rereads;
    use crate::advisor::rules::witness;
    use crate::advisor::Rule;
    use crate::transcript::Line;

    fn fixture(name: &str) -> State {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    /// Every fixture, every witness and the made-up sessions.
    fn sessions() -> Vec<(String, State)> {
        let names = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"];
        let mut all: Vec<(String, State)> =
            names.iter().map(|n| (n.to_string(), fixture(n))).collect();
        all.extend(witness::all().into_iter().map(|(n, s)| (n.to_string(), s)));
        for (name, s) in [
            ("drawing", drawing()),
            ("edits", edits()),
            ("long", long()),
            ("calm", calm()),
            ("few", few()),
            ("empty", empty()),
        ] {
            all.push((name.into(), s));
        }
        all
    }

    /// `src/a.rs 6 22k in one read`, the full name first.
    fn told(s: &Section) -> Vec<String> {
        let row = |r: &Row| {
            let value = r.value.map_or("—".into(), |v| v.to_string());
            let mark = if r.marked { "◆ " } else { "" };
            format!("{mark}{} {value} {}", r.names[0], r.note)
        };
        s.rows.iter().map(row).collect()
    }

    #[test]
    fn the_page_is_the_drawings() {
        let p = page(&drawing());
        let tip = p.tip.as_ref().unwrap();
        assert_eq!(
            format!("{}{}", tip.names[0], tip.said),
            "src/state.rs was read 6 times"
        );
        assert_eq!(tip.why, "One read alone took about 22k tokens, in turn 9.");
        assert_eq!(tip.next, "ask Claude to read only the lines it needs.");
        let b = &tip.button;
        assert_eq!(
            (b.label.as_str(), b.short, b.kind),
            ("Put the prompt in the box", "Put in the box", Press::Fill)
        );
        assert!(
            b.text
                .starts_with("You already have src/state.rs in context"),
            "{}",
            b.text
        );
        let read = p.read.as_ref().unwrap();
        assert_eq!((read.title, read.unit), ("Read most often", "Reads"));
        assert_eq!(
            told(read),
            [
                "◆ src/state.rs 6 ≈22k in one read",
                "src/hooks.rs 4 ",
                "docs/metrics.md 3 never changed",
                "src/tail.rs 3 never changed",
            ]
        );
        assert_eq!(
            read.rest.as_deref(),
            Some("8 more files, read once or twice")
        );
        assert_eq!((read.rows[0].share, read.rows[2].share), (1.0, 0.5));
        let changed = p.changed.as_ref().unwrap();
        assert_eq!(
            (changed.title, changed.unit, changed.note),
            ("Changed most", "Lines", "Added, removed")
        );
        assert_eq!(
            told(changed),
            [
                "src/state.rs 180 +142  −38",
                "src/hooks.rs 139 +88  −51",
                "tests/hooks.rs 120 +120",
                "docs/hooks.md 16 +14  −2",
                "src/main.rs 13 +9  −4",
            ]
        );
        assert_eq!((&changed.rest, changed.why, &p.more), (&None, None, &None));
        assert_eq!(p.untested.as_deref(), Some("3 edits are not tested yet"));
        assert_eq!(p.empty, None);
    }

    #[test]
    fn nothing_stands_out_leaves_the_block_out() {
        for (name, s) in [("calm", calm()), ("d", fixture("d"))] {
            let p = page(&s);
            assert_eq!(p.tip, None, "{name}");
            let read = p.read.unwrap();
            assert!(!read.rows.is_empty(), "{name}");
            assert!(read.rows.iter().all(|r| !r.marked), "{name}");
        }
        let changed = page(&calm()).changed.unwrap();
        assert_eq!(told(&changed), ["src/a.rs 7 −7"]);
    }

    #[test]
    fn the_page_and_the_coach_name_the_same_file() {
        let mut all = sessions();
        // Two candidates at once, and one that has too few reads for a row.
        let mut two = drawing();
        for _ in 0..7 {
            touch(&mut two, 9, "Read", "src/zz.rs", 100);
        }
        all.push(("two".into(), two));
        let mut churn = witness::a04_churn();
        for i in 0..6 {
            for _ in 0..4 {
                touch(&mut churn, 1, "Read", &format!("src/more{i}.rs"), 100);
            }
        }
        all.push(("churn".into(), churn));
        let mut tips = 0;
        for (name, s) in all {
            let coach = Rereads.evaluate(&s);
            let p = page(&s);
            assert_eq!(p.tip.is_some(), coach.is_some(), "{name}");
            let marked: Vec<Row> = p
                .read
                .into_iter()
                .flat_map(|r| r.rows)
                .filter(|r| r.marked)
                .collect();
            let (Some(tip), Some(coach)) = (p.tip, coach) else {
                assert!(marked.is_empty(), "{name}");
                continue;
            };
            tips += 1;
            assert_eq!(marked.len(), 1, "{name}");
            assert_eq!(marked[0].names, tip.names, "{name}");
            let file = tip.names[0].rsplit('/').next().unwrap();
            assert!(
                coach.headline.starts_with(file),
                "{name}: {}",
                coach.headline
            );
            let prompt = coach.fix_prompt.unwrap();
            assert_eq!(
                tip.button.text.replace(&tip.names[0], file),
                prompt,
                "{name}"
            );
        }
        assert!(tips >= 5, "{tips}");
    }

    #[test]
    fn without_a_big_read_no_size_is_named() {
        let reads = |tokens: usize| {
            session(1, |s, t| {
                for _ in 0..3 {
                    touch(s, t, "Read", "src/a.rs", tokens);
                }
            })
        };
        let mut cleared = reads(9_000);
        for c in &mut cleared.tools.calls {
            c.cleared = true;
        }
        let mut open = reads(4_999);
        open.apply(&tool_line("late", "/p/src/a.rs"));
        for s in [reads(4_999), cleared, open] {
            let text = serde_json::to_string(&page(&s)).unwrap();
            assert!(!text.contains('≈') && !text.contains("took"), "{text}");
            assert!(
                text.contains("There was no edit between the last 3 reads."),
                "{text}"
            );
        }
        let text = serde_json::to_string(&page(&reads(5_000))).unwrap();
        assert!(text.contains("≈5k in one read"), "{text}");
        assert!(text.contains("took about 5k tokens, in turn 1."), "{text}");
        for big in [reads(9_600), reads(31_000), reads(150_000)] {
            let note = &page(&big).read.unwrap().rows[0].note;
            assert!(
                note.starts_with('≈') && note.chars().count() <= 16,
                "{note}"
            );
        }
        let churn = page(&witness::a04_churn()).tip.unwrap();
        assert_eq!(
            churn.why,
            "Claude read it again between its own edits, twice."
        );
        assert_eq!(
            churn.next,
            "ask Claude to trust the result of its own edits."
        );
    }

    /// A read that has no result yet.
    fn tool_line(id: &str, path: &str) -> Line {
        crate::advisor::rules::fixtures::tool(id, &at(1, 40), "Read", path, 0)[0].clone()
    }

    #[test]
    fn a_commands_read_counts_for_the_file_it_names() {
        let mut s = session(1, |s, t| touch(s, t, "Read", "src/a.rs", 100));
        for i in 0..2 {
            let id = format!("cat{i}");
            for l in crate::advisor::rules::fixtures::tool(
                &id,
                &at(1, 45),
                "Bash",
                "cat src/a.rs",
                28_000,
            ) {
                s.apply(&l);
            }
        }
        assert_eq!(
            told(&page(&s).read.unwrap()),
            ["◆ src/a.rs 3 ≈7k in one read"]
        );
    }

    #[test]
    fn no_repository_sorts_by_edits_and_says_why() {
        let mut s = drawing();
        s.files.apply_numstat(Path::new("/p"), &[]);
        for (counts, why) in [
            (LineCounts::NoRepo, "this folder is not a git repository."),
            (LineCounts::NoFolder, "the session's folder is gone."),
            (
                LineCounts::Elsewhere,
                "these files are not in the checkout the session started in.",
            ),
            (LineCounts::Known, "git has none for these files."),
            (LineCounts::Unread, "git did not answer."),
            (LineCounts::NotAsked, "git was not asked."),
        ] {
            s.files.counts = counts;
            let c = page(&s).changed.unwrap();
            assert_eq!((c.unit, c.note), ("Edits", ""));
            assert_eq!(c.why.unwrap(), format!("No line counts: {why}"));
            assert_eq!(
                told(&c),
                [
                    "docs/hooks.md 2 ",
                    "src/main.rs 2 ",
                    "src/hooks.rs 1 ",
                    "src/state.rs 1 ",
                    "tests/hooks.rs 1 "
                ]
            );
        }
        let b = page(&fixture("b")).changed.unwrap();
        assert_eq!(b.why, Some("No line counts: the session's folder is gone."));
    }

    #[test]
    fn a_file_without_a_count_says_so_and_comes_last() {
        let mut s = drawing();
        touch(&mut s, 9, "Edit", "src/new.rs", 10);
        s.files.apply_numstat(
            Path::new("/p"),
            &[("src/state.rs".into(), 0, 0), ("src/main.rs".into(), 2, 0)],
        );
        let c = page(&s).changed.unwrap();
        assert_eq!(
            told(&c)[..3],
            [
                "src/main.rs 2 +2",
                "src/state.rs 0 no change",
                "docs/hooks.md — no line count"
            ]
        );
        assert_eq!(c.rest.as_deref(), Some("1 more file changed"));
        assert_eq!((c.rows[1].share, c.rows[2].share), (0.0, 0.0));
    }

    fn all_names(paths: &[&str], cwd: &str) -> Vec<Vec<String>> {
        let all = names(paths, Path::new(cwd));
        for (p, forms) in paths.iter().zip(&all) {
            let file = p.rsplit('/').next().unwrap();
            for f in forms {
                assert!(f.ends_with(file), "{p}: {f}");
            }
            for two in forms.windows(2) {
                assert!(two[1].chars().count() < two[0].chars().count(), "{forms:?}");
            }
        }
        let mut seen = HashSet::new();
        for f in all.iter().flatten() {
            assert!(seen.insert(f), "{f} names two files: {all:?}");
        }
        all
    }

    #[test]
    fn long_paths_keep_the_file_name() {
        let deep = "/p/packages/server/internal/reader.rs";
        assert_eq!(
            all_names(&[deep], "/p"),
            [[
                "packages/server/internal/reader.rs",
                "…/server/internal/reader.rs",
                "…/internal/reader.rs",
                "…/reader.rs"
            ]]
        );
        // One folder that is shorter than the `…`: nothing gained.
        assert_eq!(all_names(&["/p/a/x.rs"], "/p"), [["a/x.rs"]]);
        assert_eq!(names(&["/p/a\nb.rs"], Path::new("/p"))[0], ["a?b.rs"]);
        for (_, s) in sessions() {
            let paths: Vec<&str> = s.files.files.keys().map(String::as_str).collect();
            names(&paths, &s.session.cwd);
        }
    }

    #[test]
    fn two_files_with_one_name_are_told_apart() {
        let two = all_names(&["/p/src/mod.rs", "/p/tests/mod.rs"], "/p");
        assert_eq!(two, [["src/mod.rs"], ["tests/mod.rs"]]);
        let deep = [
            "/p/alpha/middle/common/mod.rs",
            "/p/alpha/other/common/mod.rs",
        ];
        let deep = all_names(&deep, "/p");
        assert_eq!(deep[0].last().unwrap(), "…/middle/…/mod.rs");
        assert_eq!(deep[1].last().unwrap(), "…/other/…/mod.rs");
        // At the root, outside the folder, and the same tail outside it.
        let far = ["/p/mod.rs", "/p/source/mod.rs", "/srv/else/source/mod.rs"];
        let far = all_names(&far, "/p");
        assert_eq!(far[0], ["mod.rs"]);
        assert_eq!(far[1], ["source/mod.rs"]);
        assert_eq!(
            far[2],
            [
                "/srv/else/source/mod.rs",
                "…/else/source/mod.rs",
                "…/else/…/mod.rs"
            ]
        );
        // A folder each namesake has somewhere tells none apart.
        let same = ["/p/x/bbbbbb/cc/m", "/p/bbbbbb/x/cc/m", "/p/qq/x/cc/m"];
        all_names(&same, "/p");
        assert_eq!(all_names(&["/a/b.rs"], "")[0], ["/a/b.rs", "…/b.rs"]);
    }

    /// The number a counted line starts with.
    fn number(line: &Option<String>) -> usize {
        let n = line.as_deref().and_then(|l| l.split(' ').next());
        n.map_or(0, |n| n.parse().unwrap())
    }

    #[test]
    fn every_file_is_on_the_page_or_behind_a_press() {
        for (name, s) in sessions() {
            let p = page(&s);
            let files = &s.files.files;
            if files.is_empty() {
                assert!(p.empty.is_some(), "{name}");
                continue;
            }
            let (read, changed) = (p.read.as_ref(), p.changed.as_ref());
            let count = |s: Option<&Section>| s.map_or(0, |s| s.rows.len() + number(&s.rest));
            assert_eq!(
                count(read),
                files.values().filter(|f| f.reads > 0).count(),
                "{name}"
            );
            assert_eq!(
                count(changed),
                files.values().filter(|f| f.edited()).count(),
                "{name}"
            );
            let lines = [
                read.and_then(|r| r.rest.clone()),
                changed.and_then(|r| r.rest.clone()),
                p.more.clone(),
            ];
            assert!(lines.iter().any(Option::is_some), "{name}: a line to press");
            let neither = files
                .values()
                .filter(|f| f.reads == 0 && !f.edited())
                .count();
            let more = p.more.as_deref().unwrap_or("");
            match more.ends_with("touched in all") {
                true => assert_eq!((number(&p.more), neither), (files.len(), 0), "{name}"),
                false => assert_eq!(number(&p.more), neither, "{name}"),
            }
        }
    }

    #[test]
    fn the_counted_lines_are_english() {
        let rest = |reads: &[usize], alone| read_rest(reads, alone).unwrap();
        assert_eq!(rest(&[1], false), "1 more file, read once");
        assert_eq!(rest(&[1, 1], true), "2 files, read once");
        assert_eq!(rest(&[2, 1, 1], false), "3 more files, read once or twice");
        assert_eq!(rest(&[2], false), "1 more file, read twice");
        assert_eq!(rest(&[4, 1], false), "2 more files, read up to 4 times");
        assert_eq!(read_rest(&[], false), None);
        let mut s = session(1, |s, t| touch(s, t, "Edit", "src/a.rs", 1));
        assert_eq!(page(&s).more.as_deref(), Some("1 file touched in all"));
        s.apply(&Line::parse(r#"{"type":"user","timestamp":"2026-01-01T10:01:55Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"x","content":"x"}]},"toolUseResult":{"stdout":"","stderr":"","interrupted":false,"staleReadFileStateHint":"[This command modified 1 file you've previously read: src/z.rs]"}}"#).unwrap());
        assert_eq!(page(&s).more.as_deref(), Some("1 more file touched"));
    }

    #[test]
    fn never_changed_is_true() {
        let never = |change: &dyn Fn(&mut State)| {
            let mut s = session(1, |s, t| {
                for _ in 0..3 {
                    touch(s, t, "Read", "src/a.rs", 10);
                }
            });
            s.files.apply_numstat(Path::new("/p"), &[]);
            change(&mut s);
            page(&s)
                .read
                .unwrap()
                .rows
                .iter()
                .any(|r| r.note == "never changed")
        };
        assert!(never(&|_| {}));
        // Not without git's word: a log grows.
        let mut unasked = session(1, |s, t| {
            for _ in 0..3 {
                touch(s, t, "Read", "build.log", 10);
            }
        });
        for counts in [LineCounts::NoRepo, LineCounts::Known] {
            unasked.files.counts = counts;
            assert_eq!(page(&unasked).read.unwrap().rows[0].note, "");
        }
        assert!(!never(&|s| touch(s, 1, "Edit", "src/a.rs", 1)));
        assert!(!never(&|s| s
            .files
            .apply_numstat(Path::new("/p"), &[("src/a.rs".into(), 1, 0)])));
        let line = |text: &str| Line::parse(text).unwrap();
        let ide = r#"{"type":"attachment","timestamp":"t","attachment":{"type":"edited_text_file","filename":"/p/src/a.rs","snippet":"x"}}"#;
        let command = |field: &str| {
            format!(
                r#"{{"type":"user","timestamp":"2026-01-01T10:01:55Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"x","content":"x"}}]}},"toolUseResult":{{"stdout":"","stderr":"","interrupted":false,{field}}}}}"#
            )
        };
        let hint = command(
            r#""staleReadFileStateHint":"[This command modified 1 file you've previously read: src/a.rs]""#,
        );
        let diff = command(r#""bashEditDiff":{"changedFiles":["/p/src/a.rs"]}"#);
        for change in [ide, &hint, &diff] {
            assert!(!never(&|s| s.apply(&line(change))), "{change}");
            // Nor after a compaction, which starts the counters over.
            assert!(!never(&|s| {
                s.apply(&line(change));
                s.files.boundary();
            }));
        }
    }

    #[test]
    fn a_document_is_no_untested_edit() {
        let mut s = session(1, |s, t| touch(s, t, "Edit", "docs/a.md", 1));
        assert_eq!(page(&s).untested, None);
        touch(&mut s, 1, "Edit", "src/a.rs", 1);
        assert_eq!(
            page(&s).untested.as_deref(),
            Some("1 edit is not tested yet")
        );
        assert_eq!(s.edits_since_check(), 1);
    }

    #[test]
    fn empty_state() {
        let p = page(&empty());
        assert_eq!(p.empty, Some("Claude has not opened a file yet."));
        assert_eq!(
            (p.tip, p.read, p.changed, p.more, p.untested),
            (None, None, None, None, None)
        );
    }
}
