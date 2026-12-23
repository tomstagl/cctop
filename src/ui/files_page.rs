//! The Files page's geometry and its rows (#91), from [`crate::files_page`].
//! Under 60 columns there are no bars, up to 99 the two tables stand under
//! what stands out, from 100 beside it; with nothing standing out they are
//! always stacked. `plugin/hooks/views/files-page.tsx` is the twin of this
//! file, row for row; the button, the row under it and the `›` of a counted
//! line are the pane's alone, because here keys do what they do.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::coach_page::{line_of, wrap, Block};
use super::fmt::clip;
use super::overview_view::{role_color, role_style, track_style};
use crate::advisor::Run;
use crate::files_page::{FilesPage, Row, Section};
use crate::theme::Theme;
use crate::ui::overview_page::Form;

/// The mark's cell and a blank, before every text.
const MARK: usize = 2;
/// Between a number, its bar and its note.
const GAP: usize = 2;
/// The cells of a note: `≈22k in one read`.
const NOTE: usize = 16;
/// The widest table: a note further away from its name is hard to follow.
const WIDEST: usize = 97;
/// The names' column is no narrower than this where there is room.
const NAMES: usize = 18;
/// `›` in a counted line's last cell, and a blank before it.
const PRESS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells of a table: mark, name, number, bar and note.
    pub t: usize,
    /// The name's, the number's and the bar's.
    pub n: usize,
    pub v: usize,
    pub b: usize,
    pub note: bool,
    /// The cells of the sentences, right of the mark.
    pub words: usize,
    /// Between the sentences and the tables beside them.
    pub gap: usize,
}

pub fn layout(p: &FilesPage, columns: u16) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = match Form::of(columns) {
        // Nothing to put beside the tables.
        Form::Beside if p.tip.is_none() => Form::Stacked,
        form => form,
    };
    let beside = (34 + inner.saturating_sub(98) / 4).min(48);
    let t = match form {
        Form::Narrow => inner,
        Form::Stacked => inner.min(WIDEST),
        Form::Beside => (inner - beside - MARK - 1).min(WIDEST),
    };
    let words = match form {
        Form::Beside => beside,
        _ => t.saturating_sub(MARK),
    };
    let (v, b, note) = match form {
        Form::Narrow => (6.min(words), 0, t >= 44),
        _ => (7, (11 + t.saturating_sub(60) / 4).min(20), true),
    };
    let bar = if b > 0 { GAP + b } else { 0 };
    let notes = if note { GAP + NOTE } else { 0 };
    let most = t.saturating_sub(MARK + v + bar + notes);
    let rows = [&p.read, &p.changed];
    let rows = rows.into_iter().flatten().flat_map(|s| &s.rows);
    let longest = rows.filter_map(|r| r.names.first()).map(|n| chars(n));
    let n = longest.max().unwrap_or(0).clamp(NAMES.min(most), most);
    // One blank before the tables' own mark, more where the tables end.
    let spare = inner.saturating_sub(MARK + words + 1 + t);
    Layout {
        form,
        t,
        n,
        v,
        b,
        note,
        words,
        gap: 1 + spare.min(2),
    }
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// The first of a file's names that fits `w` cells, else the last cut in its
/// middle: the end of the file's name stays.
pub fn name(names: &[String], w: usize) -> String {
    if let Some(n) = names.iter().find(|n| chars(n) <= w) {
        return n.clone();
    }
    let last: Vec<char> = names
        .last()
        .map(|n| n.chars().collect())
        .unwrap_or_default();
    if w == 0 {
        return String::new();
    }
    let head = (w - 1) / 3;
    let tail = w - 1 - head;
    let from: String = last[..head].iter().collect();
    let to: String = last[last.len() - tail..].iter().collect();
    // One `…` where the cut meets one that is there already.
    let (from, to) = (from.trim_end_matches('…'), to.trim_start_matches('…'));
    format!("{from}…{to}")
}

