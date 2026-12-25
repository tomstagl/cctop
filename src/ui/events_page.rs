//! The Events page's geometry and its rows (#92), from [`crate::events_page`]:
//! the tool calls of each turn with the failed ones in colour, a line from a
//! turn down to what happened in it ([`super::timeline`]), what else is open
//! and the next step. Under 60 columns there are no lines, up to 99 the next
//! step stands under the chart, from 100 beside it; with nothing open the page
//! is always stacked. In a long session several turns share a bar.
//! `plugin/hooks/views/events-page.tsx` is the twin of this file, row for row;
//! the buttons and the row under them are the pane's alone, because here keys
//! do what they do.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::coach_page::{line_of, spared, wrap, Block};
use super::files_page::{chars, wrapped};
use super::overview_view::role_color;
use super::timeline::{self, Note, Paint, Part, Scale};
use crate::advisor::Run;
use crate::events_page::{Calls, EventsPage, Happened, Next, Stand};
use crate::theme::Theme;
use crate::ui::overview_page::Form;

/// A mark and a blank, before a name.
const MARK: usize = 2;
/// The cells between the two columns.
const GAP: usize = 3;
/// Between a name and what is said of it in the same row.
const APART: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells of the chart and its notes.
    pub t: usize,
    /// Those of what else is open and of the next step.
    pub words: usize,
    /// The rows of the bars.
    pub rows: usize,
}

pub fn layout(p: &EventsPage, columns: u16) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = match Form::of(columns) {
        // Nothing to put beside the chart.
        Form::Beside if p.next.is_none() => Form::Stacked,
        form => form,
    };
    let beside = (35 + inner.saturating_sub(98) / 4).min(57);
    let (t, words) = match form {
        Form::Beside => (inner - beside - GAP, beside),
        _ => (inner, inner),
    };
    Layout {
        form,
        t,
        words,
        rows: if form == Form::Narrow { 4 } else { 7 },
    }
}

/// A turn's bar: the calls that failed on top of the others.
fn parts(turns: &[Calls]) -> Vec<Vec<Part>> {
    let of = |t: &Calls| {
        let rest = t.calls.saturating_sub(t.solved + t.open);
        [
            (rest, Paint::Rest),
            (t.solved, Paint::Solved),
            (t.open, Paint::Open),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, paint)| Part {
            value: n as f64,
            paint,
        })
        .collect()
    };
    turns.iter().map(of).collect()
}

/// A failure that was made good has the same mark in grey and says `solved`.
fn mark(s: Stand) -> (char, Role) {
    match s {
        Stand::Open => ('✗', Role::Crit),
        Stand::Solved => ('✗', Role::Dim),
        Stand::Fixed => ('✓', Role::Ok),
    }
}

/// With the turn, where no bar says it: in front where another one follows.
fn with_turn(said: &str, turn: usize) -> String {
    match said.contains("in turn ") {
        true => format!("turn {turn}, {said}"),
        false => format!("{said}, turn {turn}"),
    }
}

struct Draw<'t> {
    t: &'t Theme,
    p: &'t EventsPage,
    l: Layout,
    s: Scale,
}

