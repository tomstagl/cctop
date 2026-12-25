//! The Advisor page's geometry and its rows (#93), from
//! [`crate::advisor_page`]: what the best tip saves in large digits, the last
//! turn beside one with the tip, the tip and its next step. Under 60 columns
//! the number is a line and a bar one row, up to 99 the tip stands under the
//! bars, from 100 beside them; without a number the page is always stacked.
//! Behind the page: every tip with its evidence.
//! `plugin/hooks/views/advisor-page.tsx` is the twin of this file, row for row;
//! the buttons and the rows around them are the pane's alone, because here keys
//! do what they do.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::coach_page::{line_of, spared, wrap, Block};
use super::files_page::{chars, wrapped};
use super::overview_view::{ascii, charts, role_color};
use super::timeline::{self, Paint};
use crate::advisor::{Run, Urgency};
use crate::advisor_page::{AdvisorPage, Bar, Listed, Number, Tip};
use crate::theme::Theme;
use crate::ui::overview_page::Form;

/// The cells between the two columns, and between the large number and its
/// label.
const GAP: usize = 3;
/// The row of the large number on which its label starts.
const LABEL_ROW: usize = 3;
/// A mark and a blank, before a title.
const MARK: usize = 2;
/// The most cells of a row of the list: a longer one is hard to read.
const READABLE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells of the number and the bars.
    pub left: usize,
    /// Those of the tip.
    pub words: usize,
    /// The rows of a bar.
    pub bar_rows: usize,
}

pub fn layout(p: &AdvisorPage, columns: u16) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = match Form::of(columns) {
        // Nothing to put beside the tip.
        Form::Beside if p.number.is_none() => Form::Stacked,
        form => form,
    };
    let beside = (40 + inner.saturating_sub(98) / 4).min(57);
    let (left, words) = match form {
        Form::Beside => (inner - beside - GAP, beside),
        _ => (inner, inner),
    };
    Layout {
        form,
        left,
        words,
        bar_rows: if form == Form::Narrow { 1 } else { 3 },
    }
}

/// The first of `forms` that leaves the row's last two cells free: there the
/// pane's `›` stands.
fn rest_of(p: &AdvisorPage, w: usize) -> Option<String> {
    let most = w.saturating_sub(MARK).max(1);
    let fits = p.rest.iter().find(|r| chars(r) <= most);
    fits.cloned()
        .or_else(|| Some(super::fmt::clip(p.rest.last()?, most)))
}

struct Draw<'t> {
    t: &'t Theme,
}