/// The filled cells of a row's bar.
fn filled(r: &Row, b: usize) -> usize {
    match r.share > 0.0 {
        true => ((r.share * b as f64).round() as usize).clamp(1, b.max(1)),
        false => 0,
    }
}

/// `text` in rows of at most `w` cells.
fn wrapped(text: &str, w: usize) -> Vec<String> {
    let runs = [Run {
        text: text.into(),
        bold: false,
    }];
    let rows = wrap(&runs, w.max(1), usize::MAX).into_iter();
    rows.map(|r| r.into_iter().map(|r| r.text).collect())
        .collect()
}

struct Draw<'t> {
    t: &'t Theme,
    p: &'t FilesPage,
    l: Layout,
}

impl Draw<'_> {
    fn put(&self, b: &mut Block, row: usize, x: usize, text: &str, style: Style) {
        let text: String = self.t.coach_text(text);
        let text: String = match self.t.ascii {
            true => text
                .chars()
                .map(|c| if c == '−' { '-' } else { c })
                .collect(),
            false => text,
        };
        b.put(row, x, &text, style);
    }

    fn fg(&self) -> Style {
        Style::default().fg(self.t.fg)
    }

    fn bold(&self) -> Style {
        self.fg().add_modifier(Modifier::BOLD)
    }

    fn warn(&self) -> Style {
        role_style(self.t, Role::Warn)
    }

    fn mark(&self, b: &mut Block, row: usize) {
        self.put(b, row, 0, "◆", self.warn().add_modifier(Modifier::BOLD));
    }

    /// The file that stands out, why, and what to ask for.
    fn tip(&self, b: &mut Block) {
        let Some(tip) = &self.p.tip else { return };
        let w = self.l.words;
        let row = b.row();
        self.mark(b, row);
        let name = name(&tip.names, w.saturating_sub(chars(&tip.said)));
        let head = clip(&format!("{name}{}", tip.said), w);
        self.put(b, row, MARK, &head, self.bold());
        for text in wrapped(&tip.why, w) {
            let row = b.row();
            self.put(b, row, MARK, &text, self.t.dim());
        }
        const NEXT: &str = "Next:";
        for (i, text) in wrapped(&format!("{NEXT} {}", tip.next), w)
            .iter()
            .enumerate()
        {
            let row = b.row();
            self.put(b, row, MARK, text, self.fg());
            if i == 0 {
                let accent = Style::default().fg(role_color(self.t, Role::Accent));
                self.put(b, row, MARK, NEXT, accent.add_modifier(Modifier::BOLD));
            }
        }
    }

    fn row(&self, b: &mut Block, r: &Row) {
        let l = &self.l;
        let row = b.row();
        if r.marked {
            self.mark(b, row);
        }
        self.put(b, row, MARK, &name(&r.names, l.n), self.bold());
        let value = r.value.map_or("—".to_string(), |v| v.to_string());
        let end = MARK + l.n + l.v;
        let value = clip(&value, l.v);
        self.put(b, row, end - chars(&value), &value, self.bold());
        let mut x = end + GAP;
        if l.b > 0 {
            let full = filled(r, l.b);
            let role = if r.marked { Role::Warn } else { Role::Dim };
            let style = Style::default().fg(role_color(self.t, role));
            self.put(b, row, x, &"▆".repeat(full), style);
            // Only its colour tells the rest from the bar: without colours,
            // or without the characters, it stays blank.
            if !self.t.is_mono() && !self.t.ascii {
                let rest = "▆".repeat(l.b - full);
                self.put(b, row, x + full, &rest, track_style(self.t));
            }
            x += l.b + GAP;
        }
        if l.note {
            let style = if r.marked { self.warn() } else { self.t.dim() };
            self.put(b, row, x, &clip(&r.note, NOTE), style);
        }
    }

    /// A counted line: the pane's press, so its last cells stay free.
    fn counted(&self, b: &mut Block, text: &str) {
        let row = b.row();
        let w = self.l.t.saturating_sub(MARK + PRESS);
        self.put(b, row, MARK, &clip(text, w), self.t.dim());
    }

    fn section(&self, b: &mut Block, s: &Section) {
        let l = &self.l;
        let row = b.row();
        let end = MARK + l.n + l.v;
        let title = clip(s.title, (l.n + l.v).saturating_sub(chars(s.unit) + 1));
        self.put(b, row, MARK, &title, self.t.dim());
        let unit = clip(s.unit, l.n + l.v);
        self.put(b, row, end - chars(&unit), &unit, self.t.dim());
        if l.note {
            let bar = if l.b > 0 { l.b + GAP } else { 0 };
            self.put(b, row, end + GAP + bar, s.note, self.t.dim());
        }
        for r in &s.rows {
            self.row(b, r);
        }
        if let Some(rest) = &s.rest {
            self.counted(b, rest);
        }
        for text in s
            .why
            .iter()
            .flat_map(|w| wrapped(w, l.t.saturating_sub(MARK)))
        {
            let row = b.row();
            self.put(b, row, MARK, &text, self.t.dim());
        }
    }

    /// The blank rows between two parts.
    fn apart(&self, b: &mut Block) {
        b.row();
        if self.l.form != Form::Narrow {
            b.row();
        }
    }

    /// Both tables, and the files in neither.
    fn tables(&self, b: &mut Block) {
        let sections = [&self.p.read, &self.p.changed];
        for (i, s) in sections.into_iter().flatten().enumerate() {
            if i > 0 {
                self.apart(b);
            }
            self.section(b, s);
        }
        if let Some(more) = &self.p.more {
            // Of neither table: not one more row of the one above.
            if sections.iter().any(|s| s.is_some()) {
                b.row();
            }
            self.counted(b, more);
        }
    }

    fn untested(&self, b: &mut Block) {
        if let Some(text) = &self.p.untested {
            self.apart(b);
            let row = b.row();
            self.put(b, row, MARK, &clip(text, self.l.words), self.fg());
        }
    }

    fn rows(&self) -> Vec<Vec<(char, Style)>> {
        let (p, l) = (self.p, &self.l);
        let mut left = Block::new(MARK + l.words);
        if l.form != Form::Narrow {
            left.row();
        }
        if let Some(text) = p.empty {
            for text in wrapped(text, l.words) {
                let row = left.row();
                self.put(&mut left, row, MARK, &text, self.t.dim());
            }
            return left.rows;
        }
        self.tip(&mut left);
        if l.form != Form::Beside {
            let mut all = Block::new(l.t.max(MARK + l.words));
            all.rows = left.rows;
            if p.tip.is_some() {
                self.apart(&mut all);
            }
            self.tables(&mut all);
            self.untested(&mut all);
            return all.rows;
        }
        self.untested(&mut left);
        let mut right = Block::new(l.t);
        right.row();
        self.tables(&mut right);
        left.beside(right, l.gap)
    }
}

