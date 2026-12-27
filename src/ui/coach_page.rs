//! The Coach page's geometry and its rows (#88), from `page` of the coach
//! object. Under 60 columns the chart is one row, up to 99 the words stand
//! below it, from 100 beside it. `plugin/hooks/views/coach-page.tsx` is the
//! twin of this file, row for row; the buttons and the `›` of the tests' row
//! are the pane's alone, because here keys do what they do.

use crate::cells::Cells;
use cctop_charts::Role;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::overview_view::{ascii, chart_rows, role_color, role_style, track_style};
use crate::advisor::{Run, Urgency};
use crate::coach_page::{CoachPage, Lane, Slot};
use crate::theme::Theme;
use crate::ui::overview_page::Form;

/// Right of the hill with a tip to start fresh: a gap of 4, then 14 cells for
/// the block after `/clear` and its words.
const AFTER: usize = 18;
/// Where the block starts in them, and how wide it is.
const BLOCK: (usize, usize) = (9, 6);
/// Where the words above it and its name start.
const AFTER_WORDS: usize = 4;
/// The widest column of a turn: few turns make wide ones.
const WIDEST: usize = 8;
/// `Cache ` and `Tests `.
const NAME: usize = 6;
/// Between the large number and the words beside it.
const LABEL_GAP: usize = 3;
/// The row of the chart those words start on.
const LABEL_ROW: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub form: Form,
    /// The cells between the margins of one.
    pub inner: usize,
    /// The cells of the chart, the cache and the tests.
    pub left: usize,
    /// The cells of the band, the sentences and the prompt.
    pub words: usize,
    /// The chart's rows.
    pub rows: usize,
    /// The least cells a turn takes.
    pub base: usize,
    /// The turns that fit.
    pub slots: usize,
    /// Whether the block after `/clear` has its place.
    pub after: bool,
}

pub fn layout(columns: u16, after: bool) -> Layout {
    let inner = (columns as usize).saturating_sub(2).max(1);
    let form = Form::of(columns);
    let words = match form {
        Form::Beside => (48 + inner.saturating_sub(103) / 4).min(60),
        _ => inner,
    };
    let left = match form {
        Form::Beside => inner - words - 3,
        _ => inner,
    };
    let (rows, base) = match form {
        Form::Narrow => (1, 2),
        _ => (9, 3),
    };
    // On fewer cells the third sentence says it alone.
    let after = after && inner >= 40;
    let mut l = Layout {
        form,
        inner,
        left,
        words,
        rows,
        base,
        slots: 0,
        after,
    };
    l.slots = (l.room() / base).max(1);
    l
}

impl Layout {
    fn of(p: &CoachPage, columns: u16) -> Layout {
        layout(columns, p.after.is_some())
    }

    /// The hill's cells at most.
    fn room(&self) -> usize {
        self.left - if self.after { AFTER } else { 0 }
    }

    /// The cells each of `shown` turns takes.
    fn turn(&self, shown: usize) -> usize {
        (self.room() / shown.max(1)).clamp(self.base, WIDEST)
    }

    /// The turns of a page that are drawn: the newest that fit.
    fn shown<'p>(&self, p: &'p CoachPage) -> &'p [Slot] {
        &p.slots[p.slots.len().saturating_sub(self.slots)..]
    }
}

/// The cells and rows the chart `id` (`cost`, `after`) is drawn in.
pub fn dims(p: &CoachPage, id: &str, columns: u16) -> (u16, u16) {
    let l = Layout::of(p, columns);
    let n = l.shown(p).len().max(1);
    let cols = if id == "cost" { n * l.turn(n) } else { BLOCK.1 };
    (cols as u16, l.rows as u16)
}

/// Whether the block after `/clear` is drawn at this width.
pub fn has_after(p: &CoachPage, columns: u16) -> bool {
    Layout::of(p, columns).after
}

/// The rows a value fills in a chart of `rows`, as the renderer counts them.
fn filled(p: &CoachPage, id: &str, x: f64, rows: usize) -> usize {
    let Some(c) = p.charts.iter().find(|c| c.id == id) else {
        return 0;
    };
    let points = c.spec.series.iter().flat_map(|s| &s.points);
    let y = points.filter(|p| p.x == x).map(|p| p.y).fold(0.0, f64::max);
    if y <= 0.0 || c.spec.y.to <= 0.0 {
        return 0;
    }
    let eighths = (y / c.spec.y.to * (rows * 8) as f64).round() as usize;
    eighths.max(1).div_ceil(8)
}

/// Whether no bar reaches into the large number or the words beside it.
pub fn number_fits(p: &CoachPage, columns: u16) -> bool {
    let l = Layout::of(p, columns);
    let Some(h) = p.headline.as_ref().filter(|_| l.rows >= h_rows()) else {
        return false;
    };
    let shown = l.shown(p);
    let turn = l.turn(shown.len());
    let width = |row: usize| {
        let art = h.art[row].cells();
        match row.checked_sub(LABEL_ROW).and_then(|i| h.label.get(i)) {
            // And a blank before the next bar.
            Some(label) => art + LABEL_GAP + label.cells() + 1,
            None => art,
        }
    };
    (0..h.art.len()).all(|row| {
        let to = width(row);
        let free = shown.iter().enumerate().all(|(i, s)| {
            i * turn >= to || l.rows - filled(p, "cost", s.x, l.rows).min(l.rows) > row
        });
        free && to <= shown.len() * turn
    })
}