impl Draw<'_> {
    fn put(&self, b: &mut Block, row: usize, x: usize, text: &str, style: Style) {
        b.put(row, x, &self.t.coach_text(text), style);
    }

    fn put_end(&self, b: &mut Block, row: usize, end: usize, text: &str, style: Style) {
        self.put(b, row, end.saturating_sub(chars(text)), text, style);
    }

    /// Block elements, as the charts say them without Unicode.
    fn blocks(&self, s: &str) -> String {
        match self.t.ascii {
            true => s.chars().map(ascii).collect(),
            false => s.to_string(),
        }
    }

    fn fg(&self) -> Style {
        Style::default().fg(self.t.fg)
    }

    fn bold(&self) -> Style {
        self.fg().add_modifier(Modifier::BOLD)
    }

    fn accent(&self) -> Style {
        Style::default().fg(role_color(self.t, Role::Accent))
    }

    fn lines(&self, b: &mut Block, x: usize, w: usize, text: &str, style: Style) {
        for text in wrapped(text, w) {
            let row = b.row();
            self.put(b, row, x, &text, style);
        }
    }

    fn runs(&self, b: &mut Block, at: usize, w: usize, runs: &[Run], bold: Style) {
        for runs in wrap(runs, w.max(1), usize::MAX) {
            let (row, mut x) = (b.row(), at);
            for r in runs {
                self.put(b, row, x, &r.text, if r.bold { bold } else { self.fg() });
                x += chars(&r.text);
            }
        }
    }

    fn number(&self, b: &mut Block, n: &Number, l: &Layout) {
        let w = l.left;
        let art = n.art.as_ref().filter(|_| l.form != Form::Narrow);
        let Some(art) = art.filter(|a| chars(&a[0]) <= w) else {
            self.lines(b, 0, w, &n.line, self.bold());
            return;
        };
        let row = b.row();
        self.put(b, row, 0, "about", self.t.dim());
        let first = b.rows.len();
        for line in art {
            let row = b.row();
            for (x, c) in line.chars().enumerate().filter(|(_, c)| *c != ' ') {
                // A whole cell is painted to its edges, as a chart's is.
                let style = match c == '█' && !self.t.ascii {
                    true => self.fg().bg(self.t.fg),
                    false => self.fg(),
                };
                b.put(row, x, &self.blocks(&c.to_string()), style);
            }
        }
        let x = chars(&art[0]) + GAP;
        let styles = [self.bold(), self.t.dim()];
        if n.label.iter().all(|s| x + chars(s) <= w) {
            for (i, (label, style)) in n.label.iter().zip(styles).enumerate() {
                self.put(b, first + LABEL_ROW + i, x, label, style);
            }
        } else {
            let figure = n.line.split(' ').take(2).map(|s| chars(s) + 1).sum();
            let text: String = n.line.chars().skip(figure).collect();
            self.lines(b, 0, w, &text, self.bold());
        }
    }

    fn bar(&self, b: &mut Block, bar: &Bar, l: &Layout, paint: Style) {
        let w = l.left;
        let row = b.row();
        self.put(b, row, 0, bar.name, self.bold());
        let row = match chars(bar.name) + 1 + chars(&bar.value) <= w {
            true => row,
            false => b.row(),
        };
        self.put_end(b, row, w, &bar.value, self.bold());
        let n = ((bar.share * w as f64).round() as usize).clamp(1, w);
        let track = Style::default().bg(self.t.cell_color(Some(charts(self.t).track)));
        let first = b.rows.len();
        for _ in 0..l.bar_rows {
            let row = b.row();
            b.put(row, 0, &self.blocks(&"█".repeat(n)), paint);
            if !self.t.is_mono() {
                b.put(row, n, &" ".repeat(w - n), track);
            }
        }
        // With a blank on each side of it.
        let said = bar.inside.as_deref().unwrap_or_default();
        if !said.is_empty() && n + MARK + chars(said) < w {
            let style = track
                .fg(role_color(self.t, Role::Fg))
                .add_modifier(Modifier::BOLD);
            self.put(b, first + l.bar_rows / 2, n + MARK, said, style);
        }
    }

    fn amount(&self, b: &mut Block, p: &AdvisorPage, l: &Layout) {
        if let Some(n) = &p.number {
            self.number(b, n, l);
        }
        for (i, bar) in p.bars.iter().enumerate() {
            b.row();
            // A turn that cost what it should is no news.
            let paint = match (i, p.quiet) {
                (0, None) => timeline::color(self.t, Paint::Strong),
                (0, Some(_)) => timeline::color(self.t, Paint::Rest),
                _ => role_color(self.t, Role::Accent),
            };
            self.bar(b, bar, l, Style::default().fg(paint).bg(paint));
        }
    }

    /// `◆ Start fresh after this task`, and at the right end how soon.
    fn title(&self, b: &mut Block, t: &Tip, mark: &str, side: &str, w: usize) {
        let role = match t.class {
            Urgency::Now => Role::Crit,
            Urgency::Next => Role::Warn,
            Urgency::Later => Role::Accent,
        };
        let style = Style::default()
            .fg(role_color(self.t, role))
            .add_modifier(Modifier::BOLD);
        for (i, text) in wrapped(t.title, w.saturating_sub(MARK)).iter().enumerate() {
            let row = b.row();
            if i == 0 {
                self.put(b, row, 0, mark, style);
            }
            self.put(b, row, MARK, text, self.bold());
        }
        if side.is_empty() {
            return;
        }
        let row = match MARK + chars(t.title) + MARK + chars(side) <= w {
            true => b.rows.len() - 1,
            false => b.row(),
        };
        self.put_end(b, row, w, side, self.t.dim());
    }

    fn next(&self, b: &mut Block, x: usize, w: usize, next: &[Run]) {
        if next.is_empty() {
            return;
        }
        let run = |text: &str, bold| Run {
            text: text.into(),
            bold,
        };
        let runs = [&[run("Next:", true), run(" ", false)], next].concat();
        let first = b.rows.len();
        self.runs(b, x, w, &runs, self.bold());
        let label = self.accent().add_modifier(Modifier::BOLD);
        self.put(b, first, x, "Next:", label);
    }

    fn tip(&self, b: &mut Block, p: &AdvisorPage, w: usize) {
        let Some(t) = &p.tip else { return };
        b.row();
        self.title(b, t, "◆", t.side, w);
        self.runs(b, 0, w, &t.why, self.bold());
        self.next(b, 0, w, &t.next);
        if let Some(rest) = rest_of(p, w) {
            b.row();
            let row = b.row();
            self.put(b, row, 0, &rest, self.t.dim());
        }
    }

    fn page(&self, p: &AdvisorPage, l: &Layout) -> Vec<Vec<(char, Style)>> {
        let mut left = Block::new(l.left);
        if l.form != Form::Narrow {
            left.row();
        }
        if let Some(text) = p.empty {
            self.lines(&mut left, 0, l.left, text, self.t.dim());
            return left.rows;
        }
        if let Some(text) = p.quiet {
            self.lines(&mut left, 0, l.left, text, self.bold());
        }
        self.amount(&mut left, p, l);
        if l.form == Form::Beside {
            // Its own blank row is the page's first.
            let mut right = Block::new(l.words);
            self.tip(&mut right, p, l.words);
            return left.beside(right, GAP);
        }
        // Nothing stands above a tip without a number.
        if p.number.is_none() && p.tip.is_some() {
            left.rows.clear();
        }
        self.tip(&mut left, p, l.left);
        if let (Some(text), Some(_)) = (&p.snoozed, p.quiet) {
            left.row();
            self.lines(&mut left, 0, l.left, text, self.t.dim());
        }
        left.rows
    }

    /// One tip with everything it is based on.
    fn listed(&self, b: &mut Block, t: &Listed, is_at: bool, w: usize) {
        let inside = w.saturating_sub(MARK).max(1);
        let side: Vec<&str> = [t.tip.side, &t.saving]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        let mark = if is_at { "▸" } else { "◆" };
        self.title(b, &t.tip, mark, &side.join(" · "), w);
        self.runs(b, MARK, inside, &t.tip.why, self.bold());
        for fact in &t.evidence {
            for (i, text) in wrapped(fact, inside.saturating_sub(MARK))
                .iter()
                .enumerate()
            {
                let row = b.row();
                if i == 0 {
                    self.put(b, row, MARK, "·", self.t.dim());
                }
                self.put(b, row, 2 * MARK, text, self.t.dim());
            }
        }
        self.next(b, MARK, inside, &t.tip.next);
        if let Some(prompt) = &t.prompt {
            for text in wrapped(prompt, inside.saturating_sub(MARK)) {
                let row = b.row();
                b.put(row, MARK, &self.blocks("▎"), self.accent());
                self.put(b, row, 2 * MARK, &text, self.fg());
            }
        }
        self.lines(b, MARK, inside, &t.foot, self.t.dim());
        if let Some(about) = t.about {
            self.lines(b, MARK, inside, about, self.t.dim());
        }
    }
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &AdvisorPage, columns: u16) -> Vec<Line<'a>> {
    let rows = Draw { t }.page(p, &layout(p, columns));
    rows.into_iter().map(line_of).collect()
}