impl Draw<'_> {
    fn put(&self, b: &mut Block, row: usize, x: usize, text: &str, style: Style) {
        b.put(row, x, &self.t.coach_text(text), style);
    }

    fn fg(&self) -> Style {
        Style::default().fg(self.t.fg)
    }

    fn bold(&self) -> Style {
        self.fg().add_modifier(Modifier::BOLD)
    }

    fn words(&self, b: &mut Block, x: usize, w: usize, text: &str, style: Style) {
        for text in wrapped(text, w) {
            let row = b.row();
            self.put(b, row, x, &text, style);
        }
    }

    fn caption(&self, b: &mut Block) {
        let Some(c) = &self.p.caption else { return };
        let said = match self.s.per {
            1 => c.one.map(String::from),
            n => c.shared.map(|s| s.replace("{n}", &n.to_string())),
        };
        let keys = c.keys.iter().map(|k| match k.paint {
            "open" => (Paint::Open, k.words),
            _ => (Paint::Solved, k.words),
        });
        let keys: Vec<(Paint, [&str; 2])> = keys.collect();
        b.rows
            .extend(timeline::caption(self.t, &said, &keys, self.l.t).rows);
    }

    fn notes<'h>(&self, all: &[&'h Happened]) -> Vec<Note<'h>> {
        let of = |h: &&'h Happened| {
            let (glyph, role) = mark(h.state);
            Note {
                turn: h.turn,
                names: &h.names,
                said: match self.s.per {
                    1 => h.said.to_vec(),
                    _ => h.said.iter().map(|s| with_turn(s, h.turn)).collect(),
                },
                mark: (glyph, role),
                line: match h.state {
                    Stand::Open => role,
                    _ => Role::Dim,
                },
            }
        };
        all.iter().map(of).collect()
    }

    fn chart(&self, b: &mut Block) {
        let (p, l) = (self.p, &self.l);
        self.words(b, 0, l.t, &p.headline, self.bold());
        self.caption(b);
        let is_narrow = l.form == Form::Narrow;
        if !is_narrow {
            b.row();
        }
        let bold: Vec<usize> = p.notes.iter().map(|n| n.turn).collect();
        let bars = timeline::bars(self.t, &parts(&p.turns), &bold, self.s, l.t, l.rows);
        b.rows.extend(bars.rows);
        let all: Vec<&Happened> = p.notes.iter().collect();
        let (mut lined, mut others) = match is_narrow {
            true => (Vec::new(), all),
            false => (all, Vec::new()),
        };
        // A name that no place beside a line has the room for has rows of its
        // own, and says its turn itself.
        while let Some(i) = timeline::first_cut(&self.notes(&lined), self.s, l.t) {
            others.push(lined.remove(i));
        }
        if lined.is_empty() && !others.is_empty() {
            b.row();
        }
        b.rows
            .extend(timeline::notes(self.t, &self.notes(&lined), self.s, l.t).rows);
        others.sort_by_key(|h| p.notes.iter().position(|x| std::ptr::eq(x, *h)));
        for h in others {
            self.below(b, h, l.t);
        }
    }

    /// Without a line: the name, and what is said with its turn below it.
    fn below(&self, b: &mut Block, h: &Happened, w: usize) {
        let w = w.saturating_sub(MARK).max(1);
        let row = b.row();
        self.mark(b, row, h.state);
        let whole = h.names.iter().find(|n| chars(n) <= w);
        for (i, text) in wrapped(whole.unwrap_or(&h.names[0]), w).iter().enumerate() {
            let row = if i == 0 { row } else { b.row() };
            self.put(b, row, MARK, text, self.bold());
        }
        self.words(b, MARK, w, &with_turn(&h.said[0], h.turn), self.t.dim());
    }

    fn mark(&self, b: &mut Block, row: usize, s: Stand) {
        let (glyph, role) = mark(s);
        let style = timeline::role_mark(self.t, role);
        self.put(b, row, 0, &glyph.to_string(), style);
    }

    /// One of the further open ones: in one row where that has the room.
    fn also(&self, b: &mut Block, h: &Happened) {
        let name = &h.names[0];
        let at = MARK + chars(name) + APART;
        let said = h.said.iter().map(|s| with_turn(s, h.turn));
        match { said }.find(|s| at + chars(s) <= self.l.words) {
            Some(said) => {
                let row = b.row();
                self.mark(b, row, h.state);
                self.put(b, row, MARK, name, self.bold());
                self.put(b, row, at, &said, self.t.dim());
            }
            None => self.below(b, h, self.l.words),
        }
    }

    fn next(&self, b: &mut Block, next: &Next) {
        let run = |text: &str, bold| Run {
            text: text.into(),
            bold,
        };
        let runs = [run("Next:", true), run(&format!(" {}", next.text), false)];
        for runs in wrap(&runs, self.l.words.max(1), usize::MAX) {
            let (row, mut x) = (b.row(), 0);
            for r in runs {
                let accent = Style::default()
                    .fg(role_color(self.t, Role::Accent))
                    .add_modifier(Modifier::BOLD);
                let style = if r.bold { accent } else { self.fg() };
                self.put(b, row, x, &r.text, style);
                x += chars(&r.text);
            }
        }
    }

    /// What else is open, how many have no row, and the next step; a blank row
    /// before the first and the last.
    fn rest(&self, b: &mut Block) {
        let (p, w) = (self.p, self.l.words);
        if !p.also.is_empty() || p.more.is_some() {
            b.row();
        }
        for h in &p.also {
            self.also(b, h);
        }
        if let Some(more) = &p.more {
            self.words(b, MARK, w.saturating_sub(MARK), more, self.t.dim());
        }
        if let Some(next) = &p.next {
            b.row();
            self.next(b, next);
        }
    }

    fn rows(&self) -> Vec<Vec<(char, Style)>> {
        let (p, l) = (self.p, &self.l);
        let mut left = Block::new(l.t);
        if l.form != Form::Narrow {
            left.row();
        }
        if let Some(text) = p.empty {
            let row = left.row();
            self.put(&mut left, row, 0, &"─".repeat(l.t), self.t.dim());
            self.words(&mut left, 0, l.t, text, self.t.dim());
            return left.rows;
        }
        self.chart(&mut left);
        if l.form != Form::Beside {
            self.rest(&mut left);
            return left.rows;
        }
        // Its own blank row is the page's first.
        let mut right = Block::new(l.words);
        self.rest(&mut right);
        left.beside(right, GAP)
    }
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &EventsPage, columns: u16) -> Vec<Line<'a>> {
    let l = layout(p, columns);
    let s = timeline::shared(p.turns.len(), l.t);
    let rows = Draw { t, p, l, s }.rows();
    rows.into_iter().map(line_of).collect()
}

