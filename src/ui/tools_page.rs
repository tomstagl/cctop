//! The Tools page's geometry and its rows (#89), from [`crate::tools_page`]:
//! the bars and lines of [`super::timeline`], what to do next time, what is
//! still broken. Under 60 columns there are no lines, up to 99 the advice
//! stands under the chart, from 100 beside it; with nothing to stand there the
//! page is always stacked. `plugin/hooks/views/tools-page.tsx` is the twin of
//! this file, row for row; the buttons, the row under each and the `›` of the
//! last line are the pane's alone, because here keys do what they do.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::coach_page::{line_of, spared, wrap, Block};
use super::files_page::{chars, name, wrapped};
use super::fmt::clip;
use super::overview_view::role_color;
use super::timeline::{self, Note, Paint, Part, Scale};
use crate::advisor::Run;
use crate::theme::Theme;
use crate::tools_page::{Broken, Large, ToolsPage};
use crate::ui::overview_page::Form;

/// The longest advice, which has one row from 60 columns on.
pub const ADVICE: usize = 43;
/// `●` or `✗` and a blank, before a text.
const MARK: usize = 2;
/// `›` in the last line's last cell, and a blank before it.
const PRESS: usize = 2;
/// The cells between the two columns.
const GAP: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells of the chart and its notes.
    pub t: usize,
    /// The advice's, and what is broken's.
    pub words: usize,
    /// The rows of the bars.
    pub rows: usize,
    /// The cells of the names in front of the advice.
    pub n: usize,
}

pub fn layout(p: &ToolsPage, columns: u16) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = match Form::of(columns) {
        // Nothing to put beside the chart.
        Form::Beside if p.advice.is_none() && p.broken.is_none() => Form::Stacked,
        form => form,
    };
    let beside = (35 + inner.saturating_sub(98) / 4).min(57);
    let (t, words) = match form {
        Form::Beside => (inner - beside - GAP, beside),
        _ => (inner, inner),
    };
    let rows = p.advice.iter().flat_map(|a| &a.rows);
    let longest = rows.filter_map(|r| r.names.first()).map(|n| chars(n)).max();
    Layout {
        form,
        t,
        words,
        rows: if form == Form::Narrow { 4 } else { 6 },
        n: longest.unwrap_or(0).min(words.saturating_sub(ADVICE + 1)),
    }
}

/// A turn's bar: its large results at the bottom, all else above them.
fn parts(p: &ToolsPage) -> Vec<Vec<Part>> {
    let of = |i: usize, tokens: u64| {
        let large = p.large.iter().filter(|l| l.turn == i + 1);
        let strong: u64 = large.map(|l| l.tokens).sum();
        [
            (strong, Paint::Strong),
            (tokens.saturating_sub(strong), Paint::Rest),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, paint)| Part {
            value: n as f64,
            paint,
        })
        .collect()
    };
    p.turns.iter().enumerate().map(|(i, n)| of(i, *n)).collect()
}