/// The large number's rows.
const fn h_rows() -> usize {
    5
}

/// The words above the block after `/clear` and the row they start on: a
/// blank row above it where there is room, only the saving where there is
/// not, nothing over a block that fills the chart.
fn after_words(p: &CoachPage, rows: usize) -> (usize, Vec<&str>) {
    let Some(a) = p.after.as_ref().filter(|_| rows > 1) else {
        return (0, Vec::new());
    };
    let free = rows - filled(p, "after", 1.0, rows).min(rows);
    match free {
        0 => (0, Vec::new()),
        1 | 2 => (0, vec![&a.words[1]]),
        _ => (
            (free - 3).saturating_sub(1).min(3),
            a.words.iter().map(String::as_str).collect(),
        ),
    }
}

/// How a run of a lane is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The name, and words that are not the news.
    Quiet,
    /// The dots that lead to a mark.
    Dots,
    Plain,
    Mark(Role),
}

fn chars(s: &str) -> usize {
    s.cells()
}

/// The cell of a slot's mark, right of the name: the middle of its turn, or
/// before the row's last two cells where the turn begins there.
fn mark_at(p: &CoachPage, columns: u16, x: f64, width: usize) -> Option<usize> {
    let l = Layout::of(p, columns);
    let shown = l.shown(p);
    let turn = l.turn(shown.len());
    let from = turn * shown.iter().position(|s| s.x == x)?;
    let last = from.max(width.saturating_sub(1));
    Some((from + turn / 2).min(last).max(NAME))
}

/// A line of the session in `width` cells: its name, dots, the marks under
/// their turns, and its words right of the last mark; left of it where they
/// do not fit, then the shorter ones the same way, then cut.
pub fn lane(l: &Lane, p: &CoachPage, columns: u16, width: usize) -> Vec<(String, Tone)> {
    let mut marks: Vec<(usize, &crate::coach_page::LaneMark)> = l
        .marks
        .iter()
        .filter_map(|m| Some((mark_at(p, columns, m.x, width)?, m)))
        .filter(|m| m.0 <= width)
        .collect();
    // The words are about the last mark: one that would touch it goes.
    let newest = marks.pop();
    let last = newest.map(|m| m.0);
    marks.retain(|m| Some(m.0 + 2) <= last);
    marks.extend(newest);
    let right = last.map_or(NAME, |at| at + 2);
    let left = last.map_or(0, |at| at - 1);
    let fits = |s: &str| {
        let n = chars(s);
        match right + n <= width {
            true => Some((s.to_string(), true)),
            false if NAME + n <= left => Some((s.to_string(), false)),
            false => None,
        }
    };
    let mut words = std::iter::once(&l.text).chain(&l.short);
    let (said, is_right) = words.find_map(|s| fits(s)).unwrap_or_else(|| {
        let room = (width.saturating_sub(right), left.saturating_sub(NAME));
        let shortest = l.short.last().unwrap_or(&l.text);
        let cut = crate::ui::fmt::clip(shortest, room.0.max(room.1));
        (cut, room.0 >= room.1)
    });
    // Every piece at its cell: (start, runs).
    let mut pieces: Vec<(usize, Vec<(String, Tone)>)> = Vec::new();
    let (quiet, loud) = said.split_cells(l.quiet);
    let words = vec![(quiet.into(), Tone::Quiet), (loud.into(), Tone::Plain)];
    let n = chars(&said);
    if !is_right {
        // The words end before the mark they are about; one before it goes.
        marks.drain(..marks.len().saturating_sub(1));
        pieces.push((left - n, words.clone()));
    }
    let mut free = NAME;
    for (at, m) in &marks {
        let mut from = *at;
        let mut runs = vec![(m.glyph.to_string(), Tone::Mark(m.role))];
        let lead = chars(m.word) + 1;
        if !m.word.is_empty() && free + lead <= *at {
            from = at - lead;
            runs.insert(0, (format!("{} ", m.word), Tone::Plain));
        }
        pieces.push((from, runs));
        free = at + 1;
    }
    if is_right {
        pieces.push((right.min(width), words));
    }
    let mut out = vec![(l.name.to_string(), Tone::Quiet)];
    let mut used = chars(l.name);
    for (i, (at, runs)) in pieces.into_iter().enumerate() {
        let gap = at.saturating_sub(used);
        // Dots only from the name to the first piece.
        if i == 0 && gap > 2 {
            out.push((" ".into(), Tone::Plain));
            out.push(("┈".repeat(gap - 2), Tone::Dots));
            out.push((" ".into(), Tone::Plain));
        } else {
            out.push((" ".repeat(gap), Tone::Plain));
        }
        used += gap;
        for (text, tone) in runs {
            used += chars(&text);
            out.push((text, tone));
        }
    }
    out.retain(|r| !r.0.is_empty());
    out
}