/// [`page_rows`] for `height` rows: with too few of them the blank ones go,
/// from the top (the pane's `spared` does the same, but for the two columns:
/// its body scrolls).
pub fn page_rows_in<'a>(t: &Theme, p: &FilesPage, columns: u16, height: usize) -> Vec<Line<'a>> {
    let mut rows = page_rows(t, p, columns);
    let mut over = rows.len().saturating_sub(height);
    rows.retain(|l| {
        let is_blank = l.spans.iter().all(|s| s.content.trim().is_empty());
        let goes = over > 0 && is_blank;
        over -= goes as usize;
        !goes
    });
    rows
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &FilesPage, columns: u16) -> Vec<Line<'a>> {
    let l = layout(p, columns);
    let rows = Draw { t, p, l }.rows();
    rows.into_iter().map(line_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness;
    use crate::files_page::page;
    use crate::files_page::tests_support::*;
    use crate::theme::Caps;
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

    fn pages() -> Vec<(String, FilesPage)> {
        let mut all: Vec<(String, FilesPage)> = Vec::new();
        for n in ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"] {
            all.push((n.to_string(), page(&fixture(n))));
        }
        all.extend(witness::all().iter().map(|(n, s)| (n.to_string(), page(s))));
        all.extend(made_up().map(|(n, s)| (n.to_string(), page(&s))));
        all
    }

    fn made_up() -> [(&'static str, State); 7] {
        [
            ("drawing", drawing()),
            ("edits", edits()),
            ("long", long()),
            ("calm", calm()),
            ("few", few()),
            ("b", fixture("b")),
            ("empty", empty()),
        ]
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &FilesPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &FilesPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    #[test]
    fn layout_fits_every_width() {
        let (with, without) = (page(&long()), page(&calm()));
        for w in 1..=300u16 {
            for p in [&with, &without] {
                let l = layout(p, w);
                let inner = (w as usize).saturating_sub(2).max(1);
                let bar = if l.b > 0 { GAP + l.b } else { 0 };
                let note = if l.note { GAP + NOTE } else { 0 };
                let used = MARK + l.n + l.v + bar + note;
                assert!(used <= l.t.max(MARK), "{w}: {l:?}");
                match l.form {
                    Form::Beside => assert!(MARK + l.words + l.gap + l.t <= inner, "{w}: {l:?}"),
                    _ => assert!(
                        l.t <= inner && l.words + MARK <= l.t.max(MARK),
                        "{w}: {l:?}"
                    ),
                }
            }
        }
        let at = |w| layout(&with, w);
        assert_eq!((at(50).n, at(50).note, at(50).b), (22, true, 0));
        assert_eq!((at(62).t, at(62).b, at(62).n), (60, 11, 20));
        assert_eq!((at(100).words, at(100).t), (34, 61));
        assert_eq!((at(190).words, at(190).t), (48, 97));
        assert_eq!(
            [59, 60, 99, 100].map(|w| at(w).form),
            [Form::Narrow, Form::Stacked, Form::Stacked, Form::Beside]
        );
        assert_eq!(layout(&without, 100).form, Form::Stacked);
        assert_eq!(layout(&without, 190).t, WIDEST);
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/files-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn files_page_snapshots() {
        let mut pages: Vec<String> = Vec::new();
        for (name, s) in made_up() {
            let p = page(&s);
            for w in WIDTHS {
                let lines = rows(&p, w);
                for l in &lines {
                    assert!(l.chars().count() < w as usize, "{name} at {w}: {l}");
                }
                insta::assert_snapshot!(format!("files_page_{name}_{w}"), lines.join("\n"));
            }
            let page = serde_json::to_string(&p).unwrap();
            pages.push(format!("\"{name}\": {page}"));
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/files-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "files-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test files_page_snapshots"
        );
    }

    /// Under the changed files it would read as their number.
    #[test]
    fn the_count_of_all_files_stands_apart() {
        for w in WIDTHS {
            let rows = rows(&page(&few()), w);
            let count = "3 files touched in all";
            let at = rows.iter().position(|l| l.contains(count)).unwrap();
            // Beside the tables, what stands out may have a row there.
            let from = chars(rows[at].split(count).next().unwrap());
            let above: String = rows[at - 1].chars().skip(from).collect();
            assert_eq!(above, "", "{w}");
        }
    }

    #[test]
    fn the_page_fits_30_rows() {
        for (name, p) in pages() {
            for w in 60..=99u16 {
                // The pane's view bar, its button and the row under it.
                let n = rows(&p, w).len() + 1 + 2 * p.tip.is_some() as usize;
                assert!(n <= 30, "{name} at {w}: {n} rows");
            }
        }
    }

    #[test]
    fn a_short_panel_gives_up_blank_rows_and_no_words() {
        let t = dark(Caps::full());
        for (name, p) in pages() {
            let all = rows(&p, 62);
            let words: Vec<&String> = all.iter().filter(|l| !l.is_empty()).collect();
            let few = page_rows_in(&t, &p, 62, words.len() + 1);
            let few: Vec<String> = few.iter().map(text).collect();
            assert_eq!(few.len(), all.len().min(words.len() + 1), "{name}");
            let kept: Vec<&String> = few.iter().filter(|l| !l.is_empty()).collect();
            assert_eq!(kept, words, "{name}");
        }
    }

    #[test]
    fn bars_are_in_proportion() {
        let bar = |share| {
            let names = vec!["a".to_string()];
            let (value, note) = (Some(1), String::new());
            filled(
                &Row {
                    names,
                    value,
                    share,
                    note,
                    marked: false,
                },
                12,
            )
        };
        assert_eq!([1.0, 1.0 / 3.0, 0.5, 0.001, 0.0].map(bar), [12, 4, 6, 1, 0]);
    }

    #[test]
    fn a_name_is_never_cut_at_its_end() {
        let names: Vec<String> = [
            "packages/ui/observability.rs",
            "…/ui/observability.rs",
            "…/observability.rs",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(name(&names, 40), names[0]);
        assert_eq!(name(&names, 27), names[1]);
        assert_eq!(name(&names, 19), names[2]);
        assert_eq!(name(&names, 14), "…/ob…bility.rs");
        let twins = ["…/ingest/…/handler.rs".to_string()];
        assert_eq!(name(&twins, 17), "…/ing…/handler.rs");
        for w in 0..40 {
            let n = name(&names, w);
            assert!(chars(&n) <= w, "{w}: {n}");
            assert!(w < 6 || n.ends_with("y.rs"), "{w}: {n}");
        }
    }

    /// Without colours the mark, the numbers and the signs are there, and a
    /// bar is as long as its value.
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
                let ascii = Caps {
                    ascii: true,
                    ..caps
                };
                let plain = drawn(&dark(ascii), &p, w).join("\n");
                assert!(plain.is_ascii(), "{name} at {w}: {plain}");
            }
        }
        let p = page(&drawing());
        let mono = drawn(&dark(Caps { mono: true, ..caps }), &p, 62);
        let row = |of: &str| mono.iter().find(|l| l.contains(of)).unwrap();
        assert!(row("22k in one read").starts_with(" ◆ src/state.rs"));
        assert!(row("+142").contains("180") && row("+142").contains("−38"));
        let bar = |of: &str| row(of).matches('▆').count();
        assert_eq!((bar("22k in one read"), bar("docs/metrics.md")), (11, 6));
    }

    /// Every colour the page's text has is readable, as shown in truecolor
    /// and at 256 colours, by `cctop run` and by Claude Code.
    #[test]
    fn the_words_are_readable() {
        use cctop_charts::colour::{contrast, text256, xterm256};
        for t in [cctop_charts::Theme::DARK, cctop_charts::Theme::LIGHT] {
            for text in [t.warn, t.dim, t.accent, t.fg] {
                for shown in [text, xterm256(text).1, text256(text).1] {
                    let got = contrast(shown, t.bg);
                    assert!(got >= 4.5, "{shown:?} on {:?}: {got:.2}", t.bg);
                }
            }
        }
    }

    #[test]
    fn one_bar_has_another_colour_and_none_is_red() {
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let colour = |r| Some(role_color(&t, r));
            let mut amber = 0;
            let rows = page_rows(&t, &page(&drawing()), 62);
            for sp in rows.iter().flat_map(|l| &l.spans) {
                assert_ne!(sp.style.fg, colour(Role::Crit));
                if sp.content.contains('▆') {
                    amber += (sp.style.fg == colour(Role::Warn)) as usize;
                }
            }
            assert_eq!(amber, 1, "{name}");
        }
    }
}
