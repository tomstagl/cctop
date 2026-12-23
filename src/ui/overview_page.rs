//! The Overview page's geometry and its rows (#79): four charts over one row
//! of turns, from `page` of the overview object. Under 60 columns every chart
//! is one row, up to 99 the words stand above each chart, from 100 beside it.
//! `plugin/hooks/views/overview-page.tsx` is the twin of this file, row for
//! row; the coach's band and its buttons are the pane's alone, because the
//! act line above the body says the same here.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::overview_view::{
    ascii, chart_rows, dashboard_style, level_tone, pad, role_color, role_style, width_of, Dims,
};
use crate::overview::Overview;
use crate::overview_page::{Page, PageChart};
use crate::theme::Theme;
use crate::ui::fmt;
use crate::ui::State;
use crate::verdict::{Brief, Level};

/// The labels left of the charts: `3: Cache` and a gap.
const GUTTER: usize = 9;
/// What stands right of the charts: `300k`, `97%`, a tool's calls.
const RIGHT: usize = 5;
/// `Watch` and two cells.
const LEVEL: usize = 7;
/// Where the figures start in the titles above a chart.
const FIGURE: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Under 60 columns: one row a chart.
    Narrow,
    /// 60 to 99: the words above each chart.
    Stacked,
    /// From 100: the words beside it.
    Beside,
}

impl Form {
    pub fn of(columns: u16) -> Form {
        match columns {
            0..=59 => Form::Narrow,
            60..=99 => Form::Stacked,
            _ => Form::Beside,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLayout {
    pub form: Form,
    /// The cells between the margins of one.
    pub inner: usize,
    /// The cells a turn takes, its gap included.
    pub turn: usize,
    /// The turns that fit.
    pub slots: usize,
    /// The column of words beside the charts.
    pub words: usize,
}

pub fn page_layout(columns: u16) -> PageLayout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = Form::of(columns);
    let (turn, words) = match form {
        Form::Narrow => (2, 0),
        Form::Stacked => (3, 0),
        Form::Beside => (4, (32 + inner.saturating_sub(103) / 4).min(48)),
    };
    let beside = if words > 0 { words + 1 } else { 0 };
    let slots = inner.saturating_sub(GUTTER + RIGHT + beside) / turn;
    PageLayout {
        form,
        inner,
        turn,
        slots: slots.max(1),
        words,
    }
}

/// The turns the page keeps at this width.
pub fn page_turns(columns: u16) -> usize {
    page_layout(columns).slots
}

/// Where `c` is drawn: every chart of a page starts at the same cell and is
/// as wide.
pub fn page_dims(p: &Page, c: &PageChart, columns: u16) -> Dims {
    let l = page_layout(columns);
    let rows = match (l.form, c.id) {
        (Form::Narrow, _) | (_, "cache") => 1,
        (Form::Beside, "context") => 6,
        (_, "tools") => c.rows.len().max(1),
        _ => 5,
    };
    Dims {
        gutter: GUTTER,
        cols: (p.slots.len().clamp(1, l.slots) * l.turn) as u16,
        rows: rows as u16,
    }
}

/// The overview with the page's turns for a terminal `columns` wide.
pub fn build_page(state: &State, columns: u16) -> Overview {
    super::overview_view::build_at(state, page_turns(columns))
}

/// The turns' labels under the charts, each at its slot's first cell: the
/// newest first, then the older turns' average, then from the left whatever
/// keeps a blank on both sides.
pub fn label_places(p: &Page, turn: usize) -> Vec<(usize, String)> {
    let n = p.slots.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| (*i != n - 1, p.slots[*i].fold == 0, *i));
    let mut out: Vec<(usize, String)> = Vec::new();
    for i in order {
        let (at, label) = (i * turn, &p.slots[i].label);
        let end = at + label.chars().count();
        if out
            .iter()
            .all(|(a, l)| end < *a || at > a + l.chars().count())
        {
            out.push((at, label.clone()));
        }
    }
    out.sort_by_key(|p| p.0);
    out
}

/// Styled runs placed on a row at their columns; what would lie over an
/// earlier one starts after it, and nothing passes `w`.
fn place(w: usize, parts: Vec<(usize, Vec<Span<'_>>)>) -> Line<'_> {
    let mut out: Vec<Span> = vec![pad(1)];
    let mut used = 0;
    for (at, spans) in parts {
        if at > used {
            out.push(pad(at - used));
            used = at;
        }
        for s in spans {
            let room = w.saturating_sub(used);
            let n = s.content.chars().count();
            if room == 0 || n == 0 {
                continue;
            }
            used += n.min(room);
            out.push(if n > room {
                Span::styled(fmt::clip(&s.content, room), s.style)
            } else {
                s
            });
        }
    }
    Line::from(out)
}

/// The page's colours and its measures, in one place.
struct Draw<'t> {
    t: &'t Theme,
    p: &'t Page,
    columns: u16,
    l: PageLayout,
}

impl<'t> Draw<'t> {
    fn fg<'a>(&self, s: &str) -> Span<'a> {
        Span::styled(self.t.coach_text(s), Style::default().fg(self.t.fg))
    }

    fn bold<'a>(&self, s: &str) -> Span<'a> {
        let style = Style::default().fg(self.t.fg).add_modifier(Modifier::BOLD);
        Span::styled(self.t.coach_text(s), style)
    }

    fn dim<'a>(&self, s: &str) -> Span<'a> {
        Span::styled(self.t.coach_text(s), self.t.dim())
    }

    /// `1: Context`: a view's key and name.
    fn view<'a>(&self, key: char, name: &str) -> Vec<Span<'a>> {
        let style = self.t.accent().add_modifier(Modifier::BOLD);
        vec![Span::styled(format!("{key}: "), style), self.bold(name)]
    }

    fn right<'a>(&self, span: Span<'a>) -> (usize, Vec<Span<'a>>) {
        self.right_of(self.l.inner, vec![span])
    }

    /// Spans that end at column `end`.
    fn right_of<'a>(&self, end: usize, spans: Vec<Span<'a>>) -> (usize, Vec<Span<'a>>) {
        (end.saturating_sub(width_of(&spans)), spans)
    }