/// Runs broken at blanks into rows of at most `w` cells, at most `most` rows,
/// the last one cut with `…` when there is more.
pub(super) fn wrap(runs: &[Run], w: usize, most: usize) -> Vec<Vec<Run>> {
    // Each character with whether it is bold, and the cells of the word.
    type Word<'a> = Vec<(&'a str, bool)>;
    let cells = |w: &[(&str, bool)]| w.iter().map(|c| c.0.cells()).sum::<usize>();
    // What stays of `w` before a `…` in the last cell.
    let cut = |w: &mut Word, max: usize| {
        while cells(w) > max.saturating_sub(1) {
            w.pop();
        }
        w.push(("…", false));
    };
    let mut words: Vec<Word> = vec![Vec::new()];
    for r in runs {
        for c in r.text.graphemes(true) {
            if c == " " {
                words.push(Vec::new());
            } else if let Some(word) = words.last_mut() {
                word.push((c, r.bold));
            }
        }
    }
    let mut rows: Vec<Word> = Vec::new();
    for mut word in words.into_iter().filter(|x| !x.is_empty()) {
        if cells(&word) > w {
            cut(&mut word, w);
        }
        match rows.last_mut() {
            Some(row) if cells(row) + 1 + cells(&word) <= w => {
                // The blank is bold between two bold words only.
                let bold = row.last().is_some_and(|c| c.1) && word[0].1;
                row.push((" ", bold));
                row.extend(word);
            }
            _ => rows.push(word),
        }
    }
    if rows.len() > most {
        rows.truncate(most);
        if let Some(row) = rows.last_mut() {
            cut(row, w);
        }
    }
    rows.into_iter()
        .map(|row| {
            let mut out: Vec<Run> = Vec::new();
            for (c, bold) in row {
                match out.last_mut() {
                    Some(r) if r.bold == bold => r.text.push_str(c),
                    _ => out.push(Run {
                        text: c.to_string(),
                        bold,
                    }),
                }
            }
            out
        })
        .collect()
}

/// The most rows of the sentences, and of all the words under the band: the
/// button stands on row 27 of a pane 62 columns wide.
fn most(form: Form, has_prompt: bool) -> (usize, usize) {
    match (form, has_prompt) {
        (Form::Narrow, _) => (usize::MAX, usize::MAX),
        (Form::Stacked, true) => (4, 7),
        (Form::Stacked, false) => (5, 7),
        (Form::Beside, _) => (6, 11),
    }
}

/// The sentences under the band.
pub fn why_rows(p: &CoachPage, columns: u16) -> Vec<Vec<Run>> {
    let l = Layout::of(p, columns);
    let most = most(l.form, p.tip.prompt.is_some()).0;
    wrap(&p.tip.why, l.words, most)
}

/// The step before the prompt, its rows, the step after it: text, and
/// whether it is a step.
pub fn prompt_rows(p: &CoachPage, columns: u16) -> Vec<(String, bool)> {
    let Some(prompt) = &p.tip.prompt else {
        return Vec::new();
    };
    let l = Layout::of(p, columns);
    let w = l.words.saturating_sub(2).max(1);
    let step = |s: &str| {
        let runs = [Run {
            text: s.into(),
            bold: false,
        }];
        wrap(&runs, w, usize::MAX)
            .into_iter()
            .map(|r| (r.into_iter().map(|r| r.text).collect(), true))
            .collect::<Vec<(String, bool)>>()
    };
    let (before, then) = (step(p.tip.before), step(p.tip.then));
    let all = most(l.form, true).1;
    let used = why_rows(p, columns).len() + before.len() + then.len();
    let runs = [Run {
        text: prompt.clone(),
        bold: false,
    }];
    let own = wrap(&runs, w, all.saturating_sub(used).clamp(1, 4));
    let own = own
        .into_iter()
        .map(|r| (r.into_iter().map(|r| r.text).collect(), false));
    before.into_iter().chain(own).chain(then).collect()
}

/// The band's colour by how soon to act.
fn band_role(p: &CoachPage) -> Role {
    match p.tip.class {
        Some(Urgency::Now) => Role::Crit,
        Some(Urgency::Next) => Role::Warn,
        Some(Urgency::Later) => Role::Accent,
        None => Role::Dim,
    }
}

/// What one cell of a [`Block`] shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Glyph {
    One(char),
    /// A character of several code points (an emoji, a letter with a mark).
    More(Box<str>),
    /// The second cell of the double-width character before it.
    Rest,
}

impl Glyph {
    fn of(g: &str) -> Glyph {
        let mut c = g.chars();
        match (c.next(), c.next()) {
            (Some(one), None) => Glyph::One(one),
            _ => Glyph::More(g.into()),
        }
    }