/// The `height` rows from `top` on, and the largest `top`: with too few for
/// the page the blank ones go first.
pub fn page_rows_at<'a>(
    t: &Theme,
    p: &AdvisorPage,
    columns: u16,
    height: usize,
    top: usize,
) -> (Vec<Line<'a>>, usize) {
    cut(spared(page_rows(t, p, columns), height), height, top)
}

fn cut(rows: Vec<Line>, height: usize, top: usize) -> (Vec<Line>, usize) {
    let max = rows.len().saturating_sub(height);
    let from = top.min(max);
    (rows.into_iter().skip(from).take(height).collect(), max)
}

/// Every tip with its evidence, and the row each starts on; `at`: the one the
/// keys are for.
pub fn list_rows<'a>(
    t: &Theme,
    p: &AdvisorPage,
    columns: u16,
    at: Option<usize>,
) -> (Vec<Line<'a>>, Vec<usize>) {
    let w = (columns as usize).saturating_sub(2).clamp(1, READABLE);
    let (d, mut b) = (Draw { t }, Block::new(w));
    let mut starts = Vec::new();
    for (i, tip) in p.tips.iter().enumerate() {
        if i > 0 {
            b.row();
        }
        starts.push(b.rows.len());
        d.listed(&mut b, tip, at == Some(i), w);
    }
    if !p.notes.is_empty() {
        b.row();
    }
    for note in &p.notes {
        d.lines(&mut b, 0, w, note, t.dim());
    }
    (b.rows.into_iter().map(line_of).collect(), starts)
}