    fn line<'a>(&self, parts: Vec<(usize, Vec<Span<'a>>)>) -> Line<'a> {
        place(self.l.inner, parts)
    }

    fn chart(&self, id: &str) -> &'t PageChart {
        let c = self.p.charts.iter().find(|c| c.id == id);
        c.expect("a page has its four charts")
    }

    /// `1: Context  412k of 1M      about 12 turns left`.
    fn title<'a>(&self, c: &PageChart) -> Line<'a> {
        let mut parts = vec![
            (0, self.view(c.key, c.title)),
            (FIGURE, vec![self.fg(&c.figure)]),
        ];
        let used = FIGURE + c.figure.chars().count();
        if !c.aside.is_empty() && used + 2 + c.aside.chars().count() <= self.l.inner {
            parts.push(self.right(self.dim(&c.aside)));
        }
        self.line(parts)
    }

    fn level<'a>(&self, b: &Brief) -> Span<'a> {
        let style = dashboard_style(self.t, level_tone(b.level)).add_modifier(Modifier::BOLD);
        Span::styled(b.level.label(), style)
    }

    /// A row of a brief whose bold part starts at character `bold`.
    fn words<'a>(&self, row: &str, bold: usize) -> Vec<Span<'a>> {
        let (a, b): (String, String) = (
            row.chars().take(bold).collect(),
            row.chars().skip(bold).collect(),
        );
        vec![self.fg(&a), self.bold(&b)]
    }

    /// The sentence under a title, on one row where it fits.
    fn brief<'a>(&self, b: &Brief) -> Vec<Line<'a>> {
        let rows = b.rows(self.l.inner.saturating_sub(LEVEL).max(1));
        rows.iter()
            .enumerate()
            .map(|(i, (row, bold))| {
                let mut parts = vec![(LEVEL, self.words(row, *bold))];
                if i == 0 {
                    parts.insert(0, (0, vec![self.level(b)]));
                }
                self.line(parts)
            })
            .collect()
    }

    /// A chart's rows, each with the parts left and right of its cells.
    fn cells<'a>(&self, c: &PageChart) -> Vec<Vec<(usize, Vec<Span<'a>>)>> {
        let d = page_dims(self.p, c, self.columns);
        let last = d.rows as usize - 1;
        // The row the renderer draws the limit on (`row_of`).
        let limit = c.limit.as_ref().filter(|_| last > 0).map(|l| {
            let up = (l.y / c.spec.y.to * d.rows as f64) as usize;
            (last - up.min(last), &l.label)
        });
        let axis = last > 0 && c.id != "tools";
        chart_rows(self.t, &c.spec, d.cols, d.rows)
            .into_iter()
            .enumerate()
            .map(|(i, cells)| {
                let mut row = Vec::new();
                match (axis, i) {
                    (true, 0) => row.push((0, vec![self.dim(&c.top)])),
                    (true, i) if i == last => row.push((0, vec![self.dim(&c.bottom)])),
                    _ => {}
                }
                row.push((GUTTER, cells));
                if let Some((_, label)) = limit.filter(|l| l.0 == i) {
                    let style = Style::default().fg(role_color(self.t, Role::Warn));
                    let label = Span::styled(label.clone(), style);
                    row.push((GUTTER + d.cols as usize, vec![label]));
                }
                row
            })
            .collect()
    }

    /// The turn numbers, the newest in bold.
    fn numbers<'a>(&self) -> Vec<(usize, Vec<Span<'a>>)> {
        let newest = self.p.slots.last().map(|s| s.label.as_str());
        label_places(self.p, self.l.turn)
            .into_iter()
            .map(|(at, label)| {
                let span = if Some(label.as_str()) == newest {
                    self.bold(&label)
                } else {
                    self.dim(&label)
                };
                (GUTTER + at, vec![span])
            })
            .collect()
    }

    /// The marks' key in rows of `w`: each entry in the first row with room.
    fn key<'a>(&self, w: usize, short: bool) -> Vec<Vec<Span<'a>>> {
        let mut rows: Vec<(usize, Vec<Span>)> = Vec::new();
        for k in &self.p.key {
            let text = if short { k.short } else { k.text };
            let n = 2 + text.chars().count();
            let g = if self.t.ascii {
                ascii(k.glyph)
            } else {
                k.glyph
            };
            let entry = [
                Span::styled(g.to_string(), role_style(self.t, k.role)),
                self.dim(&format!(" {text}")),
            ];
            match rows.iter_mut().find(|r| r.0 + 2 + n <= w) {
                Some(row) => {
                    row.0 += 2 + n;
                    row.1.push(pad(2));
                    row.1.extend(entry);
                }
                None => rows.push((n, entry.to_vec())),
            }
        }
        rows.into_iter().map(|r| r.1).collect()
    }

    /// The cache strip; `end` is where its figure ends.
    fn strip<'a>(&self, end: usize) -> Vec<(usize, Vec<Span<'a>>)> {
        let c = self.chart("cache");
        let mut row = self.cells(c).remove(0);
        row.insert(0, (0, self.view(c.key, c.title)));
        row.push(self.right_of(end, vec![self.fg(&c.figure)]));
        row
    }

    /// The tools' rows: name, cells, calls of the session.
    fn tools<'a>(&self, end: usize) -> Vec<Vec<(usize, Vec<Span<'a>>)>> {
        let c = self.chart("tools");
        let mut rows = self.cells(c);
        for (row, tool) in rows.iter_mut().zip(&c.rows) {
            row.insert(0, (0, vec![self.bold(&fmt::clip(&tool.name, GUTTER - 1))]));
            row.push(self.right_of(end, vec![self.fg(&tool.total.to_string())]));
        }
        rows
    }

    /// `Turn 14 (now): $2.33, 10 calls, …` of the newest turn.
    fn turn<'a>(&self) -> Vec<Span<'a>> {
        let Some(s) = self.p.slots.last() else {
            return vec![self.dim("No turn yet.")];
        };
        let (head, rest) = s.readout.split_once(':').unwrap_or((&s.readout, ""));
        vec![self.bold(&format!("{head}:")), self.fg(rest)]
    }

    fn limits<'a>(&self, text: &str) -> Vec<Span<'a>> {
        let mut out = self.view('2', "Limits");
        out.push(pad(2));
        out.push(match self.p.limits_level {
            Level::Good => self.dim(text),
            level => {
                let style = dashboard_style(self.t, level_tone(level));
                let text = format!("{} {text}", level.label());
                Span::styled(self.t.coach_text(&text), style.add_modifier(Modifier::BOLD))
            }
        });
        out
    }

    /// `2: Limits  41% of 5 hours, …` and `5: Work`, short where they are
    /// too long.
    fn limits_row<'a>(&self) -> Line<'a> {
        let work = self.right_of(self.l.inner, self.view('5', "Work"));
        let long = self.limits(&self.p.limits);
        let limits = if width_of(&long) + 2 <= work.0 {
            long
        } else {
            self.limits(&self.p.limits_short)
        };
        // The way to `5` stays; the words before it are cut.
        self.line(vec![(0, clipped(limits, work.0.saturating_sub(2))), work])
    }

    fn narrow<'a>(&self) -> Vec<Line<'a>> {
        let mut out = Vec::new();
        for id in ["context", "cost"] {
            let c = self.chart(id);
            out.push(self.title(c));
            out.extend(self.brief(&c.brief));
            out.extend(self.cells(c).into_iter().map(|r| self.line(r)));
        }
        out.push(self.line(self.numbers()));
        for k in self.key(self.l.inner, false) {
            out.push(self.line(vec![(0, k)]));
        }
        out.push(self.line(self.strip(self.l.inner)));
        out.extend(self.brief(&self.chart("cache").brief));
        let c = self.chart("tools");
        let mut row = self.cells(c).remove(0);
        row.insert(0, (0, self.view(c.key, c.title)));
        let total: usize = c.rows.iter().map(|r| r.total).sum();
        row.push(self.right(self.fg(&total.to_string())));
        out.push(self.line(row));
        out.extend(self.brief(&c.brief));
        out.push(self.line(vec![(0, self.turn())]));
        out.push(self.limits_row());
        out
    }

    fn stacked<'a>(&self) -> Vec<Line<'a>> {
        let blank = || Line::from("");
        let mut out = Vec::new();
        let c = self.chart("context");
        out.push(self.title(c));
        out.extend(self.brief(&c.brief));
        out.extend(self.cells(c).into_iter().map(|r| self.line(r)));
        out.push(blank());
        let c = self.chart("cost");
        out.push(self.title(c));
        out.extend(self.brief(&c.brief));
        out.extend(self.cells(c).into_iter().map(|r| self.line(r)));
        out.push(self.line(self.numbers()));
        for k in self.key(self.l.inner, false) {
            out.push(self.line(vec![(0, k)]));
        }
        out.push(blank());
        out.push(self.line(self.strip(self.l.inner)));
        out.extend(self.brief(&self.chart("cache").brief));
        out.push(blank());
        let c = self.chart("tools");
        out.extend(self.tools(self.l.inner).into_iter().map(|r| self.line(r)));
        out.push(self.line(vec![
            (0, self.view(c.key, c.title)),
            (GUTTER, vec![self.dim(TALLER)]),
        ]));
        out.extend(self.brief(&c.brief));
        out.push(blank());
        out.push(self.line(vec![(0, self.turn())]));
        out.push(self.limits_row());
        out
    }

    fn beside<'a>(&self) -> Vec<Line<'a>> {
        // The words follow the chart, however few its turns, two cells from
        // the figures between them.
        let cols = page_dims(self.p, self.chart("cache"), self.columns).cols;
        let end = GUTTER + cols as usize + RIGHT - 1;
        let x = end + 2;
        let room = self.l.words - LEVEL;
        let mut rows: Vec<Vec<(usize, Vec<Span>)>> = Vec::new();
        let sentence = |b: &Brief| -> Vec<Vec<(usize, Vec<Span<'a>>)>> {
            b.side_rows(room)
                .iter()
                .enumerate()
                .map(|(i, (row, bold))| {
                    let mut parts = vec![(x + LEVEL, self.words(row, *bold))];
                    if i == 0 {
                        parts.insert(0, (x, vec![self.level(b)]));
                    }
                    parts
                })
                .collect()
        };
        let title = |c: &PageChart| {
            let mut spans = self.view(c.key, c.title);
            spans.push(pad(2));
            spans.push(self.fg(&c.figure_side));
            vec![(x, spans)]
        };
        // Context: six rows of cells, its title, its sentence, what is left.
        let c = self.chart("context");
        let mut words = vec![title(c)];
        words.extend(sentence(&c.brief));
        let aside = crate::verdict::words(&c.aside_side, room);
        words.resize_with(words.len().max(6 - aside.len().min(6)), Vec::new);
        for a in &aside {
            words.push(vec![(x + LEVEL, vec![self.dim(a)])]);
        }
        rows.extend(beside(self.cells(c), words, 6));
        rows.push(Vec::new());
        // Cost: five rows and the numbers; its key under its sentence.
        let c = self.chart("cost");
        let mut words = vec![title(c)];
        words.extend(sentence(&c.brief));
        let key = self.key(room, true);
        words.resize_with(words.len().max(4), Vec::new);
        for k in key {
            words.push(vec![(x + LEVEL, k)]);
        }
        let mut cells = self.cells(c);
        cells.push(self.numbers());
        rows.extend(beside(cells, words, 6));
        rows.push(Vec::new());
        // The cache's strip and the tools, both sentences beside them.
        let mut cells = vec![self.strip(end)];
        cells.extend(self.tools(end));
        let c = self.chart("tools");
        let mut words = sentence(&self.chart("cache").brief);
        words.extend(sentence(&c.brief));
        words.resize_with(4, Vec::new);
        let mut last = self.view(c.key, c.title);
        last.push(pad(2));
        last.push(self.dim(TALLER));
        words.push(vec![(x, last)]);
        rows.extend(beside(cells, words, 5));
        rows.push(Vec::new());
        // The newest turn, the limits at the right.
        let turn = self.turn();
        let end_of = |text: &str| {
            let mut spans = self.limits(text);
            spans.push(pad(2));
            spans.extend(self.view('5', "Work"));
            self.right_of(self.l.inner, spans)
        };
        let mut right = end_of(&self.p.limits);
        if width_of(&turn) + 2 > right.0 {
            right = end_of(&self.p.limits_short);
        }
        let turn = clipped(turn, right.0.saturating_sub(2));
        rows.push(vec![(0, turn), right]);
        rows.into_iter().map(|r| self.line(r)).collect()
    }
}