    /// The character of a cell that shows one.
    #[cfg(test)]
    pub(super) fn one(&self) -> char {
        match self {
            Glyph::One(c) => *c,
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn push_to(&self, s: &mut String) {
        match self {
            Glyph::One(c) => s.push(*c),
            Glyph::More(g) => s.push_str(g),
            Glyph::Rest => {}
        }
    }
}

pub(super) type Cell = (Glyph, Style);

const BLANK: Glyph = Glyph::One(' ');

/// A block of rows written cell by cell; what does not fit is cut.
pub(super) struct Block {
    w: usize,
    pub(super) rows: Vec<Vec<Cell>>,
}

impl Block {
    pub(super) fn new(w: usize) -> Block {
        Block {
            w,
            rows: Vec::new(),
        }
    }

    /// The number of a new blank row.
    pub(super) fn row(&mut self) -> usize {
        self.rows.push(vec![(BLANK, Style::default()); self.w]);
        self.rows.len() - 1
    }

    pub(super) fn put(&mut self, row: usize, x: usize, text: &str, style: Style) {
        let mut at = x;
        for g in text.graphemes(true) {
            let n = g.cells();
            // A double-width character goes whole or not at all.
            if n == 0 || at + n > self.w {
                at += n;
                continue;
            }
            self.free(row, at);
            self.free(row, at + n - 1);
            let cells = &mut self.rows[row];
            cells[at] = (Glyph::of(g), style);
            cells[at + 1..at + n].fill((Glyph::Rest, style));
            at += n;
        }
    }

    /// Blanks the double-width character that has a half at `at`, before
    /// another is written there.
    fn free(&mut self, row: usize, at: usize) {
        let cells = &mut self.rows[row];
        let mut from = at;
        while from > 0 && cells[from].0 == Glyph::Rest {
            from -= 1;
        }
        let mut end = at + 1;
        while end < cells.len() && cells[end].0 == Glyph::Rest {
            end += 1;
        }
        if end - from > 1 {
            cells[from..end].iter_mut().for_each(|c| c.0 = BLANK);
        }
    }

    /// `text` ending before column `end`.
    fn put_end(&mut self, row: usize, end: usize, text: &str, style: Style) {
        self.put(row, end.saturating_sub(chars(text)), text, style);
    }

    /// The rows of both, `gap` cells between them.
    pub(super) fn beside(mut self, mut right: Block, gap: usize) -> Vec<Vec<Cell>> {
        let blank = |w| vec![(BLANK, Style::default()); w];
        let n = self.rows.len().max(right.rows.len());
        self.rows.resize(n, blank(self.w));
        right.rows.resize(n, blank(right.w));
        self.rows
            .into_iter()
            .zip(right.rows)
            .map(|(a, b)| [a, blank(gap), b].concat())
            .collect()
    }
}

struct Draw<'t> {
    t: &'t Theme,
    p: &'t CoachPage,
    columns: u16,
    l: Layout,
}

impl Draw<'_> {
    fn text(&self, s: &str) -> String {
        let s: String = s
            .chars()
            .map(|c| if c == '┈' && self.t.ascii { '.' } else { c })
            .collect();
        self.t.coach_text(&s)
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

    /// The large number in one line, where the page has one that does not
    /// stand over the chart.
    fn number_line(&self) -> Option<&str> {
        let h = self.p.headline.as_ref()?;
        (!number_fits(self.p, self.columns)).then_some(&h.line)
    }

    /// The hill with the number over it, the block after `/clear`, and what
    /// stands under both.
    fn chart(&self, b: &mut Block) {
        let (p, l) = (self.p, &self.l);
        if let Some(why) = p.no_chart {
            let row = b.row();
            b.put(row, 0, why, self.t.dim());
            return;
        }
        let first = b.rows.len();
        let cols = dims(p, "cost", self.columns).0 as usize;
        for (id, x) in [("cost", 0), ("after", cols + BLOCK.0)] {
            let Some(c) = p.charts.iter().find(|c| c.id == id) else {
                continue;
            };
            if id == "after" && !l.after {
                continue;
            }
            let (w, h) = dims(p, id, self.columns);
            for (i, spans) in chart_rows(self.t, &c.spec, w, h).into_iter().enumerate() {
                while b.rows.len() <= first + i {
                    b.row();
                }
                let mut at = x;
                for s in spans {
                    b.put(first + i, at, &s.content, s.style);
                    at += chars(&s.content);
                }
            }
        }
        if let Some(h) = p.headline.as_ref().filter(|_| number_fits(p, self.columns)) {
            for (i, art) in h.art.iter().enumerate() {
                for (x, c) in art.chars().enumerate().filter(|(_, c)| *c != ' ') {
                    // Painted to its edges, as a chart's full cell is.
                    let style = match self.t.ascii {
                        true => self.fg(),
                        false => self.fg().bg(self.t.fg),
                    };
                    b.put(first + i, x, &self.blocks(&c.to_string()), style);
                }
            }
            for (i, label) in h.label.iter().enumerate() {
                let x = chars(&h.art[0]) + LABEL_GAP;
                b.put(first + LABEL_ROW + i, x, label, self.fg());
            }
        }
        if l.after {
            let (from, words) = after_words(p, l.rows);
            let n = words.len();
            for (i, w) in words.into_iter().enumerate() {
                let loud = n == 1 || i == 1;
                let style = if loud { self.bold() } else { self.t.dim() };
                b.put(first + from + i, cols + AFTER_WORDS, w, style);
            }
        }
        let (values, names) = (b.row(), b.row());
        if let Some((a, z)) = &p.ends {
            if l.shown(p).len() > 1 {
                b.put(values, 0, &a.value, self.fg());
                b.put(names, 0, &a.name, self.t.dim());
                // A blank between them, also where they do not fit.
                let at = |a: &str, z: &str| cols.saturating_sub(chars(z)).max(chars(a) + 1);
                b.put(values, at(&a.value, &z.value), &z.value, self.bold());
                b.put(names, at(&a.name, &z.name), &z.name, self.t.dim());
            } else {
                b.put(values, 0, &z.value, self.bold());
                b.put(names, 0, &z.name, self.t.dim());
            }
        }
        if let Some(a) = p.after.as_ref().filter(|_| l.after) {
            let value = self.text(&a.value);
            b.put(values, cols + BLOCK.0, &value, self.bold());
            b.put(names, cols + AFTER_WORDS, a.name, self.t.dim());
        }
    }

    fn band(&self, b: &mut Block) {
        let w = self.l.words;
        let style = Style::default().fg(role_color(self.t, band_role(self.p)));
        let tall = self.l.form != Form::Narrow;
        if tall {
            let row = b.row();
            b.put(row, 0, &self.blocks(&"▄".repeat(w)), style);
        }
        let row = b.row();
        let said = style.add_modifier(Modifier::REVERSED);
        b.put(row, 0, &" ".repeat(w), said);
        let (title, side) = (self.p.tip.title, self.p.tip.side);
        let cut = crate::ui::fmt::clip(title, w.saturating_sub(4).max(1));
        b.put(row, 2, &cut, said.add_modifier(Modifier::BOLD));
        // The word at the right end goes before the title is cut.
        if 2 + chars(title) + 2 + chars(side) + 2 <= w {
            b.put_end(row, w.saturating_sub(2), side, said);
        }
        if tall {
            let row = b.row();
            b.put(row, 0, &self.blocks(&"▀".repeat(w)), style);
        }
    }

    fn words(&self, b: &mut Block) {
        for runs in why_rows(self.p, self.columns) {
            let row = b.row();
            let mut x = 0;
            for r in runs {
                let style = if r.bold { self.bold() } else { self.fg() };
                b.put(row, x, &self.text(&r.text), style);
                x += chars(&r.text);
            }
        }
        let prompt = prompt_rows(self.p, self.columns);
        if self.l.form != Form::Narrow && !prompt.is_empty() {
            b.row();
        }
        for (text, step) in prompt {
            let row = b.row();
            let accent = Style::default().fg(role_color(self.t, Role::Accent));
            b.put(row, 0, &self.blocks("▎"), accent);
            let style = if step { self.t.dim() } else { self.fg() };
            b.put(row, 2, &self.text(&text), style);
        }
    }

    fn lanes(&self, b: &mut Block) {
        // The two cells of the pane's `›` are free here too.
        let width = self.l.left.saturating_sub(2);
        for l in [&self.p.cache, &self.p.tests] {
            let row = b.row();
            let mut x = 0;
            for (text, tone) in lane(l, self.p, self.columns, width) {
                let style = match tone {
                    Tone::Quiet => self.t.dim(),
                    Tone::Dots => track_style(self.t),
                    Tone::Plain => self.fg(),
                    Tone::Mark(role) => role_style(self.t, role).add_modifier(Modifier::BOLD),
                };
                b.put(row, x, &self.text(&text), style);
                x += chars(&text);
            }
        }
    }

    fn rows(&self) -> Vec<Vec<Cell>> {
        let l = &self.l;
        let mut left = Block::new(l.left);
        let line = self.number_line();
        if l.form != Form::Narrow || line.is_some() {
            let row = left.row();
            let line = crate::ui::fmt::clip(line.unwrap_or_default(), l.left);
            left.put(row, 0, &self.text(&line), self.bold());
        }
        self.chart(&mut left);
        if l.form != Form::Beside {
            if l.form == Form::Stacked {
                left.row();
            }
            self.band(&mut left);
            self.words(&mut left);
            if l.form == Form::Stacked {
                left.row();
            }
            self.lanes(&mut left);
            return left.rows;
        }
        left.row();
        self.lanes(&mut left);
        let mut right = Block::new(l.words);
        right.row();
        self.band(&mut right);
        self.words(&mut right);
        left.beside(right, l.inner - l.left - l.words)
    }
}

/// [`page_rows`] for `height` rows: with too few of them the blank ones go,
/// from the top, then both edges of the band (the pane's `spared` does the same).
pub fn page_rows_in<'a>(t: &Theme, p: &CoachPage, columns: u16, height: usize) -> Vec<Line<'a>> {
    let only = |l: &Line, of: &str| {
        let mut cells = l.spans.iter().flat_map(|s| s.content.chars());
        cells.all(|c| c == ' ' || of.contains(c))
    };
    let mut rows = page_rows(t, p, columns);
    let mut over = rows.len().saturating_sub(height);
    rows.retain(|l| {
        let goes = over > 0 && only(l, "");
        over -= goes as usize;
        !goes
    });
    if over > 0 {
        rows.retain(|l| !only(l, "▄▀=\""));
    }
    rows
}

/// The page's rows: no height limit, the caller cuts.
pub fn page_rows<'a>(t: &Theme, p: &CoachPage, columns: u16) -> Vec<Line<'a>> {
    let l = Layout::of(p, columns);
    let d = Draw { t, p, columns, l };
    d.rows().into_iter().map(line_of).collect()
}

/// A page's rows for `height` of them: with too few the blank ones go, from
/// the top (the pane's `spared` does the same, but for the two columns: its
/// body scrolls).
pub(super) fn spared(mut rows: Vec<Line>, height: usize) -> Vec<Line> {
    let mut over = rows.len().saturating_sub(height);
    rows.retain(|l| {
        let is_blank = l.spans.iter().all(|s| s.content.trim().is_empty());
        let goes = over > 0 && is_blank;
        over -= goes as usize;
        !goes
    });
    rows
}

/// A block's row after a margin of one cell.
pub(super) fn line_of<'a>(row: Vec<Cell>) -> Line<'a> {
    let mut spans: Vec<Span> = vec![Span::raw(" ")];
    let mut run = String::new();
    let mut style = Style::default();
    for (c, s) in row {
        if s != style && !run.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut run), style));
        }
        style = s;
        c.push_to(&mut run);
    }
    // Blank cells at the end of a row are nothing to write.
    if style == Style::default() {
        run.truncate(run.trim_end().len());
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, style));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::rules::witness;
    use crate::coach_page::tests_support::*;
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

    fn sessions() -> Vec<(String, State)> {
        let names = ["a", "b", "c", "d", "e", "r", "s", "t", "w", "w-live"];
        let mut all: Vec<(String, State)> =
            names.iter().map(|n| (n.to_string(), fixture(n))).collect();
        for (name, mut s) in witness::all() {
            s.clock_override = s.now_ms != 0;
            all.push((name.to_string(), s));
        }
        all.push(("fresh".into(), fresh()));
        all.push(("long".into(), long()));
        all.push(("quiet".into(), quiet()));
        all.push(("empty".into(), session(0, 0, |_, _| {})));
        all
    }

    fn text(l: &Line) -> String {
        let all: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
        all.trim_end().to_string()
    }

    fn drawn(t: &Theme, p: &CoachPage, w: u16) -> Vec<String> {
        page_rows(t, p, w).iter().map(text).collect()
    }

    fn rows(p: &CoachPage, w: u16) -> Vec<String> {
        drawn(&dark(Caps::full()), p, w)
    }

    #[test]
    fn layout_fits_every_width() {
        for w in 1..=300u16 {
            for after in [false, true] {
                let l = layout(w, after);
                if l.form == Form::Beside {
                    assert!(l.left + 3 + l.words <= l.inner, "{w}: {l:?}");
                    assert!((48..=60).contains(&l.words), "{w}: {l:?}");
                }
                let after = if l.after { AFTER } else { 0 };
                assert!(l.slots * l.base + after <= l.left.max(l.base), "{w}: {l:?}");
            }
        }
        for (w, with, without) in [
            (50, 15, 24),
            (62, 14, 20),
            (80, 20, 26),
            (99, 26, 32),
            (100, 9, 15),
            (105, 11, 17),
            (190, 35, 41),
        ] {
            let slots = |after| layout(w, after).slots;
            assert_eq!((slots(true), slots(false)), (with, without), "{w}");
        }
        assert_eq!((layout(59, true).rows, layout(60, true).rows), (1, 9));
    }

    /// The rows, and the pages they were drawn from: the pane draws the same
    /// pages and must give the same rows (tests/pane/coach-page.test.ts).
    /// `CCTOP_PINS_UPDATE=1` rewrites its fixture.
    #[test]
    fn coach_page_snapshots() {
        let mut a38 = witness::a38();
        a38.clock_override = true;
        let sessions = [
            ("fresh", fresh()),
            ("long", long()),
            ("b", fixture("b")),
            ("r", fixture("r")),
            ("retry", a38),
            ("quiet", quiet()),
            ("empty", session(0, 0, |_, _| {})),
        ];
        let mut pages: Vec<String> = Vec::new();
        for (name, s) in &sessions {
            for w in WIDTHS {
                let p = page_of(s, w);
                let lines = rows(&p, w);
                for l in &lines {
                    assert!(l.cells() < w as usize, "{name} at {w}: {l}");
                }
                let name = format!("coach_page_{name}_{w}");
                insta::assert_snapshot!(name.clone(), lines.join("\n"));
                let page = serde_json::to_string(&p).unwrap();
                pages.push(format!("\"{name}\": {page}"));
            }
        }
        let got = format!("{{\n{}\n}}\n", pages.join(",\n"));
        let pin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pane/fixtures/coach-page-rows.json");
        if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
            std::fs::write(&pin, &got).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&pin).unwrap_or_default() == got,
            "coach-page-rows.json is stale: CCTOP_PINS_UPDATE=1 cargo test coach_page_snapshots"
        );
    }

    /// Row of the pane's buttons and of its last line, both counted from its
    /// view bar: the buttons and the line under them stand before the cache.
    fn pane_rows(p: &CoachPage, w: u16) -> (usize, usize) {
        let lines = rows(p, w);
        let cache = lines.iter().position(|l| l.contains("Cache")).unwrap();
        (1 + cache + 1, 1 + lines.len() + 2)
    }

    #[test]
    fn the_tip_its_reason_and_its_button_are_in_30_rows() {
        let rules = crate::advisor::rules::all();
        for (name, s) in sessions() {
            for w in 60..=99u16 {
                let (button, last) = pane_rows(&page_of(&s, w), w);
                assert!(button <= 27, "{name} at {w}: the button on row {button}");
                assert!(last <= 30, "{name} at {w}: {last} rows");
            }
            for w in [100u16, 105, 122, 140, 190] {
                let n = rows(&page_of(&s, w), w).len();
                assert!(n <= 19, "{name} at {w}: {n} rows");
            }
            // Every nudge a rule raises here, whichever took the slot.
            let mut p = page_of(&s, 62);
            for a in rules.iter().filter_map(|r| r.evaluate(&s)) {
                p.tip = crate::coach_page::tip(Some(&a), true);
                let (button, last) = pane_rows(&p, 62);
                assert!(button <= 27 && last <= 30, "{} on {name}: {button}", a.rule);
                // Nothing of its reason is cut.
                let whole: usize = p.tip.why.iter().map(|r| chars(&r.text)).sum();
                let shown = why_rows(&p, 62);
                let drawn: usize = shown.iter().flatten().map(|r| chars(&r.text)).sum();
                assert_eq!(drawn + shown.len() - 1, whole, "{} on {name}", a.rule);
            }
        }
    }

    /// Where the number stands over the chart, no bar is under it.
    #[test]
    fn the_number_never_covers_a_bar() {
        let mut p = page_of(&fresh(), 62);
        let mut seed = 7u64;
        let mut random = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let (mut over, mut line) = (0, 0);
        let t = dark(Caps::full());
        for _ in 0..200 {
            let top = p.charts[0].spec.y.to;
            for q in &mut p.charts[0].spec.series[0].points {
                q.y = top * random().powi(3);
            }
            let lines = rows(&p, 62);
            let h = p.headline.clone().unwrap();
            if !number_fits(&p, 62) {
                assert_eq!(lines[0].trim(), h.line);
                line += 1;
                continue;
            }
            over += 1;
            assert_eq!(lines[0], "");
            let cells = chart_rows(&t, &p.charts[0].spec, 42, 9);
            for (row, art) in h.art.iter().enumerate() {
                let bare: String = cells[row].iter().map(|s| s.content.as_ref()).collect();
                let mut to = chars(art);
                if (LABEL_ROW..LABEL_ROW + 2).contains(&row) {
                    to += LABEL_GAP + chars(&h.label[row - LABEL_ROW]);
                }
                let under: String = bare.chars().take(to).collect();
                assert_eq!(under.trim(), "", "row {row}: {bare}");
            }
        }
        assert!(
            over > 10 && line > 10,
            "{over} over the chart, {line} above it"
        );
    }

    #[test]
    fn lane_marks_stand_under_their_turn() {
        let s = fresh();
        for w in 40..=200u16 {
            let p = page_of(&s, w);
            let (cols, _) = dims(&p, "cost", w);
            let turn = cols as usize / p.slots.len();
            let width = layout(w, p.after.is_some()).left - 2;
            for l in [&p.cache, &p.tests] {
                let runs = lane(l, &p, w, width);
                let mut at = 0;
                let mut found = 0;
                for (text, tone) in &runs {
                    if let Tone::Mark(_) = tone {
                        let glyph = text.chars().next().unwrap();
                        let m = l.marks.iter().find(|m| m.glyph == glyph).unwrap();
                        let i = p.slots.iter().position(|s| s.x == m.x).unwrap();
                        let own = i * turn..(i + 1) * turn;
                        // The name takes the first cells.
                        assert!(
                            own.contains(&at) || (at == NAME && own.end <= NAME),
                            "{w}: {l:?}"
                        );
                        found += 1;
                    }
                    at += chars(text);
                }
                assert!(found >= 1 && at <= width, "{w}: {at} of {width}: {runs:?}");
            }
        }
    }

    fn said(l: &Lane, p: &CoachPage, w: u16) -> String {
        let width = layout(w, p.after.is_some()).left - 2;
        lane(l, p, w, width).iter().map(|r| r.0.as_str()).collect()
    }

    /// A hill as wide as the page ends in the last turn's mark: it stays, and
    /// the age is the passed run's, not an older failed one's.
    #[test]
    fn the_last_turns_mark_is_never_dropped() {
        for (n, fails) in [(60, 40), (60, 59), (24, 23), (24, 10)] {
            let s = session(n, 120_000, |s, t| {
                let out = match t {
                    _ if t == fails => "1 passed, 2 failed",
                    _ if t == n => "3 passed, 0 failed",
                    _ => return,
                };
                witness::bash(s, &format!("c{t}"), &at(t, 10), "cargo test", out, "");
            });
            for w in 40..=200u16 {
                let p = page_of(&s, w);
                assert_eq!(p.tests.marks.last().unwrap().glyph, '✓');
                let row = said(&p.tests, &p, w);
                let last = row.chars().rfind(|c| "✓✗".contains(*c));
                assert_eq!(last, Some('✓'), "{n}, failed in {fails}, at {w}: {row}");
                assert!(
                    !row.contains("agofailed") && row.contains(" ago"),
                    "{w}: {row}"
                );
            }
        }
    }

    /// Wherever the rebuild's turn stands, the row says whole words: with less
    /// room the turn goes, then the price, then the cause.
    #[test]
    fn a_rebuild_is_never_cut_in_the_middle() {
        let s = fixture("t");
        for w in 44..=200u16 {
            let mut p = page_of(&s, w);
            assert!(
                p.cache.text.starts_with("rebuilt after "),
                "{}",
                p.cache.text
            );
            for i in 0..p.slots.len() {
                p.cache.marks[0].x = p.slots[i].x;
                let row = said(&p.cache, &p, w);
                assert!(row.contains("rebuilt") && !row.contains('…'), "{w}: {row}");
            }
        }
    }

    /// Under the name there is room for one mark: the one the words are about.
    #[test]
    fn of_two_marks_in_one_cell_the_newest_stays() {
        let s = session(14, 412_000, |s, t| {
            let out = ["1 passed, 2 failed", "3 passed, 0 failed"].get(t - 1);
            if let Some(out) = out {
                witness::bash(s, &format!("c{t}"), &at(t, 10), "cargo test", out, "");
            }
        });
        let p = page_of(&s, 62);
        assert_eq!(p.tests.marks.len(), 2);
        let said = lane(&p.tests, &p, 62, 58);
        let said: String = said.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(said, "Tests ✓ 24m ago");
    }

    #[test]
    fn empty_state_as_described() {
        for w in WIDTHS {
            let lines = rows(&page_of(&quiet(), w), w);
            let at = |what: &str| lines.iter().position(|l| l.contains(what));
            let (chart, band) = (at("██").unwrap(), at("Nothing to do right now").unwrap());
            let (cache, tests) = (at("Cache").unwrap(), at("Tests").unwrap());
            if w < 100 {
                assert!(chart < band && band < cache, "{w}: {lines:#?}");
            }
            assert_eq!(cache + 1, tests, "{w}");
            assert!(!lines.iter().any(|l| l.contains('▎')), "{w}: a prompt");
        }
    }

    /// The band's text is the background on the band's colour: in truecolor,
    /// and at 256 colours as `cctop run` and as Claude Code round it.
    #[test]
    fn the_bands_text_reads_on_both_backgrounds() {
        use cctop_charts::colour::{contrast, text256, xterm256};
        for t in [cctop_charts::Theme::DARK, cctop_charts::Theme::LIGHT] {
            for band in [t.crit, t.warn, t.accent, t.dim] {
                for shown in [band, xterm256(band).1, text256(band).1] {
                    let got = contrast(shown, t.bg);
                    assert!(got >= 4.5, "{shown:?} on {:?}: {got:.2}", t.bg);
                }
            }
        }
    }

    #[test]
    fn the_page_reads_without_colour() {
        use ratatui::style::Color;
        let mut now = witness::a38();
        now.clock_override = true;
        for (s, words) in [
            (
                fresh(),
                vec!["Start fresh after this task", "failed", "after /clear"],
            ),
            (now, vec!["Stop the retries", "now"]),
            (quiet(), vec!["Nothing to do right now"]),
        ] {
            for w in WIDTHS {
                let p = page_of(&s, w);
                let caps = Caps::full();
                let mono = page_rows(&dark(Caps { mono: true, ..caps }), &p, w);
                for sp in mono.iter().flat_map(|l| &l.spans) {
                    for c in [sp.style.fg, sp.style.bg].into_iter().flatten() {
                        assert_eq!(c, Color::Reset, "{w}: {sp:?}");
                    }
                }
                let plain = drawn(
                    &dark(Caps {
                        ascii: true,
                        ..caps
                    }),
                    &p,
                    w,
                )
                .join("\n");
                assert!(plain.is_ascii(), "{w}: {plain}");
                let mono: String = mono.iter().map(|l| text(l) + "\n").collect();
                for word in &words {
                    assert!(
                        mono.contains(word) && plain.contains(word),
                        "{word} at {w}: {plain}"
                    );
                }
            }
        }
        let marks = rows(&page_of(&fresh(), 62), 62).join("\n");
        assert!(
            marks.contains('✗') && marks.contains('✓') && marks.contains('◆'),
            "{marks}"
        );
    }
}