/// The `height` rows from `top` on, and the largest `top`: with too few for
/// the page the blank ones go first.
pub fn page_rows_at<'a>(
    t: &Theme,
    p: &EventsPage,
    columns: u16,
    height: usize,
    top: usize,
) -> (Vec<Line<'a>>, usize) {
    let rows = spared(page_rows(t, p, columns), height);
    let max = rows.len().saturating_sub(height);
    let from = top.min(max);
    (rows.into_iter().skip(from).take(height).collect(), max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness::bash;
    use crate::events_page::page;
    use crate::events_page::tests_support::*;
    use crate::files_page::tests_support::{at, session};
    use crate::theme::Caps;
    use crate::ui::State;

    const WIDTHS: [u16; 6] = [46, 50, 62, 80, 105, 190];

    fn dark(caps: Caps) -> Theme {
        Theme::bundled("default-dark").unwrap().for_caps(caps)
    }

    fn all() -> Vec<(&'static str, State)> {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let info = crate::ui::state::SessionInfo::from_fixture(&path);
        let mut all = made_up();
        all.push(("b", crate::load::state_from(&path, info)));
        all
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &EventsPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &EventsPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    #[test]
    fn layout_fits_every_width() {
        let (with, without) = (page(&drawing()), page(&none()));
        for w in 1..=300u16 {
            let inner = (w as usize).saturating_sub(2).max(1);
            for p in [&with, &without] {
                let l = layout(p, w);
                match l.form {
                    Form::Beside => assert_eq!(l.words + GAP + l.t, inner, "{w}: {l:?}"),
                    _ => assert_eq!((l.t, l.words), (inner, inner), "{w}: {l:?}"),
                }
                page_rows(&dark(Caps::full()), p, w);
            }
        }
        assert_eq!(
            [59, 60, 99, 100].map(|w| layout(&with, w).form),
            [Form::Narrow, Form::Stacked, Form::Stacked, Form::Beside]
        );
        assert_eq!(layout(&without, 100).form, Form::Stacked);
        assert_eq!(
            rows(&with, 62)[2],
            " Tool calls in each turn. ██ failed, solved ██ failed, open"
        );
    }

    /// The drawing's session is made up; the real sentences of every state
    /// have the row it gives them.
    #[test]
    fn every_sentence_fits_at_62_columns() {
        let whole = |rows: &[String], text: &str| {
            let n = rows.iter().filter(|r| r.contains(text)).count();
            assert_eq!(n, 1, "{text}: {rows:#?}");
        };
        const REJECTED: &str = "Exit code 1 ! [rejected] main (fetch first)";
        for (cmd, out, is_test) in [
            ("git push", REJECTED, false),
            ("cargo test --workspace", FAILED, true),
            ("npm run typecheck", "Exit code 2", false),
            ("python3 load.py", "Exit code 1", false),
            ("$X", "Exit code 1", false),
        ] {
            for how in ["open", "blocked", "solved", "at once", "counted"] {
                // Turns of one, two and three digits.
                for last in [4, 14, 120] {
                    let s = session(last, |s, t| {
                        let is_first = t + 2 == last;
                        if is_first && how == "blocked" {
                            blocked(s, t, cmd);
                        } else if is_first || (how == "counted" && t < last) {
                            fails(s, t, cmd, out);
                        }
                        let fixed = match how {
                            "solved" => last,
                            "at once" => last - 2,
                            _ => return,
                        };
                        if t == fixed {
                            let out = if is_test { PASSED } else { "fine" };
                            bash(s, &format!("ok{t}"), &at(t, 55), cmd, out, "");
                        }
                    });
                    let p = page(&s);
                    let rows = rows(&p, 62);
                    whole(&rows, &p.headline);
                    for n in &p.notes {
                        whole(&rows, &n.names[0]);
                        // The longest reasons have no room beside the first bars and
                        // beside three digits: the time stays, `Next` has them.
                        let is_short = !rows.iter().any(|r| r.contains(&n.said[0]));
                        assert!(!is_short || chars(&n.said[0]) > 43, "{rows:#?}");
                        whole(&rows, &n.said[usize::from(is_short)]);
                    }
                    if let Some(next) = &p.next {
                        let all: Vec<&str> = rows.iter().map(|r| r.trim()).collect();
                        assert!(all.join(" ").contains(&next.text), "{rows:#?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_lines_are_the_drawings() {
        let rows = rows(&page(&drawing()), 62);
        let from = rows.iter().position(|r| r.contains("╯")).unwrap() - 1;
        let want = "
                                          │   │   │
 ✗ cargo test and a helper failed ────────╯   │   │
   14:04 and 14:05, solved in turn 12         │   │
 ✓ cargo test passed, then a commit ──────────╯   │
   14:15 and 14:16                                │
 ✗ git push denied ───────────────────────────────╯
   14:19, needs your approval

 Next: ask Claude to push again, and allow it this time.";
        assert_eq!(rows[from..].join("\n"), want.trim_start_matches('\n'));
        assert_eq!(rows[0], "");
        // Headline, caption, blank, seven rows of bars and their numbers.
        assert_eq!(from, 12);
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/events-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn events_page_snapshots() {
        let mut pages: Vec<String> = Vec::new();
        for (name, s) in all() {
            let p = page(&s);
            for w in WIDTHS {
                let lines = rows(&p, w);
                for l in &lines {
                    assert!(l.chars().count() < w as usize, "{name} at {w}: {l}");
                }
                insta::assert_snapshot!(format!("events_page_{name}_{w}"), lines.join("\n"));
            }
            let page = serde_json::to_string(&p).unwrap();
            pages.push(format!("\"{name}\": {page}"));
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/events-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "events-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test events_page_snapshots"
        );
    }

    /// The view bar, the buttons and the blank row before them included.
    #[test]
    fn the_drawing_fits_30_rows() {
        let t = dark(Caps::full());
        for s in [drawing(), fifty()] {
            let p = page(&s);
            for w in 60..=99u16 {
                let n = page_rows(&t, &p, w).len();
                assert!(n + 4 <= 30, "{n} at {w}");
            }
        }
    }

    /// Whole, or cut where it says so.
    #[test]
    fn every_open_thing_with_a_row_is_whole_or_marked() {
        for s in [three(), fifty_open()] {
            let p = page(&s);
            for w in 40..=200u16 {
                let rows = rows(&p, w);
                let shown = p.notes.iter().chain(&p.also);
                let marks: usize = rows.iter().map(|r| r.matches("✗ ").count()).sum();
                assert_eq!(marks, shown.clone().count(), "{w}: {rows:#?}");
                for n in shown {
                    let name = format!("✗ {}", n.names[0]);
                    let is_whole = rows.iter().any(|r| r.contains(&name));
                    let end: String = n.names[0].chars().rev().take(6).collect();
                    let end: String = end.chars().rev().collect();
                    let is_cut = rows.iter().any(|r| r.contains('…') && r.contains(&end));
                    let is_below = rows.iter().any(|r| r.trim_start().starts_with(&end));
                    assert!(is_whole || is_cut || is_below, "{w}: {name}\n{rows:#?}");
                }
                if let Some(more) = &p.more {
                    assert!(rows.iter().any(|r| r.contains(more.as_str())), "{w}");
                }
            }
        }
    }

    #[test]
    fn a_shared_bar_names_the_turn() {
        let p = page(&long());
        let at_62 = rows(&p, 62);
        assert!(
            at_62[2].starts_with(" Tool calls, 8 turns to a bar."),
            "{at_62:#?}"
        );
        let has = |text: &str| at_62.iter().any(|r| r.contains(text));
        assert!(has("needs your approval, turn 118"), "{at_62:#?}");
        // Another turn follows: its own stands in front.
        let narrow = rows(&p, 50).join("\n");
        assert!(
            narrow.contains("turn 4, 10:04, after it failed in turn 3"),
            "{narrow}"
        );
        assert!(
            rows(&p, 190)[2].contains("Tool calls, 4 turns to a bar."),
            "{:#?}",
            rows(&p, 190)
        );
    }

    #[test]
    fn the_page_reads_without_colour() {
        let caps = Caps::full();
        let mono = dark(Caps { mono: true, ..caps });
        let p = page(&drawing());
        let got = drawn(&mono, &p, 62).join("\n");
        for glyph in ["███", "▚▚▚", "▒▒▒", "✗ git", "✓ cargo"] {
            assert!(got.contains(glyph), "{glyph}\n{got}");
        }
        assert!(got.contains("██ failed, solved ▚▚ failed, open"), "{got}");
        for (name, s) in all() {
            for n in &page(&s).notes {
                if n.state == Stand::Solved {
                    assert!(n.said.iter().all(|s| s.contains("solved")), "{name}");
                }
            }
        }
        let ascii = dark(Caps {
            ascii: true,
            ..caps
        });
        for w in WIDTHS {
            for (name, s) in all() {
                for r in drawn(&ascii, &page(&s), w) {
                    assert!(r.is_ascii(), "{name} at {w}: {r}");
                }
            }
        }
    }

    #[test]
    fn red_is_for_what_is_open() {
        let t = dark(Caps::full());
        let has_red = |s: &State| {
            let rows = page_rows(&t, &page(s), 62);
            let mut spans = rows.iter().flat_map(|l| &l.spans);
            spans.any(|s| s.style.fg == Some(role_color(&t, Role::Crit)))
        };
        assert!(has_red(&drawing()) && has_red(&one()));
        assert!(!has_red(&none()) && !has_red(&same_turn()));
    }

    #[test]
    fn the_axis_is_empty() {
        let got = rows(&page(&start()), 62);
        let axis = format!(" {}", "─".repeat(60));
        assert_eq!(got, ["", &axis, " turn 1 has not started yet"]);
        let got = rows(&page(&waiting()), 62);
        assert_eq!(got[2], " no tool calls yet");
    }
}
