//! The Agents page's geometry and its rows (#90), from [`crate::agents_page`]:
//! the bars and lines of [`super::timeline`], every helper that failed or still
//! works, the team, the workflow runs, what runs in the background and the
//! servers that need you. Under 60 columns there are no lines, up to 99 the
//! groups stand under the chart, from 100 beside it; without any group the page
//! is always stacked. `plugin/hooks/views/agents-page.tsx` is the twin of this
//! file, row for row; the button, the row under it and the `›` of a run and of
//! the last line are the pane's alone, because here keys do what they do.

use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

use super::coach_page::{line_of, spared, Block, Cell};
use super::files_page::{chars, wrapped};
use super::fmt::clip;
use super::overview_view::role_color;
use super::timeline::{self, Note, Paint, Part, Scale};
use crate::agents_page::{
    AgentsPage, Helper, Mate, MateState, RunLine, Spent, Task, TeamPart, Work,
};
use crate::theme::Theme;
use crate::ui::overview_page::Form;

/// A mark and a blank, before a name.
const MARK: usize = 2;
/// `›` in a row's last cell, and a blank before it: every sum ends there.
const PRESS: usize = 2;
/// The cells between the two columns.
const GAP: usize = 3;
/// Between a name and what stands at the row's end.
const APART: usize = 2;
/// A teammate's model, word and context, and its cost: the row without its name.
const MODEL: usize = 11;
const WORD: usize = 10;
const CONTEXT: usize = 5;
/// The column's least; it grows with the cost, a blank before it.
const COST: usize = 8;
/// The name's column is no narrower than this where there is room.
const NAMES: usize = 10;
/// From here on a teammate has one row, where every name has the room.
const ONE_ROW: usize = 58;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells of the chart, its notes and the helpers.
    pub t: usize,
    /// The groups'.
    pub words: usize,
    /// The rows of the bars.
    pub rows: usize,
    /// The cells of a teammate's name, where all of them have one row.
    pub n: Option<usize>,
}

pub fn layout(p: &AgentsPage, columns: u16) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let has_groups =
        p.team.is_some() || !p.runs.is_empty() || !p.background.is_empty() || p.servers.is_some();
    let form = match Form::of(columns) {
        // Nothing to put beside the chart.
        Form::Beside if !has_groups => Form::Stacked,
        form => form,
    };
    let beside = (35 + inner.saturating_sub(98) / 4).min(60);
    let (t, words) = match form {
        Form::Beside => (inner - beside - GAP, beside),
        _ => (inner, inner),
    };
    let mates = || p.team.iter().flat_map(|t| &t.rows);
    let longest = mates().map(|m| chars(&m.name)).max().unwrap_or(0);
    let costs = mates().filter_map(|m| m.cost.as_ref());
    let cost = costs.map(|c| chars(c) + 1).max().unwrap_or(0).max(COST);
    let others = MARK + 1 + MODEL + WORD + CONTEXT + IN_CONTEXT.len() + cost + PRESS;
    Layout {
        form,
        t,
        words,
        rows: if form == Form::Narrow { 4 } else { 6 },
        n: (words >= ONE_ROW && longest + others <= words)
            .then(|| longest.max(NAMES).min(words - others)),
    }
}

const IN_CONTEXT: &str = " in context";

/// A turn's bar: its helpers at the bottom, a failed one lowest, what Claude
/// did itself above them.
fn parts(turns: &[Spent]) -> Vec<Vec<Part>> {
    let of = |t: &Spent| {
        [
            (t.failed, Paint::Failed),
            (t.helpers, Paint::Strong),
            (t.usd - t.helpers - t.failed, Paint::Plain),
        ]
        .into_iter()
        // What rounding leaves is no part.
        .filter(|(usd, _)| *usd > 1e-5)
        .map(|(value, paint)| Part { value, paint })
        .collect()
    };
    turns.iter().map(of).collect()
}

fn mark(w: Work) -> (char, Role) {
    match w {
        Work::Failed => ('✗', Role::Crit),
        Work::Stopped => ('■', Role::Dim),
        Work::Running | Work::Unfinished => ('◐', Role::Dim),
        Work::Done => ('✓', Role::Ok),
    }
}