struct Draw<'t> {
    t: &'t Theme,
    p: &'t ToolsPage,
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

    fn role(&self, role: Role) -> Style {
        Style::default()
            .fg(role_color(self.t, role))
            .add_modifier(Modifier::BOLD)
    }

    fn words(&self, b: &mut Block, x: usize, w: usize, text: &str, style: Style) {
        for text in wrapped(text, w) {
            let row = b.row();
            self.put(b, row, x, &text, style);
        }
    }

    /// What the bars are, and what the other colour is where one is drawn:
    /// the first form that leaves both in one row, else the key has its own.
    fn caption(&self, b: &mut Block) {
        let Some(c) = &self.p.caption else { return };
        let w = self.l.t;
        let said = match self.s.older {
            0 => c.all.map(String::from),
            n => c.folded.map(|s| s.replace("{n}", &n.to_string())),
        };
        let is_drawn = self.p.large.iter().any(|l| l.turn > self.s.older);
        let fits = said.iter().find(|s| chars(s) <= w).unwrap_or(&said[1]);
        let Some(keys) = c.key.filter(|_| is_drawn) else {
            let row = b.row();
            self.put(b, row, 0, &clip(fits, w), self.t.dim());
            return;
        };
        // A blank, `██` and a blank before the key's words.
        let one = [(0, 0), (0, 1), (1, 0), (1, 1)]
            .map(|(s, k): (usize, usize)| (&said[s], keys[k]))
            .into_iter()
            .find(|(s, k)| chars(s) + 4 + chars(k) <= w);
        let (text, key, at) = match one {
            Some((s, k)) => (s, k, chars(s) + 1),
            None => (fits, keys[0], 0),
        };
        let mut row = b.row();
        self.put(b, row, 0, &clip(text, w), self.t.dim());
        if at == 0 {
            row = b.row();
        }
        let mark = timeline::fill(self.t, Paint::Strong).to_string().repeat(2);
        let style = Style::default().fg(timeline::color(self.t, Paint::Strong));
        b.put(row, at, &mark, style);
        self.put(b, row, at + 3, key, self.t.dim());
    }

    /// `≈22k in one read`, with the turn where no bar says it.
    fn said(&self, l: &Large) -> Vec<String> {
        let has_bar = self.l.form != Form::Narrow && l.turn > self.s.older;
        let turn = match has_bar {
            true => String::new(),
            false => format!(", turn {}", l.turn),
        };
        l.size.iter().map(|s| format!("{s}{turn}")).collect()
    }

    fn chart(&self, b: &mut Block) {
        let (p, l) = (self.p, &self.l);
        self.words(b, 0, l.t, &p.headline, self.bold());
        if p.caption.is_none() {
            return;
        }
        self.caption(b);
        if l.form != Form::Narrow {
            b.row();
        }
        let turns = parts(p);
        let bold: Vec<usize> = p.large.iter().map(|l| l.turn).collect();
        let bars = timeline::bars(self.t, &turns, &bold, l.t, l.rows);
        b.rows.extend(bars.rows);
        if l.form == Form::Narrow {
            self.list(b);
            return;
        }
        let notes: Vec<Note> = p
            .large
            .iter()
            .map(|l| Note {
                turn: l.turn,
                names: &l.names,
                said: self.said(l),
                mark: ('●', Role::Dim),
            })
            .collect();
        b.rows
            .extend(timeline::notes(self.t, &notes, self.s, l.t).rows);
    }

    /// Without room for lines: each result with its turn and its advice.
    fn list(&self, b: &mut Block) {
        let w = self.l.words.saturating_sub(MARK);
        if !self.p.large.is_empty() {
            b.row();
        }
        for l in &self.p.large {
            let row = b.row();
            self.put(b, row, 0, "●", self.t.dim());
            self.put(b, row, MARK, &name(&l.names, w), self.bold());
            self.words(b, MARK, w, &self.said(l)[0], self.t.dim());
            self.words(b, MARK, w, l.advice, self.fg());
        }
    }

    fn advice(&self, b: &mut Block) {
        let l = &self.l;
        let Some(a) = self.p.advice.as_ref().filter(|_| l.form != Form::Narrow) else {
            return;
        };
        let row = b.row();
        self.put(b, row, 0, a.title, self.role(Role::Accent));
        for r in &a.rows {
            let row = b.row();
            if l.form == Form::Beside {
                self.put(b, row, 0, &name(&r.names, l.words), self.bold());
                let w = l.words.saturating_sub(MARK);
                self.words(b, MARK, w, r.text, self.fg());
            } else {
                self.put(b, row, 0, &name(&r.names, l.n), self.bold());
                self.put(b, row, l.n + 1, r.text, self.fg());
            }
        }
    }

    fn broken(&self, b: &mut Block, broken: &Broken) {
        let bold = |text: &str, bold| Run {
            text: text.into(),
            bold,
        };
        let runs = [bold(&broken.what, true), bold(&broken.said, false)];
        let w = self.l.words.saturating_sub(MARK).max(1);
        for (i, runs) in wrap(&runs, w, usize::MAX).into_iter().enumerate() {
            let row = b.row();
            if i == 0 {
                self.put(b, row, 0, "✗", self.role(Role::Crit));
            }
            let mut x = MARK;
            for r in runs {
                let style = if r.bold { self.bold() } else { self.t.dim() };
                self.put(b, row, x, &r.text, style);
                x += chars(&r.text);
            }
        }
    }

    /// What to do, what is broken, and the line to every tool; a blank row
    /// before each of them.
    fn rest(&self, b: &mut Block) {
        let has_advice = self.p.advice.is_some() && self.l.form != Form::Narrow;
        if has_advice {
            b.row();
            self.advice(b);
        }
        if let Some(broken) = &self.p.broken {
            b.row();
            self.broken(b, broken);
        }
        if let Some(table) = &self.p.table {
            b.row();
            let row = b.row();
            let w = self.l.words.saturating_sub(PRESS);
            self.put(b, row, 0, &clip(table, w), self.t.dim());
        }
    }

    fn rows(&self) -> Vec<Vec<(char, Style)>> {
        let (p, l) = (self.p, &self.l);
        let mut left = Block::new(l.t);
        if l.form != Form::Narrow {
            left.row();
        }
        if let Some(text) = p.empty {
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

/// [`page_rows`] for `height` rows.
pub fn page_rows_in<'a>(t: &Theme, p: &ToolsPage, columns: u16, height: usize) -> Vec<Line<'a>> {
    spared(page_rows(t, p, columns), height)
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &ToolsPage, columns: u16) -> Vec<Line<'a>> {
    let l = layout(p, columns);
    let s = timeline::scale(p.turns.len(), l.t);
    let rows = Draw { t, p, l, s }.rows();
    rows.into_iter().map(line_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness;
    use crate::theme::Caps;
    use crate::tools_page::page;
    use crate::tools_page::tests_support::*;
    use crate::ui::State;

    const WIDTHS: [u16; 6] = [46, 50, 62, 80, 105, 190];

    fn dark(caps: Caps) -> Theme {
        Theme::bundled("default-dark").unwrap().for_caps(caps)
    }

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    fn pages() -> Vec<(String, ToolsPage)> {
        let mut all: Vec<(String, ToolsPage)> = Vec::new();
        for n in ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"] {
            all.push((n.to_string(), page(&fixture(n))));
        }
        all.extend(witness::all().iter().map(|(n, s)| (n.to_string(), page(s))));
        all.extend(made_up().map(|(n, s)| (n.to_string(), page(&s))));
        all
    }

    fn made_up() -> [(&'static str, State); 6] {
        [
            ("drawing", drawing()),
            ("long", long()),
            ("calm", calm()),
            ("broken", broken()),
            ("b", fixture("b")),
            ("empty", empty()),
        ]
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &ToolsPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &ToolsPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    #[test]
    fn layout_fits_every_width() {
        let (with, without) = (page(&long()), page(&calm()));
        for w in 1..=300u16 {
            let inner = (w as usize).saturating_sub(2).max(1);
            for p in [&with, &without] {
                let l = layout(p, w);
                match l.form {
                    Form::Beside => assert_eq!(l.words + GAP + l.t, inner, "{w}: {l:?}"),
                    _ => assert_eq!((l.t, l.words), (inner, inner), "{w}: {l:?}"),
                }
                // Every advice has its one row.
                if l.form == Form::Stacked && w >= 60 {
                    assert!(l.n + 1 + ADVICE <= l.words, "{w}: {l:?}");
                }
            }
        }
        let at = |w| layout(&with, w);
        assert_eq!((at(62).t, at(62).n, at(62).rows), (60, 16, 6));
        assert_eq!((at(100).words, at(100).t), (35, 60));
        assert_eq!((at(190).words, at(190).t), (57, 128));
        assert_eq!(
            [59, 60, 99, 100].map(|w| at(w).form),
            [Form::Narrow, Form::Stacked, Form::Stacked, Form::Beside]
        );
        assert_eq!(layout(&without, 100).form, Form::Stacked);
    }

    /// The real sentences of every kind of result, one row each where the
    /// drawing has one.
    #[test]
    fn every_sentence_fits_at_62_columns() {
        let kinds = [
            ("Read", r#"{"file_path":"/p/docs/metrics.md"}"#),
            ("Read", r#"{"file_path":"/p/src/state.rs"}"#),
            ("Bash", r#"{"command":"cargo test"}"#),
            ("Bash", r#"{"command":"git log -p"}"#),
            ("Grep", r#"{"pattern":"x"}"#),
            ("Agent", r#"{"prompt":"x"}"#),
            ("mcp__github__get_issue", "{}"),
        ];
        let mut seen = std::collections::BTreeSet::new();
        for (name, input) in kinds {
            let s = session(1, |s, t| {
                let result = "x".repeat(4 * 123_000);
                witness::call(s, "c", &at(t, 9), name, input, &result, "");
            });
            let p = page(&s);
            let rows = rows(&p, 62);
            let large = &p.large[0];
            seen.insert(large.advice);
            assert!(chars(large.advice) <= ADVICE, "{}", large.advice);
            let row = |of: &str| rows.iter().filter(|r| r.contains(of)).count();
            for whole in [&p.headline, &large.size[0], large.advice] {
                assert_eq!(row(whole), 1, "{whole}: {rows:#?}");
            }
            // The name whole, at its line and before its advice.
            assert_eq!(row(&large.names[0]), 2, "{rows:#?}");
        }
        assert_eq!(seen.len(), 5);
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/tools-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn tools_page_snapshots() {
        let mut pages: Vec<String> = Vec::new();
        for (name, s) in made_up() {
            let p = page(&s);
            for w in WIDTHS {
                let lines = rows(&p, w);
                for l in &lines {
                    assert!(l.chars().count() < w as usize, "{name} at {w}: {l}");
                }
                insta::assert_snapshot!(format!("tools_page_{name}_{w}"), lines.join("\n"));
            }
            let page = serde_json::to_string(&p).unwrap();
            pages.push(format!("\"{name}\": {page}"));
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/tools-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "tools-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test tools_page_snapshots"
        );
    }

    #[test]
    fn the_page_fits_30_rows() {
        for (name, p) in pages() {
            for w in 60..=99u16 {
                // The pane's view bar, its buttons and the row under the first.
                let buttons = 2 * p.advice.is_some() as usize + p.broken.is_some() as usize;
                let n = rows(&p, w).len() + 1 + buttons;
                assert!(n <= 31, "{name} at {w}: {n} rows");
            }
            // As the drawing has it, with its button beside what is broken.
            if name == "drawing" {
                assert_eq!(rows(&p, 62).len() + 1 + 2, 30);
            }
        }
    }

    #[test]
    fn a_result_of_the_older_turns_names_its_turn() {
        let p = page(&long());
        let rows = rows(&p, 62).join("\n");
        assert!(rows.contains("in one read, turn 3"), "{rows}");
        assert!(rows.contains("in one read, turn 4"), "{rows}");
        assert!(rows.contains("≈18k of output\n"), "{rows}");
        assert!(rows.contains("turns 1 to 106 averaged"), "{rows}");
        // No bar in the strong colour, no key for it.
        let mut old = p;
        old.large.pop();
        assert!(!drawn(&dark(Caps::full()), &old, 62)[2].contains('█'));
    }

    #[test]
    fn a_short_panel_gives_up_blank_rows_and_no_words() {
        let t = dark(Caps::full());
        for (name, p) in pages() {
            let all = rows(&p, 62);
            let words: Vec<&String> = all.iter().filter(|l| !l.is_empty()).collect();
            let few = page_rows_in(&t, &p, 62, words.len() + 1);
            let few: Vec<String> = few.iter().map(text).collect();
            let kept: Vec<&String> = few.iter().filter(|l| !l.is_empty()).collect();
            assert_eq!(kept, words, "{name}");
            assert!(few.len() <= words.len() + 1, "{name}");
        }
    }

    #[test]
    fn the_page_reads_without_colour() {
        use ratatui::style::Color;
        let caps = Caps::full();
        for (name, p) in pages() {
            for w in WIDTHS {
                let mono = page_rows(&dark(Caps { mono: true, ..caps }), &p, w);
                for sp in mono.iter().flat_map(|l| &l.spans) {
                    for c in [sp.style.fg, sp.style.bg].into_iter().flatten() {
                        assert_eq!(c, Color::Reset, "{name} at {w}: {sp:?}");
                    }
                }
                let all: String = mono.iter().map(text).collect();
                assert_eq!(
                    all.contains('█'),
                    all.contains("large result") && !all.contains("no large result")
                        || all.contains("██ large"),
                    "{name} at {w}"
                );
                let ascii = Caps {
                    ascii: true,
                    ..caps
                };
                let plain = drawn(&dark(ascii), &p, w).join("\n");
                assert!(plain.is_ascii(), "{name} at {w}: {plain}");
            }
        }
        let mono = drawn(&dark(Caps { mono: true, ..caps }), &page(&drawing()), 62).join("\n");
        for part in [
            "▒",
            "● src/state.rs ───",
            "╯",
            "✗ git push denied",
            "██ one large result",
        ] {
            assert!(mono.contains(part), "{part}: {mono}");
        }
    }

    #[test]
    fn nothing_is_red_but_what_is_broken() {
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let red = Some(role_color(&t, Role::Crit));
            for (_, p) in pages() {
                let rows = page_rows(&t, &p, 62);
                let spans = rows.iter().flat_map(|l| &l.spans);
                let red: Vec<&str> = spans
                    .filter(|s| s.style.fg == red || s.style.bg == red)
                    .map(|s| s.content.trim())
                    .collect();
                let want = if p.broken.is_some() {
                    vec!["✗"]
                } else {
                    vec![]
                };
                assert_eq!(red, want, "{name}");
            }
        }
    }
}