/// The rows of the list from `top` on, as [`page_rows_at`].
pub fn list_rows_at<'a>(
    t: &Theme,
    p: &AdvisorPage,
    columns: u16,
    height: usize,
    top: usize,
    at: usize,
) -> (Vec<Line<'a>>, usize) {
    cut(list_rows(t, p, columns, Some(at)).0, height, top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor_page::tests_support::*;
    use crate::theme::Caps;

    const WIDTHS: [u16; 6] = [46, 50, 62, 80, 105, 190];

    fn theme(name: &str, caps: Caps) -> Theme {
        Theme::bundled(name).unwrap().for_caps(caps)
    }

    fn dark(caps: Caps) -> Theme {
        theme("default-dark", caps)
    }

    fn all() -> Vec<(&'static str, AdvisorPage)> {
        static FIXTURES: std::sync::OnceLock<Vec<(&'static str, AdvisorPage)>> =
            std::sync::OnceLock::new();
        let of = |n| (n, page_of(&named(n)));
        let fixtures = FIXTURES.get_or_init(|| ["a", "b", "d"].map(of).to_vec());
        made_up().iter().chain(fixtures).cloned().collect()
    }

    fn made(name: &str) -> AdvisorPage {
        all().into_iter().find(|(n, _)| *n == name).unwrap().1
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &AdvisorPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &AdvisorPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    fn listed(t: &Theme, p: &AdvisorPage, w: u16) -> Vec<String> {
        list_rows(t, p, w, None).0.iter().map(text).collect()
    }

    #[test]
    fn layout_fits_every_width() {
        let (with, without) = (made("fresh"), made("seconds"));
        for w in 1..=300u16 {
            let inner = (w as usize).saturating_sub(2).max(1);
            for (_, p) in &all() {
                let l = layout(p, w);
                match l.form {
                    Form::Beside => assert_eq!(l.left + GAP + l.words, inner, "{w}: {l:?}"),
                    _ => assert_eq!((l.left, l.words), (inner, inner), "{w}: {l:?}"),
                }
                page_rows(&dark(Caps::full()), p, w);
            }
        }
        assert_eq!(
            [59, 60, 99, 100].map(|w| layout(&with, w).form),
            [Form::Narrow, Form::Stacked, Form::Stacked, Form::Beside]
        );
        assert_eq!(layout(&without, 100).form, Form::Stacked);
        // The narrowest left column has the number and its label.
        let at_100 = rows(&with, 100);
        assert!(at_100[5].contains("less per turn"), "{at_100:#?}");
    }

    #[test]
    fn the_page_is_the_drawings() {
        let got = rows(&made("fresh"), 62);
        let bar = |n: usize| "█".repeat(n);
        let row = |a: &str, z: &str| {
            let gap = 60 - a.chars().count() - z.chars().count();
            format!(" {a}{}{z}", " ".repeat(gap))
        };
        // 28 cents of $2.09.
        let small = 8;
        let want = [
            String::new(),
            " about".into(),
            " ▄▄██▄▄  ████        ██████  ████".into(),
            " ██▀▀▀▀    ██        ██  ██    ██".into(),
            " ██████    ██        ██████    ██".into(),
            " ▄▄▄▄██    ██        ██  ██    ██     less per turn".into(),
            " ▀▀██▀▀  ██████  ██  ██████  ██████   if you start fresh".into(),
            String::new(),
            row("Your last turn", "$2.09"),
            row(&bar(60), ""),
            row(&bar(60), ""),
            row(&bar(60), ""),
            String::new(),
            row("A turn after /clear", "≈$0.28"),
            format!(" {}", bar(small)),
            format!(" {}  ≈$1.81 saved", bar(small)),
            format!(" {}", bar(small)),
            String::new(),
            " ◆ Start fresh after this task".into(),
            " Next: ask for a hand-off note, then type /clear.".into(),
            String::new(),
            " Later: compact with a focus at the next stop".into(),
        ];
        assert_eq!(got, want);
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/advisor-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn advisor_page_snapshots() {
        let t = dark(Caps::full());
        let mut pages: Vec<String> = Vec::new();
        for (name, p) in &all() {
            for w in WIDTHS {
                let check = |what: &str, lines: Vec<String>| {
                    for l in &lines {
                        assert!(l.chars().count() < w as usize, "{name} at {w}: {l}");
                    }
                    insta::assert_snapshot!(format!("{what}_{name}_{w}"), lines.join("\n"));
                };
                check("advisor_page", drawn(&t, p, w));
                if matches!(*name, "many" | "once" | "a") {
                    check("advisor_list", listed(&t, p, w));
                }
            }
            let page = serde_json::to_string(&p).unwrap();
            pages.push(format!("\"{name}\": {page}"));
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/advisor-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "advisor-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test advisor_page_snapshots"
        );
    }

    /// Whole at every width: large with its label beside or under it, or in a
    /// line; never cut, never twice.
    #[test]
    fn every_number_fits_or_is_a_line() {
        let whens: std::collections::BTreeSet<&str> = crate::advisor::rules::all()
            .iter()
            .flat_map(|r| r.words().iter().map(|w| w.when))
            .filter(|w| !w.is_empty())
            .collect();
        assert!(whens.len() >= 15, "{whens:?}");
        let figures = [
            "$0.04", "$1.80", "$12.34", "$128.50", "$1234.56", "950", "12k", "412k", "1.20M",
            "12.37M",
        ];
        for figure in figures {
            let what = match figure.starts_with('$') {
                true => "less per turn",
                false => "fewer tokens per turn",
            };
            for when in &whens {
                let mut p = made("fresh");
                p.bars.clear();
                p.tip = None;
                let art = crate::big::art(figure).unwrap();
                p.number = Some(Number {
                    art: Some(art.clone()),
                    label: [what.into(), when.to_string()],
                    line: format!("about {figure} {what} {when}"),
                });
                for w in 20..=200u16 {
                    let got = rows(&p, w);
                    let at = format!("{figure} {when} at {w}: {got:#?}");
                    assert!(got.iter().all(|r| r.chars().count() < w as usize), "{at}");
                    let is_large = art.iter().all(|a| {
                        let a = a.trim_end();
                        got.iter().any(|r| r.contains(a))
                    });
                    let words = got.join(" ");
                    let words: Vec<&str> = words.split_whitespace().collect();
                    let words = words.join(" ");
                    assert_ne!(is_large, words.contains(&format!("about {figure}")), "{at}");
                    let label = |s: &str| words.contains(s) || is_large && w < 60;
                    assert!(!is_large || w >= 60, "{at}");
                    // Beside the digits each part of the label has a row.
                    assert!(label(what) && label(when), "{at}");
                }
            }
        }
    }

    /// The words of every rule and every kind of saving have the rows the
    /// drawing gives them: one for what stands beside a number, the bars and
    /// the title, two for the next step, one for the other tips.
    #[test]
    fn every_real_sentence_fits_at_62_columns() {
        let mut seen = std::collections::BTreeSet::new();
        for (name, s) in crate::advisor::rules::witness::every_state() {
            for rule in crate::advisor::rules::all() {
                let Some(mut a) = rule.evaluate(&s) else {
                    continue;
                };
                a.since_turn = 12;
                let p = page_with(&s, &[a.clone(), a], &[]);
                let got = rows(&p, 62);
                let at = format!("{} on {name}: {got:#?}", rule.id());
                let whole = |text: &str| got.iter().filter(|r| r.contains(text)).count() == 1;
                let t = p.tip.as_ref().unwrap();
                assert!(whole(&format!("◆ {}", t.title)), "{at}");
                assert!(whole(&p.rest[0]), "{at}");
                for b in &p.bars {
                    let ends = |r: &String| r.contains(b.name) && r.ends_with(&b.value);
                    assert!(got.iter().any(ends), "{at}");
                    // A bar that is nearly as long has no room for it.
                    let has_room = b.share < 0.7;
                    assert!(b.inside.as_deref().is_none_or(whole) || !has_room, "{at}");
                }
                if let Some(n) = &p.number {
                    assert!(n.art.is_some(), "{at}");
                    assert!(n.label.iter().all(|l| whole(l)), "{at}");
                }
                let next = got.iter().position(|r| r.contains("Next:")).unwrap();
                assert!(got[next..].iter().position(|r| r.is_empty()).unwrap() <= 2);
                // Only a command's shape is cut, in a sentence.
                assert!(got[next..].iter().all(|r| !r.contains('…')), "{at}");
                assert!(got.len() + 3 <= 29, "{at}");
                seen.insert(rule.id());
            }
        }
        assert_eq!(seen.len(), 36, "{seen:?}");
    }

    /// The view bar and the pane's buttons with the rows around them included.
    #[test]
    fn the_drawing_fits_30_rows() {
        for (name, p) in &all() {
            for w in 60..=99u16 {
                let n = rows(p, w).len();
                assert!(n + 4 <= 30, "{name}: {n} at {w}");
            }
        }
    }

    #[test]
    fn the_page_reads_without_colour() {
        let caps = Caps::full();
        let mono = dark(Caps { mono: true, ..caps });
        let ascii = dark(Caps {
            ascii: true,
            ..caps
        });
        for t in [&mono, &ascii] {
            let got = drawn(t, &made("fresh"), 62);
            let glyph = if t.ascii { '#' } else { '█' };
            let bar = |r: &String| r.trim().chars().take_while(|c| *c == glyph).count();
            let (last, after) = (bar(&got[9]), bar(&got[14]));
            assert_eq!((last, after), (60, 8), "{got:#?}");
            assert!(got[8].contains("Your last turn") && got[13].contains("A turn after"));
            assert!(drawn(t, &made("none"), 62)[1].ends_with(" now"));
            assert!(drawn(t, &made("seconds"), 62)[1].ends_with(" later"));
        }
        for (name, p) in &all() {
            for w in WIDTHS {
                for r in [drawn(&ascii, p, w), listed(&ascii, p, w)].concat() {
                    assert!(r.is_ascii(), "{name} at {w}: {r}");
                }
            }
        }
    }

    #[test]
    fn the_words_in_the_bar_can_be_read() {
        use cctop_charts::colour::{contrast, text256, xterm256};
        use ratatui::style::Color;
        for name in ["default-dark", "default-light"] {
            let t = theme(name, Caps::full());
            let rgb = |c| match c {
                Color::Rgb(r, g, b) => (r, g, b),
                c => panic!("{c:?}"),
            };
            let fg = rgb(role_color(&t, Role::Fg));
            let c = charts(&t);
            let bars = [
                rgb(timeline::color(&t, Paint::Strong)),
                rgb(role_color(&t, Role::Accent)),
            ];
            for shown in [|c| c, |c| xterm256(c).1, |c| text256(c).1] {
                assert!(contrast(shown(fg), xterm256(c.track).1) >= 4.5, "{name}");
                assert!(contrast(shown(fg), c.track) >= 4.5, "{name}");
                for bar in bars {
                    assert!(contrast(shown(bar), c.bg) >= 3.0, "{name}: {bar:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_to_save_is_not_orange() {
        let t = dark(Caps::full());
        let has = |p: &AdvisorPage, paint| {
            let rows = page_rows(&t, p, 62);
            let mut spans = rows.iter().flat_map(|l| &l.spans);
            spans.any(|s| s.style.fg == Some(timeline::color(&t, paint)))
        };
        let (fresh, nothing) = (made("fresh"), made("nothing"));
        assert!(has(&fresh, Paint::Strong) && !has(&fresh, Paint::Rest));
        assert!(!has(&nothing, Paint::Strong) && has(&nothing, Paint::Rest));
    }

    #[test]
    fn the_empty_page_has_no_bar() {
        let got = rows(&made("start"), 62);
        assert_eq!(got, ["", " turn 1 has not started yet"]);
        let got = rows(&made("snoozed"), 62);
        assert_eq!(got[1], " Nothing to save right now");
        assert_eq!(got.last().unwrap(), " 1 tip is snoozed.");
        assert_eq!(got.iter().filter(|r| r.contains('█')).count(), 3);
    }

    #[test]
    fn a_long_list_is_whole() {
        let t = dark(Caps::full());
        for w in [30, 62, 190] {
            let p = made("many");
            let (rows, starts) = list_rows(&t, &p, w, Some(1));
            let got: Vec<String> = rows.iter().map(text).collect();
            assert_eq!(starts.len(), p.tips.len());
            for (i, at) in starts.iter().enumerate() {
                let mark = if i == 1 { " ▸ " } else { " ◆ " };
                assert!(got[*at].starts_with(mark), "{w}: {}", got[*at]);
            }
            let all = got.join(" ");
            let all: Vec<&str> = all.split_whitespace().collect();
            let all = all.join(" ");
            for tip in &p.tips {
                for fact in &tip.evidence {
                    assert!(all.contains(fact.as_str()), "{w}: {fact}");
                }
                assert!(all.contains(&tip.foot), "{w}");
                assert!(w < 62 || all.contains(&tip.saving), "{w}");
            }
            assert!(p.notes.iter().all(|n| all.contains(n.as_str())), "{w}");
            assert!(got.iter().all(|r| r.chars().count() <= READABLE + 1));
        }
    }
}