fn mate_mark(s: MateState) -> (char, Role) {
    match s {
        MateState::Working => ('●', Role::Accent),
        MateState::Idle => ('○', Role::Dim),
        MateState::Finished => ('✓', Role::Ok),
        MateState::Failed => ('✗', Role::Crit),
        MateState::Missing => ('—', Role::Warn),
    }
}

/// `3m 22s, ≈$0.36, turn 3`.
fn with_turn(said: &str, turn: Option<usize>) -> String {
    match turn {
        Some(t) if said.is_empty() => format!("turn {t}"),
        Some(t) => format!("{said}, turn {t}"),
        None => said.into(),
    }
}

struct Draw<'t> {
    t: &'t Theme,
    p: &'t AgentsPage,
    l: Layout,
    s: Scale,
}

impl Draw<'_> {
    fn put(&self, b: &mut Block, row: usize, x: usize, text: &str, style: Style) {
        b.put(row, x, &self.t.coach_text(text), style);
    }

    /// `text` ending where every sum ends.
    fn put_end(&self, b: &mut Block, row: usize, w: usize, text: &str, style: Style) {
        let x = w.saturating_sub(PRESS + chars(text));
        self.put(b, row, x, text, style);
    }

    fn mark(&self, b: &mut Block, row: usize, (glyph, role): (char, Role)) {
        let style = timeline::role_mark(self.t, role);
        self.put(b, row, 0, &glyph.to_string(), style);
    }

    fn bold(&self) -> Style {
        Style::default().fg(self.t.fg).add_modifier(Modifier::BOLD)
    }

    fn words(&self, b: &mut Block, x: usize, w: usize, text: &str, style: Style) {
        for text in wrapped(text, w) {
            let row = b.row();
            self.put(b, row, x, &text, style);
        }
    }

    fn chart(&self, b: &mut Block) {
        let (p, l, dim) = (self.p, &self.l, self.t.dim());
        if let Some(headline) = &p.headline {
            self.words(b, 0, l.t, headline, self.bold());
        }
        let is_narrow = l.form == Form::Narrow;
        if let Some(c) = &p.caption {
            let said = match self.s.older {
                0 => c.all.map(String::from),
                n => c.folded.map(|s| s.replace("{n}", &n.to_string())),
            };
            // A key where a bar has its colour: the older turns' has none.
            let shown = &p.turns[self.s.older.min(p.turns.len())..];
            let keys: Vec<(Paint, [&str; 2])> = c
                .keys
                .iter()
                .map(|k| match k.paint {
                    "failed" => (Paint::Failed, k.words),
                    _ => (Paint::Strong, k.words),
                })
                .filter(|(paint, _)| {
                    let is_there = |p: &Vec<Part>| p.iter().any(|p| p.paint == *paint);
                    parts(shown).iter().any(is_there)
                })
                .collect();
            b.rows
                .extend(timeline::caption(self.t, &said, &keys, l.t).rows);
        }
        if !p.turns.is_empty() {
            if !is_narrow {
                b.row();
            }
            let lines = p.helpers.iter().filter(|h| h.has_line);
            let bold: Vec<usize> = lines.filter_map(|h| h.turn).collect();
            let bars = timeline::bars(self.t, &parts(&p.turns), &bold, self.s, l.t, l.rows);
            b.rows.extend(bars.rows);
        }
        if let Some(none) = p.none {
            if p.caption.is_some() && !is_narrow {
                b.row();
            }
            self.words(b, 0, l.t, none, dim);
        }
        if is_narrow && !p.helpers.is_empty() {
            b.row();
        }
        let (mut lined, mut others): (Vec<&Helper>, Vec<&Helper>) =
            p.helpers.iter().partition(|h| h.has_line && !is_narrow);
        // A name that no place beside a line has the room for has a row of its
        // own, and says its turn itself.
        while let Some(i) = timeline::first_cut(&self.notes(&lined), self.s, l.t) {
            others.push(lined.remove(i));
        }
        // The lines' first row stands between them and the chart, else a blank.
        if lined.is_empty() && !others.is_empty() && !is_narrow {
            b.row();
        }
        b.rows
            .extend(timeline::notes(self.t, &self.notes(&lined), self.s, l.t).rows);
        others.sort_by_key(|h| p.helpers.iter().position(|x| std::ptr::eq(x, *h)));
        for h in others {
            self.helper(b, h);
        }
        if let Some(more) = &p.more {
            self.words(b, MARK, l.t.saturating_sub(MARK), more, dim);
        }
    }

    fn notes<'h>(&self, helpers: &[&'h Helper]) -> Vec<Note<'h>> {
        let of = |h: &&'h Helper| {
            let turn = h.turn?;
            let older = Some(turn).filter(|t| *t <= self.s.older);
            Some(Note {
                turn,
                names: &h.names,
                said: h.said.iter().map(|s| with_turn(s, older)).collect(),
                mark: mark(h.state),
                line: Role::Dim,
            })
        };
        helpers.iter().filter_map(of).collect()
    }

    /// A helper without a line: in one row where its name has the room, else
    /// what is said stands below the name.
    fn helper(&self, b: &mut Block, h: &Helper) {
        let (w, dim) = (self.l.t, self.t.dim());
        let said = h.said.each_ref().map(|s| with_turn(s, h.turn));
        let room = |s: &str| w.saturating_sub(MARK + APART + chars(s) + PRESS);
        let row = b.row();
        self.mark(b, row, mark(h.state));
        // The name whole before all that is said, and with its state's words.
        let mut both = h
            .names
            .iter()
            .flat_map(|n| said.iter().map(move |s| (n, s)));
        let fits = both.find(|(n, s)| chars(n) <= room(s));
        match fits.filter(|_| self.l.form != Form::Narrow) {
            Some((name, said)) => {
                self.put(b, row, MARK, name, self.bold());
                self.put_end(b, row, w, said, dim);
            }
            None => {
                let w = w.saturating_sub(MARK);
                let whole = h.names.iter().find(|n| chars(n) <= w);
                self.words_from(b, row, whole.unwrap_or(&h.names[0]), w, self.bold());
                self.words(b, MARK, w, &said[0], dim);
            }
        }
    }

    /// `text` right of the mark, from a row that is there already.
    fn words_from(&self, b: &mut Block, row: usize, text: &str, w: usize, style: Style) {
        for (i, text) in wrapped(text, w).iter().enumerate() {
            let row = if i == 0 { row } else { b.row() };
            self.put(b, row, MARK, text, style);
        }
    }

    /// The cells of a group's words between its name and what ends the row.
    fn head_room(&self, title: &str, end: Option<&str>) -> usize {
        let end = end.map_or(0, |s| chars(s) + 1);
        self.l
            .words
            .saturating_sub(chars(title) + APART + end + PRESS)
    }

    /// A group's name, its words and its sum; the words go on below where the
    /// row is too short, right of the name.
    fn head(&self, b: &mut Block, title: &str, words: &str, end: Option<&str>, is_sum: bool) {
        let (w, dim) = (self.l.words, self.t.dim());
        let at = chars(title) + APART;
        let rows = wrapped(words, self.head_room(title, end));
        let end = end.unwrap_or("");
        for (i, text) in rows.iter().enumerate() {
            let row = b.row();
            if i == 0 {
                self.put(b, row, 0, title, self.bold());
                let style = if is_sum { self.bold() } else { dim };
                self.put_end(b, row, w, end, style);
            }
            self.put(b, row, at, text, dim);
        }
    }

    /// The commands and how long they run, all in the long form where every
    /// name has the room beside it, else in the short one; below its name where
    /// that has none either.
    fn background(&self, b: &mut Block, all: &[Task]) {
        const TITLE: &str = "Background";
        let has_room = |t: &Task, time: &str| chars(&t.name) <= self.head_room(TITLE, Some(time));
        let is_long = |t: &Task| {
            // Two blanks: with one, a name and `42 minutes` read as one text.
            let apart = |time: &String| has_room(t, &format!(" {time}"));
            t.time.as_ref().is_none_or(|time| apart(&time[0]))
        };
        let form = usize::from(!all.iter().all(is_long));
        for (i, t) in all.iter().enumerate() {
            let title = if i == 0 { TITLE } else { "          " };
            let time = t.time.as_ref().map(|time| time[form].as_str());
            let beside = time.filter(|time| has_room(t, time));
            self.head(b, title, &t.name, beside, false);
            if let Some(time) = time.filter(|_| beside.is_none()) {
                let row = b.row();
                self.put_end(b, row, self.l.words, time, self.t.dim());
            }
        }
    }

    fn team(&self, b: &mut Block, t: &TeamPart) {
        let words = match t.total {
            Some(total) => total.map(|s| format!("{}, {s}", t.words)),
            None => [t.words.clone(), t.words.clone()],
        };
        let room = self.head_room("Team", t.cost.as_deref());
        match words.iter().find(|s| chars(s) <= room) {
            Some(words) => self.head(b, "Team", words, t.cost.as_deref(), true),
            None => {
                let row = b.row();
                self.put(b, row, 0, "Team", self.bold());
                let cost = t.cost.as_deref().unwrap_or("");
                self.put_end(b, row, self.l.words, cost, self.bold());
                let w = self.l.words.saturating_sub(MARK);
                let words = words.iter().find(|s| chars(s) <= w).unwrap_or(&words[0]);
                self.words(b, MARK, w, words, self.t.dim());
            }
        }
        for m in &t.rows {
            self.mate(b, m);
        }
        if let Some(more) = &t.more {
            let (w, dim) = (self.l.words, self.t.dim());
            self.words(b, MARK, w.saturating_sub(MARK), &more.words, dim);
            if let Some(cost) = &more.cost {
                // Below the words where they leave it no room.
                let last = b.rows.len() - 1;
                let is_beside = MARK + chars(&more.words) + APART + chars(cost) + PRESS <= w;
                let row = if is_beside { last } else { b.row() };
                self.put_end(b, row, w, cost, dim);
            }
        }
    }

    fn mate(&self, b: &mut Block, m: &Mate) {
        let w = self.l.words;
        let (dim, fg) = (self.t.dim(), Style::default().fg(self.t.fg));
        let cost = m.cost.as_deref().unwrap_or("");
        let row = b.row();
        self.mark(b, row, mate_mark(m.state));
        self.put_end(b, row, w, cost, self.bold());
        if let Some(n) = self.l.n {
            self.put(b, row, MARK, &m.name, self.bold());
            let mut x = MARK + n + 1;
            self.put(b, row, x, &clip(&m.model, MODEL - 1), dim);
            x += MODEL;
            self.put(b, row, x, &m.word, fg);
            x += WORD;
            if let Some(context) = &m.context {
                self.put(b, row, x, &format!("{context:>CONTEXT$}"), fg);
                self.put(b, row, x + CONTEXT, IN_CONTEXT, dim);
            }
            return;
        }
        let context = m.context.as_ref().map(|c| format!("{c}{IN_CONTEXT}"));
        let model = Some(m.model.clone()).filter(|m| !m.is_empty());
        let mut under: Vec<String> = model.into_iter().chain(context).collect();
        let room = w.saturating_sub(MARK + 1 + chars(cost) + PRESS);
        if chars(&m.name) + APART + chars(&m.word) <= room {
            self.put(b, row, MARK, &m.name, self.bold());
            self.put(b, row, MARK + chars(&m.name) + APART, &m.word, fg);
        } else {
            self.words_from(b, row, &m.name, room, self.bold());
            under.insert(0, m.word.clone());
        }
        self.words(b, MARK, w.saturating_sub(MARK), &under.join(", "), dim);
    }

    fn run(&self, b: &mut Block, title: &str, r: &RunLine) {
        let from = b.rows.len();
        self.head(b, title, &r.words, r.cost.as_deref(), true);
        // In colour too, where it has not been broken.
        let Some(failed) = &r.failed else { return };
        for row in from..b.rows.len() {
            let mut text = String::new();
            b.rows[row].iter().for_each(|c| c.0.push_to(&mut text));
            if let Some(i) = text.rfind(failed.as_str()) {
                let style = Style::default().fg(role_color(self.t, Role::Crit));
                self.put(b, row, chars(&text[..i]), failed, style);
            }
        }
    }

    /// The team, the runs, what runs in the background, the servers and the
    /// line to them all; a blank row before each of them.
    fn groups(&self, b: &mut Block) {
        let (p, w, dim) = (self.p, self.l.words, self.t.dim());
        if let Some(t) = &p.team {
            b.row();
            self.team(b, t);
        }
        if !p.runs.is_empty() || !p.background.is_empty() {
            b.row();
        }
        for (i, r) in p.runs.iter().enumerate() {
            self.run(b, if i == 0 { "Workflow" } else { "        " }, r);
        }
        if let Some(more) = &p.runs_more {
            self.head(b, "        ", more, None, false);
        }
        self.background(b, &p.background);
        if let Some(more) = &p.background_more {
            self.head(b, "          ", more, None, false);
        }
        if let Some(s) = &p.servers {
            b.row();
            for l in &s.lines {
                let from = b.rows.len();
                self.words(b, MARK, w.saturating_sub(MARK), &l.text, self.bold());
                let mark = match l.state {
                    "login" => ('◆', Role::Warn),
                    "failed" => ('✗', Role::Crit),
                    _ => ('■', Role::Warn),
                };
                self.mark(b, from, mark);
            }
        }
        if let Some(list) = &p.list {
            b.row();
            let row = b.row();
            let w = w.saturating_sub(PRESS);
            let fits = list.iter().find(|s| chars(s) <= w).unwrap_or(&list[1]);
            self.put(b, row, 0, &clip(fits, w), dim);
        }
    }

    fn rows(&self) -> Vec<Vec<Cell>> {
        let l = &self.l;
        let mut left = Block::new(l.t);
        if l.form != Form::Narrow {
            left.row();
        }
        self.chart(&mut left);
        if l.form != Form::Beside {
            self.groups(&mut left);
            return left.rows;
        }
        // Its own blank row is the page's first.
        let mut right = Block::new(l.words);
        self.groups(&mut right);
        left.beside(right, GAP)
    }
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &AgentsPage, columns: u16) -> Vec<Line<'a>> {
    let l = layout(p, columns);
    let s = timeline::scale(p.turns.len(), l.t);
    let rows = Draw { t, p, l, s }.rows();
    rows.into_iter().map(line_of).collect()
}