const TALLER: &str = "taller = more calls";

/// `spans` cut to `w` cells.
fn clipped(spans: Vec<Span<'_>>, w: usize) -> Vec<Span<'_>> {
    let mut left = w;
    let mut out = Vec::new();
    for s in spans {
        let n = s.content.chars().count();
        if left == 0 {
            break;
        }
        if n > left {
            out.push(Span::styled(fmt::clip(&s.content, left), s.style));
            break;
        }
        left -= n;
        out.push(s);
    }
    out
}

/// `n` rows of cells with the words beside them.
fn beside<'a>(
    cells: Vec<Vec<(usize, Vec<Span<'a>>)>>,
    words: Vec<Vec<(usize, Vec<Span<'a>>)>>,
    n: usize,
) -> Vec<Vec<(usize, Vec<Span<'a>>)>> {
    let (mut cells, mut words) = (cells.into_iter(), words.into_iter());
    (0..n)
        .map(|_| {
            let mut row = cells.next().unwrap_or_default();
            row.extend(words.next().unwrap_or_default());
            row
        })
        .collect()
}

/// The page's rows, without the coach's band: no height limit, the caller
/// cuts.
pub fn page_rows<'a>(t: &Theme, p: &Page, columns: u16) -> Vec<Line<'a>> {
    let l = page_layout(columns);
    let d = Draw { t, p, columns, l };
    match l.form {
        Form::Narrow => d.narrow(),
        Form::Stacked => d.stacked(),
        Form::Beside => d.beside(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::overview_page::tests_support::{busy, session, turns};
    use crate::theme::Caps;
    use crate::ui::state::SessionInfo;
    use ratatui::style::Color;

    const WIDTHS: [u16; 6] = [50, 62, 80, 105, 122, 190];
    /// The rows the pane's band and buttons take above the page.
    const BAND: usize = 6;

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/session-{name}.jsonl"));
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.caps = Caps::full();
        crate::attach::attach_headless(&mut app, &path, SessionInfo::from_fixture(&path));
        app.set_theme("default-dark");
        app.state
    }

    fn rows_of(s: &State, w: u16) -> Vec<Line<'static>> {
        page_rows(&s.theme, &build_page(s, w).page, w)
    }

    fn text(lines: &[Line]) -> String {
        let row = |l: &Line| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        };
        let rows: Vec<String> = lines
            .iter()
            .map(|l| row(l).trim_end().to_string())
            .collect();
        rows.join("\n")
    }

    /// Every fixture and the sessions that need every row.
    fn sessions() -> Vec<(String, State)> {
        let mut out: Vec<(String, State)> = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"]
            .map(|n| (n.to_string(), fixture(n)))
            .into();
        out.push(("busy 14".into(), busy(14)));
        out.push(("busy 60".into(), busy(60)));
        out.push(("300 turns".into(), busy(300)));
        out.push(("one turn".into(), busy(1)));
        out.push(("no turn".into(), session(&[])));
        out
    }

    #[test]
    fn page_layout_fits_every_width() {
        for w in 20..=300u16 {
            let l = page_layout(w);
            let words = if l.words > 0 { l.words + 1 } else { 0 };
            if w >= 26 {
                let used = GUTTER + l.slots * l.turn + RIGHT + words;
                assert!(used <= l.inner, "{w}: {l:?}");
            }
            assert!(l.words == 0 || (32..=48).contains(&l.words), "{w}: {l:?}");
        }
        for (w, slots) in [
            (62, 15),
            (80, 21),
            (99, 27),
            (105, 14),
            (122, 17),
            (190, 31),
        ] {
            assert_eq!(page_turns(w), slots, "{w}");
        }
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/overview-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn page_snapshots() {
        let mut pages: Vec<String> = Vec::new();
        let mut snap = |name: &str, s: &State, w: u16| {
            let o = build_page(s, w);
            let lines = page_rows(&s.theme, &o.page, w);
            for l in &lines {
                assert!(width_of(&l.spans) < w as usize, "{name} at {w}: {l:?}");
            }
            let name = format!("page_{name}_{w}");
            insta::assert_snapshot!(name.clone(), text(&lines));
            let page = serde_json::to_string(&o.page).unwrap();
            pages.push(format!("\"{name}\": {{\"page\": {page}}}"));
        };
        let b = fixture("b");
        for w in WIDTHS {
            snap("b", &b, w);
        }
        snap("t", &fixture("t"), 105);
        snap("wlive", &fixture("w-live"), 62);
        // The rows the drawings show: a helper, a rebuild, past 300k, 60 turns.
        for w in WIDTHS {
            snap("busy60", &busy(60), w);
        }
        for w in [62, 105] {
            snap("empty", &session(&[]), w);
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/page-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "page-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test page_snapshots"
        );
    }

    #[test]
    fn the_page_is_short() {
        for (name, s) in sessions() {
            for w in 60..=190u16 {
                let n = page_rows(&s.theme, &build_page(&s, w).page, w).len() + BAND;
                let most = if w < 100 { 37 } else { 27 };
                assert!(n <= most, "{name} at {w}: {n} rows");
            }
        }
    }

    /// The columns where a line's chart cells start and end.
    fn chart_span(t: &Theme, p: &Page, c: &PageChart, w: u16, lines: &[Line]) -> (usize, usize) {
        let d = page_dims(p, c, w);
        let first = &chart_rows(t, &c.spec, d.cols, d.rows)[d.rows as usize - 1];
        for l in lines {
            for at in 0..l.spans.len() {
                if l.spans[at..].starts_with(first) {
                    let x = width_of(&l.spans[..at]);
                    return (x, x + width_of(first));
                }
            }
        }
        panic!("{} is not drawn at {w}", c.id);
    }

    #[test]
    fn every_chart_starts_and_ends_in_the_same_columns() {
        for (name, s) in [("b", fixture("b")), ("busy", busy(60)), ("r", fixture("r"))] {
            for w in [62u16, 80, 105, 122, 190] {
                let p = build_page(&s, w).page;
                let lines = page_rows(&s.theme, &p, w);
                let turn = page_layout(w).turn;
                let want = (GUTTER + 1, GUTTER + 1 + p.slots.len() * turn);
                for c in &p.charts {
                    let got = chart_span(&s.theme, &p, c, w, &lines);
                    assert_eq!(got, want, "{name} {} at {w}", c.id);
                }
                // Each number stands under its slot's first cell.
                let numbers = lines.iter().map(|l| text(std::slice::from_ref(l)));
                let last = &p.slots.last().unwrap().label;
                let row: Vec<char> = numbers
                    .filter(|r| r.split_whitespace().last() == Some(last))
                    .find(|r| r.starts_with(&" ".repeat(GUTTER)))
                    .unwrap_or_else(|| {
                        // Words stand on that row too.
                        lines
                            .iter()
                            .map(|l| text(std::slice::from_ref(l)))
                            .find(|r| r.starts_with(&" ".repeat(GUTTER + 1)) && r.contains(last))
                            .unwrap()
                    })
                    .chars()
                    .collect();
                for (at, label) in label_places(&p, turn) {
                    let x = GUTTER + 1 + at;
                    let there: String = row[x..x + label.chars().count()].iter().collect();
                    assert_eq!(there, label, "{name} at {w}");
                }
            }
        }
    }

    #[test]
    fn the_last_turn_and_the_fold_keep_their_labels() {
        let p = build_page(&turns(300), 62).page;
        let places = label_places(&p, 3);
        assert_eq!(places[0], (0, "‹286".to_string()));
        assert_eq!(places.last().unwrap(), &(42, "300".to_string()));
        for w in places.windows(2) {
            assert!(w[1].0 > w[0].0 + w[0].1.chars().count(), "{places:?}");
        }
    }

    /// The colours of the text on a page, charts and their keys left out.
    fn text_colours(lines: &[Line]) -> Vec<(String, Option<Color>)> {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|s| s.content.chars().any(|c| c.is_alphanumeric()))
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    }

    #[test]
    fn warning_colours_are_verdicts_only() {
        let loud = |s: &State| {
            [
                s.theme.warn().fg,
                s.theme.crit().fg,
                Some(role_color(&s.theme, Role::Warn)),
                Some(role_color(&s.theme, Role::Crit)),
            ]
        };
        let mut calm = session(&[30_000, 60_000, 90_000]);
        calm.theme = fixture("b").theme;
        for w in WIDTHS {
            for (s, fg) in text_colours(&rows_of(&calm, w)) {
                assert!(!loud(&calm).contains(&fg), "{w}: {s}");
            }
            // Past every line only the level and the limit's label are loud.
            let mut busy = busy(60);
            busy.theme = calm.theme.clone();
            let mut spend = 0;
            for (s, fg) in text_colours(&rows_of(&busy, w)) {
                let may = ["Watch", "Act", "300k"].contains(&s.as_str());
                assert!(may || !loud(&busy).contains(&fg), "{w}: {s}");
                spend += s.contains("at API prices") as usize;
            }
            assert_eq!(spend, 1, "{w}");
        }
    }

    #[test]
    fn the_limits_are_loud_only_at_a_threshold() {
        let mut s = session(&[30_000]);
        s.theme = fixture("b").theme;
        for (five, style) in [
            (8.0, s.theme.dim()),
            (96.0, s.theme.warn().add_modifier(Modifier::BOLD)),
        ] {
            s.limits = Some(crate::ui::state::Limits {
                five_hour_pct: five,
                seven_day_pct: 28.0,
                ..Default::default()
            });
            for w in WIDTHS {
                let lines = rows_of(&s, w);
                let said = lines.iter().flat_map(|l| &l.spans);
                let said: Vec<_> = said.filter(|x| x.content.contains("% of 5")).collect();
                assert_eq!(said.len(), 1, "{w}");
                // The level in words too: no meaning by colour alone.
                let watch = said[0].content.starts_with("Watch ");
                assert_eq!(watch, five > 80.0, "{w}: {}", said[0].content);
                assert_eq!(said[0].style, style, "{five} at {w}");
            }
        }
    }

    /// The way to `5` is on every page, however long the limits' words.
    #[test]
    fn work_keeps_its_place_beside_the_limits() {
        let mut s = session(&[30_000]);
        for five in [None, Some(100.0)] {
            s.limits = five.map(|p| crate::ui::state::Limits {
                five_hour_pct: p,
                seven_day_pct: 100.0,
                ..Default::default()
            });
            for w in 24..=130 {
                let lines = text(&rows_of(&s, w));
                assert!(lines.contains("5: Work"), "{five:?} at {w}:\n{lines}");
                assert!(lines.contains("2: Limits"), "{five:?} at {w}");
            }
        }
    }

    /// The act line above the body names the nudge; the page does not again.
    #[test]
    fn the_page_leaves_the_advice_to_the_act_line() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/session-b.jsonl");
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.caps = Caps::full();
        crate::attach::attach_headless(&mut app, &path, SessionInfo::from_fixture(&path));
        let mut d = app.dashboard();
        assert!(d.act.nudge.is_some(), "fixture B has a nudge");
        d.overview = Some(build_page(&app.state, 122));
        let headline: String = d.act.short.iter().map(|s| s.text.as_str()).collect();
        let headline = headline.trim_start_matches('▸').trim().to_string();
        let all = crate::ui::dashboard::compose(&app.state.theme, &d, 122, 60, 0, false);
        let page = page_rows(&app.state.theme, &d.overview.as_ref().unwrap().page, 122);
        let all = text(&all);
        assert!(!headline.is_empty() && !text(&page).contains(&headline));
        assert!(all.contains("1: Context"), "{all}");
        assert_eq!(all.matches(&headline).count(), 1, "{headline}\n{all}");
    }

    #[test]
    fn ascii_and_colourless_pages_say_the_same() {
        let theme = |caps: Caps| Theme::bundled("default-dark").unwrap().for_caps(caps);
        for name in ["b", "r", "t"] {
            let s = fixture(name);
            for w in WIDTHS {
                let p = build_page(&s, w).page;
                let caps = Caps::full();
                let plain = page_rows(
                    &theme(Caps {
                        ascii: true,
                        ..caps
                    }),
                    &p,
                    w,
                );
                assert!(text(&plain).is_ascii(), "{name} at {w}: {}", text(&plain));
                let mono = page_rows(&theme(Caps { mono: true, ..caps }), &p, w);
                assert_eq!(text(&mono), text(&page_rows(&s.theme, &p, w)));
                for sp in mono.iter().flat_map(|l| &l.spans) {
                    for c in [sp.style.fg, sp.style.bg].into_iter().flatten() {
                        assert_eq!(c, Color::Reset, "{name} at {w}: {sp:?}");
                    }
                }
            }
        }
    }
}