/// The `height` rows from `top` on, and the largest `top`: with too few for
/// the page the blank ones go first.
pub fn page_rows_at<'a>(
    t: &Theme,
    p: &AgentsPage,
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
    use crate::agents_page::page;
    use crate::agents_page::tests_support::*;
    use crate::cells::Cells;
    use crate::theme::Caps;
    use crate::ui::State;

    const WIDTHS: [u16; 6] = [46, 50, 62, 80, 105, 190];

    fn dark(caps: Caps) -> Theme {
        Theme::bundled("default-dark").unwrap().for_caps(caps)
    }

    fn made_up() -> [(&'static str, State); 15] {
        [
            ("drawing", drawing()),
            ("none", none()),
            ("one", one("done")),
            ("twenty", twenty()),
            ("failed", failed()),
            ("team", team()),
            ("workflow", live_run()),
            ("background", in_background()),
            ("servers", servers()),
            ("long", long()),
            ("start", start()),
            ("names", names()),
            ("hours", for_hours()),
            ("crowd", crowd()),
            ("costly", costly()),
        ]
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &AgentsPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &AgentsPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    #[test]
    fn layout_fits_every_width() {
        let (with, without) = (page(&drawing()), page(&twenty()));
        for w in 1..=300u16 {
            let inner = (w as usize).saturating_sub(2).max(1);
            for p in [&with, &without] {
                let l = layout(p, w);
                match l.form {
                    Form::Beside => assert_eq!(l.words + GAP + l.t, inner, "{w}: {l:?}"),
                    _ => assert_eq!((l.t, l.words), (inner, inner), "{w}: {l:?}"),
                }
                assert_eq!(l.n.is_some(), l.words >= ONE_ROW, "{w}: {l:?}");
                if let Some(n) = l.n {
                    assert!(n >= 8 && n + 50 <= l.words, "{w}: {l:?}");
                }
            }
        }
        let at = |w| layout(&with, w);
        assert_eq!((at(62).t, at(62).n, at(62).rows), (60, Some(10), 6));
        assert_eq!((at(100).words, at(100).t), (35, 60));
        assert_eq!((at(200).words, at(200).t), (60, 135));
        assert_eq!(
            [59, 60, 99, 100].map(|w| at(w).form),
            [Form::Narrow, Form::Stacked, Form::Stacked, Form::Beside]
        );
        assert_eq!(layout(&without, 100).form, Form::Stacked);
    }

    /// No name is cut at any width: it goes on below, right of its mark.
    #[test]
    fn every_name_is_whole() {
        let mut all: Vec<(&str, State)> = made_up().into();
        for name in ["a", "d", "r"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("fixtures/session-{name}.jsonl"));
            let info = crate::ui::state::SessionInfo::from_fixture(&path);
            all.push((name, crate::load::state_from(&path, info)));
        }
        for (name, s) in all {
            let p = page(&s);
            for w in 46..=200u16 {
                let l = layout(&p, w);
                let rows = rows(&p, w);
                let part = |from: usize, n: usize| -> String {
                    let cells = rows.iter().map(|r| r.chars().skip(from).take(n));
                    let rows: Vec<String> = cells.map(|c| c.collect()).collect();
                    let text = rows.join(" ");
                    text.split_whitespace().collect::<Vec<_>>().join(" ")
                };
                let left = part(1, l.t);
                for h in &p.helpers {
                    let is_there = h.names.iter().any(|n| left.contains(n.as_str()));
                    assert!(is_there, "{name} at {w}: {}\n{rows:#?}", h.names[0]);
                }
                let right = match l.form {
                    Form::Beside => part(1 + l.t + GAP, l.words),
                    _ => left,
                };
                for m in p.team.iter().flat_map(|t| &t.rows) {
                    let want = format!("{} {}", mate_mark(m.state).0, m.name);
                    assert!(right.contains(&want), "{name} at {w}: {want}\n{rows:#?}");
                    // Its cost stands apart from what is before it.
                    let cost = m.cost.as_deref().unwrap_or("");
                    assert!(
                        right.contains(&format!(" {cost}")),
                        "{name} at {w}: {cost}\n{rows:#?}"
                    );
                }
                // Nor what is said of those without a row, or their cost.
                if let Some(more) = p.team.as_ref().and_then(|t| t.more.as_ref()) {
                    for want in [Some(&more.words), more.cost.as_ref()] {
                        let want = want.map_or("", |s| s);
                        assert!(right.contains(want), "{name} at {w}: {want}\n{rows:#?}");
                    }
                }
            }
        }
    }

    /// However long it runs: the time gives way, then has a row of its own.
    #[test]
    fn a_background_name_is_never_broken_for_its_time() {
        const MINUTE: i64 = 60_000;
        let mut s = for_hours();
        let since = s.now_ms - (11 * 60 + 41) * MINUTE;
        for minutes in [21, 59, 71, 600, 701, 1_439, 1_511, 50_000] {
            s.now_ms = since + minutes * MINUTE;
            let p = page(&s);
            for w in 46..=200u16 {
                let rows = rows(&p, w);
                for t in &p.background {
                    let is_whole = rows.iter().any(|r| r.contains(&t.name));
                    assert!(is_whole, "{minutes} at {w}: {}\n{rows:#?}", t.name);
                }
            }
        }
        // One as wide as the column: its time stands below.
        let mut p = page(&s);
        p.background[1].name = "a command of 21 cells".into();
        let rows = rows(&p, 100);
        let at = rows
            .iter()
            .position(|r| r.contains("a command of 21 cells"));
        let below = rows[at.unwrap() + 1].trim_end();
        assert!(
            below.ends_with(&p.background[1].time.as_ref().unwrap()[1]),
            "{rows:#?}"
        );
    }

    /// A command and its time are two texts; `41m 00s` needs no second blank.
    #[test]
    fn a_time_stands_apart_from_its_command() {
        for s in [in_background(), for_hours()] {
            let p = page(&s);
            for w in 46..=200u16 {
                for t in &p.background {
                    let near = format!("{} {}", t.name, t.time.as_ref().unwrap()[0]);
                    let is_near = rows(&p, w).iter().any(|r| r.contains(&near));
                    assert!(!is_near, "{near} at {w}");
                }
            }
        }
    }

    /// The drawing's figures are made up; the real sentences of every state
    /// have the row it gives them.
    #[test]
    fn every_sentence_fits_at_62_columns() {
        let whole = |rows: &[String], text: &str| {
            let n = rows.iter().filter(|r| r.contains(text)).count();
            assert_eq!(n, 1, "{text}: {rows:#?}");
        };
        for how in ["failed", "stopped", "running", "done", "unfinished"] {
            let alive = how != "unfinished";
            let of = |last: usize| {
                let mut s = session(last, |s, t| {
                    if t + 2 == last {
                        let how = if alive { how } else { "running" };
                        helper(s, t, "Run the test suite", how, 202, 0.36);
                    }
                    if t + 1 == last {
                        tests_ran(s, t, PASSED, "");
                    }
                });
                s.session.alive = alive;
                page(&s)
            };
            // Turns of one, two and three digits.
            for last in [3, 14, 120] {
                let p = of(last);
                let rows = rows(&p, 62);
                whole(&rows, p.headline.as_ref().unwrap());
                whole(&rows, &p.helpers[0].names[0]);
                whole(&rows, p.helpers[0].said[0].trim_start_matches('≈'));
            }
        }
        for n in [2, 9] {
            let p = page(&session(120, |s, t| {
                if (112 - n..112).contains(&t) {
                    helper(s, t, "Run the test suite", "failed", 202, 0.1);
                }
                if t == 113 {
                    tests_ran(s, t, PASSED, "");
                }
            }));
            whole(&rows(&p, 62), p.headline.as_ref().unwrap());
        }
        for s in [team(), drawing()] {
            let p = page(&s);
            let rows = rows(&p, 62);
            let t = p.team.unwrap();
            whole(
                &rows,
                &format!("Team  {}, {}", t.words, t.total.unwrap()[0]),
            );
            for m in &t.rows {
                whole(&rows, &format!("{:<10} {}", m.name, m.model));
            }
        }
        let p = page(&live_run());
        whole(&rows(&p, 62), &format!("Workflow  {}", p.runs[0].words));
        let p = page(&servers());
        for l in &p.servers.as_ref().unwrap().lines {
            whole(&rows(&p, 62), &l.text);
        }
    }

    #[test]
    fn the_lines_are_the_drawings() {
        let rows = rows(&page(&drawing()), 62);
        let from = rows.iter().position(|r| r.contains("╰")).unwrap() - 1;
        let want = "
                  │                       │           │
                  ╰ ✓ Explore the parser  │           │
                      1m 10s, ≈$0.18      │           │
 ✗ Run the test suite failed ─────────────╯           │
   3m 22s, ≈$0.36                                     │
 ◐ Review the diff, still running ────────────────────╯
   2m 04s, ≈$0.41 so far";
        assert_eq!(
            rows[from..from + 7].join("\n"),
            want.trim_start_matches('\n')
        );
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/agents-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn agents_page_snapshots() {
        let mut pages: Vec<String> = Vec::new();
        for (name, s) in made_up() {
            let p = page(&s);
            for w in WIDTHS {
                let lines = rows(&p, w);
                for l in &lines {
                    assert!(l.cells() < w as usize, "{name} at {w}: {l}");
                }
                insta::assert_snapshot!(format!("agents_page_{name}_{w}"), lines.join("\n"));
            }
            let page = serde_json::to_string(&p).unwrap();
            pages.push(format!("\"{name}\": {page}"));
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/agents-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "agents-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test agents_page_snapshots"
        );
    }

    /// By its mark and the end of its name.
    #[test]
    fn every_helper_that_needs_a_look_is_on_the_page() {
        for s in [failed(), twenty(), long()] {
            let p = page(&s);
            for w in 40..=200u16 {
                let rows = rows(&p, w);
                for state in [Work::Failed, Work::Running] {
                    let glyph = format!("{} ", mark(state).0);
                    let want = p.helpers.iter().filter(|h| h.state == state);
                    let there = rows
                        .iter()
                        .map(|r| r.matches(&glyph).count())
                        .sum::<usize>();
                    assert_eq!(there, want.clone().count(), "{w}: {rows:#?}");
                    for h in want {
                        let end = |n: &String| n.chars().skip(chars(n) - 6).collect::<String>();
                        let ends: Vec<String> = h.names.iter().map(end).collect();
                        let is_there = |r: &String| ends.iter().any(|e| r.contains(e));
                        assert!(rows.iter().any(is_there), "{w}: {}", h.names[0]);
                    }
                }
            }
        }
    }

    /// Only a blank row goes, and nothing has to be scrolled for.
    #[test]
    fn the_drawing_fits_30_rows() {
        let (t, p) = (dark(Caps::full()), page(&drawing()));
        for w in 60..=99u16 {
            // One of them is the view bar's.
            assert_eq!(page_rows_at(&t, &p, w, 29, 0).1, 0, "{w}");
            assert!(page_rows(&t, &p, w).len() <= 30, "{w}");
        }
    }

    #[test]
    fn a_long_page_scrolls() {
        let (t, p) = (dark(Caps::full()), page(&failed()));
        let seen = |top| {
            let (rows, max) = page_rows_at(&t, &p, 62, 15, top);
            assert!(rows.len() <= 15);
            (rows.iter().map(text).collect::<Vec<_>>(), max)
        };
        let (first, max) = seen(0);
        assert!(max > 0);
        let mut all = first;
        for top in 1..=max {
            all.push(seen(top).0.pop().unwrap());
        }
        let words = |rows: Vec<String>| -> Vec<String> {
            rows.into_iter().filter(|r| !r.is_empty()).collect()
        };
        assert_eq!(words(all), words(rows(&p, 62)));
        assert_eq!(seen(max + 7), seen(max));
        assert_eq!(page_rows_at(&t, &p, 62, 99, 5).1, 0);
    }

    #[test]
    fn the_page_reads_without_colour() {
        use ratatui::style::Color;
        let caps = Caps::full();
        for (name, s) in made_up() {
            let p = page(&s);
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
        let mono = dark(Caps { mono: true, ..caps });
        let mono = drawn(&mono, &page(&drawing()), 62).join("\n");
        for part in [
            "██ a helper ▚▚ a helper that failed",
            "▒▒▒",
            "▚▚▚",
            "✗ Run the test suite failed ───",
            "● parser",
            "◆ playwright",
        ] {
            assert!(mono.contains(part), "{part}: {mono}");
        }
        // No two states share a mark, but for the two that say it in words.
        let marks = [Work::Failed, Work::Stopped, Work::Running, Work::Done].map(|w| mark(w).0);
        let distinct: std::collections::BTreeSet<char> = marks.into_iter().collect();
        assert_eq!(distinct.len(), 4);
    }

    #[test]
    fn red_is_for_what_failed() {
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let red = Some(role_color(&t, Role::Crit));
            let has_red = |s: &State| {
                let rows = page_rows(&t, &page(s), 62);
                let mut spans = rows.iter().flat_map(|l| &l.spans);
                spans.any(|s| s.style.fg == red || s.style.bg == red)
            };
            for s in [
                none(),
                one("done"),
                one("running"),
                one("stopped"),
                in_background(),
            ] {
                assert!(!has_red(&s), "{name}");
            }
            for s in [one("failed"), live_run(), team(), servers()] {
                assert!(has_red(&s), "{name}");
            }
        }
    }
}
