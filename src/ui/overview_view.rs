//! The overview in the TUI (mod-pane US-005): body 1 of the dashboard drawn
//! from the overview object, row for row as the approved Ghostty board
//! (POC 7) lays it out. Context across the width, then spend beside cost
//! per turn, then the cache beside the tool calls, the two heads of a pair
//! padded to one height so their charts start on one row; below [`PAIRS`]
//! columns the pairs stack. Every chart is the cells of
//! `cctop_charts::render_cells`, the same function the pane's Raster comes
//! from; verdicts are wrapped, never cut. Labels are terminal text beside
//! whole-cell charts.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use cctop_charts::{Cell, Kind, Role};

use crate::dashboard::{self, Tone};
use crate::overview::{Chart, Legend, Options, Overview};
use crate::theme::Theme;
use crate::ui::dashboard::wrap;
use crate::ui::fmt;
use crate::ui::State;
use crate::verdict::{money, Level};

/// Two columns from this many columns wide; the pairs stack below.
pub const PAIRS: u16 = 100;
/// The y-axis labels' least column (`$20`, `500k`) beside a chart.
pub(crate) const GUTTER: usize = 5;
/// Cells a turn takes in a per-turn chart: two for the mark, one of gap.
const TURN_CELLS: usize = 3;
/// The cache countdown bar's width.
pub(crate) const COUNTDOWN: usize = 30;
/// The widest tool name the heat map's labels keep.
const NAME_MAX: usize = 12;
/// The heat map's per-tool totals beside it: two cells of gap, four digits.
pub const TOTALS: usize = 6;

/// A chart's or a key's glyph on a terminal without block elements: marks
/// with different shapes stay different, heights keep three steps, and a bar's
/// segment that ends inside a cell ends in `|` or `]`, never in a full one.
pub(super) fn ascii(ch: char) -> char {
    match ch {
        ' ' => ' ',
        '▁' | '▂' | '▃' => '_',
        '▄' | '▅' | '▆' => '=',
        '▏' | '▎' | '▍' | '▌' => '|',
        '▋' | '▊' | '▉' => ']',
        '▚' => '%',
        '▐' | '▖' | '▗' => ':',
        '━' => '-',
        '┃' => '!',
        '▀' => '"',
        '●' | '•' => '*',
        // ▇ █ and the key's ■.
        _ => '#',
    }
}

/// The charts' colours on this theme's background.
pub(super) fn charts(t: &Theme) -> &'static cctop_charts::Theme {
    cctop_charts::Theme::of(t.palette())
}

/// One run of cells in one style.
fn cell_spans<'a>(t: &Theme, cells: &[Cell]) -> Vec<Span<'a>> {
    let mut out: Vec<Span> = Vec::new();
    let mut run = String::new();
    let mut style = Style::default();
    for c in cells {
        let s = Style::default()
            .fg(t.cell_color(c.fg))
            .bg(t.cell_color(c.bg));
        if !run.is_empty() && s != style {
            out.push(Span::styled(std::mem::take(&mut run), style));
        }
        style = s;
        run.push(if t.ascii { ascii(c.ch) } else { c.ch });
    }
    if !run.is_empty() {
        out.push(Span::styled(run, style));
    }
    out
}

/// A chart drawn at `cols` × `rows`: one span list per row.
pub(super) fn chart_rows<'a>(
    t: &Theme,
    spec: &cctop_charts::ChartSpec,
    cols: u16,
    rows: u16,
) -> Vec<Vec<Span<'a>>> {
    cctop_charts::render_cells(spec, cols, rows, charts(t))
        .chunks(cols.max(1) as usize)
        .map(|r| cell_spans(t, r))
        .collect()
}

pub(super) fn width_of(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.chars().count()).sum()
}

pub(super) fn pad(n: usize) -> Span<'static> {
    Span::raw(" ".repeat(n))
}

pub(super) fn role_color(t: &Theme, role: Role) -> Color {
    t.cell_color(Some(charts(t).role(role)))
}

pub(super) fn role_style(t: &Theme, role: Role) -> Style {
    match role {
        Role::Fg => Style::default().fg(t.fg),
        Role::Dim => t.dim(),
        r => Style::default().fg(role_color(t, r)),
    }
}

/// The parts of a chart with no data: dots that lead to a mark.
pub(super) fn track_style(t: &Theme) -> Style {
    Style::default().fg(t.cell_color(Some(charts(t).track)))
}

/// The turns a per-turn chart's x axis spans.
fn turns_in(c: &Chart) -> usize {
    ((c.spec.x.to - c.spec.x.from).max(0.0) as usize + 1).max(1)
}

/// The cells a chart is drawn at when `avail` cells are free beside its
/// axis labels: the whole width, except a per-turn chart, which takes three
/// cells a turn when the turns are few.
pub fn chart_size(c: &Chart, avail: usize) -> (u16, u16) {
    let avail = avail.clamp(1, 512);
    let (_, rows) = crate::overview::default_size(&c.spec);
    let per_turn = |n: usize| avail.min(n * TURN_CELLS).max(1);
    let cols = match c.spec.kind {
        Kind::Bars | Kind::Pills => per_turn(turns_in(c)),
        Kind::Heat => avail.saturating_sub(TOTALS).min(turns_in(c) * 2).max(1),
        _ => avail,
    };
    (cols as u16, rows)
}

/// An axis label: tokens as `412k` or `1M`, dollars without cents when
/// whole (`$10`, `$2.40`) and compact once they pass $100 (`$123`, `$1.2k`).
pub(crate) fn axis_label(unit: &str, v: f64) -> String {
    match unit {
        "tokens" => {
            let s = fmt::tokens(v.max(0.0) as u64);
            match s.strip_suffix('M') {
                Some(n) if n.contains('.') => {
                    format!("{}M", n.trim_end_matches('0').trim_end_matches('.'))
                }
                _ => s,
            }
        }
        "USD" if v == 0.0 => "$0".to_string(),
        "USD" if v >= 1000.0 => format!("${:.1}k", v / 1000.0),
        "USD" if v >= 100.0 || v.fract() == 0.0 => format!("${v:.0}"),
        "USD" => money(v),
        _ => format!("{v:.0}"),
    }
}

/// The three y labels a chart with an axis column shows: the middle one on
/// a tall chart, never on the bars (POC 7).
fn y_labels(c: &Chart, rows: u16) -> [String; 3] {
    let y = &c.spec.y;
    [
        axis_label(&y.unit, y.to),
        if rows >= 6 && c.spec.kind != Kind::Bars {
            axis_label(&y.unit, (y.from + y.to) / 2.0)
        } else {
            String::new()
        },
        axis_label(&y.unit, y.from),
    ]
}

/// Where a chart sits in its section: the label column to its left, and
/// the cells it is drawn at. One function for the renderer and the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dims {
    pub gutter: usize,
    pub cols: u16,
    pub rows: u16,
}

/// The tool names' column beside the heat map.
fn names_gutter(c: &Chart) -> usize {
    c.spec
        .series
        .iter()
        .map(|s| fmt::clip(&s.name, NAME_MAX).chars().count())
        .max()
        .unwrap_or(0)
        + 1
}

/// `c`'s [`Dims`] in a section `w` cells wide: the y axis' column is as
/// wide as its widest label (at least [`GUTTER`]), the cache's strip has
/// none, the heat map's holds the tool names.
pub fn dims(c: &Chart, w: usize) -> Dims {
    let gutter = match c.id {
        "cache" => 0,
        "tool_calls" => names_gutter(c),
        _ => {
            let (_, rows) = crate::overview::default_size(&c.spec);
            y_labels(c, rows)
                .iter()
                .map(|l| l.chars().count() + 1)
                .max()
                .unwrap_or(GUTTER)
                .max(GUTTER)
        }
    };
    let (cols, rows) = chart_size(c, w.saturating_sub(gutter));
    Dims { gutter, cols, rows }
}

/// The screen split: context across `inner` cells, the pairs in two
/// columns of `left` and `right` with a one-cell rule between them from
/// [`PAIRS`] columns wide, else stacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub inner: usize,
    pub two: bool,
    pub left: usize,
    pub right: usize,
}

pub fn layout(width: u16) -> Layout {
    let inner = (width as usize).saturating_sub(2).max(1);
    let left = inner.saturating_sub(1) / 2;
    Layout {
        inner,
        two: width >= PAIRS,
        left,
        right: inner.saturating_sub(1) - left,
    }
}

impl Layout {
    /// The cells a chart's section is drawn in.
    pub fn section_width(&self, id: &str) -> usize {
        match (self.two, id) {
            (true, "spend" | "cache") => self.left,
            (true, "cost_per_turn" | "tool_calls") => self.right,
            _ => self.inner,
        }
    }
}

/// The turns a per-turn chart keeps at `width`: two cells a turn beside the
/// heat map's names and totals (§5.2), not a fixed 50.
pub fn max_turns(width: u16) -> usize {
    let l = layout(width);
    let narrowest = if l.two { l.right } else { l.inner };
    (narrowest.saturating_sub(NAME_MAX + 1 + TOTALS) / 2).max(1)
}

/// The overview for a terminal `width` columns wide.
pub fn build(state: &State, width: u16) -> Overview {
    build_at(state, max_turns(width))
}

/// The overview with `max_turns` turns, drawn by the TUI itself.
pub(super) fn build_at(state: &State, max_turns: usize) -> Overview {
    crate::overview::build_with(
        state,
        &Options {
            max_turns,
            page_slots: None,
            chain_usd: state.chain_usd(),
            fallback_cells: false,
            palette: state.theme.palette(),
        },
    )
}

pub(super) fn level_tone(l: Level) -> Tone {
    match l {
        Level::Good => Tone::Ok,
        Level::Watch => Tone::Warn,
        Level::Act => Tone::Crit,
    }
}

/// The title row. Context: `Title  figure` with the note right-aligned.
/// The others: `Title` with the figure (and a "last N turns" label)
/// right-aligned, the cache's figure in its verdict's colour.
fn title_line<'a>(t: &Theme, c: &Chart, w: usize) -> Line<'a> {
    let bold = Style::default().fg(t.fg).add_modifier(Modifier::BOLD);
    let title = c.title.chars().count();
    if c.id == "context" {
        let right = c.note.clone().unwrap_or_default();
        let figure = fmt::clip(&c.figure, w.saturating_sub(title + 2));
        let used = title + 2 + figure.chars().count();
        let right = if right.chars().count() + 2 + used <= w {
            right
        } else {
            String::new()
        };
        let gap = w.saturating_sub(used + right.chars().count());
        return Line::from(vec![
            Span::styled(c.title.to_string(), bold),
            Span::raw("  "),
            Span::styled(t.coach_text(&figure), role_style(t, Role::Accent)),
            pad(gap),
            Span::styled(t.coach_text(&right), t.dim()),
        ]);
    }
    let mut right = c.figure.clone();
    if let Some(l) = &c.label {
        right.push_str(&format!(" · {l}"));
    }
    let right = fmt::clip(&right, w.saturating_sub(title + 2));
    let gap = w.saturating_sub(title + right.chars().count());
    let style = if c.id == "cache" {
        dashboard_style(t, level_tone(c.verdict.level))
    } else {
        t.dim()
    };
    Line::from(vec![
        Span::styled(c.title.to_string(), bold),
        pad(gap),
        Span::styled(t.coach_text(&right), style),
    ])
}

pub(super) fn dashboard_style(t: &Theme, tone: Tone) -> Style {
    crate::ui::dashboard::tone_style(t, tone)
}

/// The verdict: `Good` / `Watch` / `Act` in its colour, two cells, the
/// sentence, then the `Do:` in bold, wrapped under the sentence.
fn verdict_lines<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let v = &c.verdict;
    let label = v.level.label();
    let mut segs = vec![dashboard::seg(format!("{label}  "), level_tone(v.level))];
    segs.push(dashboard::fg(v.text.clone()));
    if let Some(todo) = &v.todo {
        segs.push(dashboard::fg(" "));
        segs.push(dashboard::seg(todo.clone(), Tone::Bold));
    }
    wrap(t, &segs, w, label.chars().count() + 2)
}

/// The entries of a key, wrapped at `w`, `sep` cells between them: the
/// entry's glyph in its colour and its text, a dim entry as its text alone. An entry longer than the row is clipped.
fn key_lines<'a>(t: &Theme, items: &[Legend], w: usize, sep: usize) -> Vec<Line<'a>> {
    let mut rows: Vec<Vec<Span>> = vec![Vec::new()];
    let mut used = 0usize;
    for l in items {
        let swatch = l.role != Role::Dim;
        let lead = if swatch { 2 } else { 0 };
        let text = t.coach_text(&fmt::clip(&l.text, w.saturating_sub(lead)));
        let n = lead + text.chars().count();
        if used > 0 && used + sep + n > w {
            rows.push(Vec::new());
            used = 0;
        }
        let row = rows.last_mut().unwrap();
        if used > 0 {
            row.push(pad(sep));
            used += sep;
        }
        if swatch {
            let g = if t.ascii { ascii(l.glyph) } else { l.glyph };
            row.push(Span::styled(
                g.to_string(),
                Style::default().fg(role_color(t, l.role)),
            ));
            row.push(Span::styled(format!(" {text}"), t.dim()));
        } else {
            row.push(Span::styled(text, t.dim()));
        }
        used += n;
    }
    rows.into_iter()
        .filter(|r| !r.is_empty())
        .map(Line::from)
        .collect()
}

fn legend_lines<'a>(t: &Theme, items: &[Legend], w: usize) -> Vec<Line<'a>> {
    key_lines(t, items, w, 2)
}

/// The turn numbers under a per-turn chart: every turn where it fits, or,
/// on the heat map's two cells a turn, the first, every fifth and the last.
pub fn turn_number_places(c: &Chart, cols: usize) -> Vec<(usize, String)> {
    let n = turns_in(c);
    let first = c.spec.x.from as usize;
    let last = first + n - 1;
    let sparse = c.spec.kind == Kind::Heat;
    let mut out = Vec::new();
    let mut used = 0usize;
    for i in 0..n {
        let turn = first + i;
        if sparse && !(turn == first || turn == last || turn % 5 == 0) {
            continue;
        }
        let at = i * cols / n;
        let label = turn.to_string();
        // On the heat map the last turn's label wins over a fifth's it
        // would touch.
        if sparse && turn == last && used > 0 && at < used + 1 {
            if let Some((prev, _)) = out.pop() {
                used = prev;
            }
        }
        if (at < used && used > 0) || at + label.len() > cols {
            continue;
        }
        used = at + label.len() + 1;
        out.push((at, label));
    }
    out
}

fn turn_numbers<'a>(t: &Theme, c: &Chart, indent: usize, cols: usize) -> Line<'a> {
    let mut text = String::new();
    for (at, label) in turn_number_places(c, cols) {
        text.push_str(&" ".repeat(at - text.chars().count()));
        text.push_str(&label);
    }
    Line::from(vec![pad(indent), Span::styled(text, t.dim())])
}

/// The x axis' row under a time chart: its first value at the left
/// (`turn 1`, `0 min`), then the object's marks at their `x`, one at the
/// axis' end right-aligned under it (`6 · now · 142k`, `43 · forecast`).
/// A mark that would touch another is left out.
pub fn axis_places(c: &Chart, cols: usize) -> Vec<(usize, String, Role)> {
    let x = &c.spec.x;
    let first = if x.unit == "min" {
        format!("{} min", axis_label(&x.unit, x.from))
    } else {
        format!("{} {}", x.unit, axis_label(&x.unit, x.from))
    };
    let at_end = |v: f64| v >= x.to - 1e-9;
    let mut marks: Vec<(f64, String, Role)> = c
        .axis
        .iter()
        .map(|m| (m.x, m.text.clone(), m.role))
        .collect();
    if !marks.iter().any(|m| at_end(m.0)) {
        let end = axis_label(&x.unit, x.to);
        let end = if x.unit == "min" {
            format!("{end} min")
        } else {
            end
        };
        marks.push((x.to, end, Role::Dim));
    }
    // The end first: it is placed whatever else fits.
    marks.sort_by_key(|m| !at_end(m.0));
    let mut out = vec![(0usize, first, Role::Dim)];
    let span = (x.to - x.from).max(f64::MIN_POSITIVE);
    for (v, text, role) in marks {
        let len = text.chars().count();
        if len > cols {
            continue;
        }
        let start = if at_end(v) {
            cols - len
        } else {
            let at = ((v - x.from) / span * (cols.saturating_sub(1)) as f64).round() as usize;
            at.min(cols - len)
        };
        let clear = out.iter().all(|(s, t, _)| {
            let e = s + t.chars().count();
            start >= e + 2 || start + len + 2 <= *s
        });
        if clear {
            out.push((start, text, role));
        }
    }
    out.sort_by_key(|p| p.0);
    out
}

fn axis_row<'a>(t: &Theme, c: &Chart, indent: usize, cols: usize) -> Line<'a> {
    let mut spans = vec![pad(indent)];
    let mut used = 0usize;
    for (at, text, role) in axis_places(c, cols) {
        spans.push(pad(at - used));
        used = at + text.chars().count();
        spans.push(Span::styled(t.coach_text(&text), role_style(t, role)));
    }
    Line::from(spans)
}

/// A chart with a y-axis gutter on its left: the top, middle and bottom
/// labels of the axis beside its rows.
fn gutter_rows<'a>(t: &Theme, c: &Chart, d: Dims) -> Vec<Line<'a>> {
    let body = chart_rows(t, &c.spec, d.cols, d.rows);
    let last = body.len().saturating_sub(1);
    let [top, mid, bottom] = y_labels(c, d.rows);
    let gutter = d.gutter;
    body.into_iter()
        .enumerate()
        .map(|(i, cells)| {
            let label = if i == 0 {
                top.clone()
            } else if i == last {
                bottom.clone()
            } else if i == body_mid(last) {
                mid.clone()
            } else {
                String::new()
            };
            let mut spans = vec![Span::styled(format!("{label:<gutter$}"), t.dim())];
            spans.extend(cells);
            Line::from(spans)
        })
        .collect()
}

/// The middle label's row: half way down (row 4 of 8).
fn body_mid(last: usize) -> usize {
    last.div_ceil(2)
}

/// The latest readout, wrapped under the chart, at most two rows.
fn latest_readout<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let Some(r) = c.readouts.last() else {
        return Vec::new();
    };
    let mut rows = wrap(t, &[dashboard::fg(r.text.clone())], w, 2);
    rows.truncate(2);
    rows
}

fn blank<'a>() -> Line<'a> {
    Line::from("")
}

/// A section: its head (title and verdict) and its body (what follows the
/// blank row under the head), apart so a pair can align its two bodies.
struct Section<'a> {
    head: Vec<Line<'a>>,
    body: Vec<Line<'a>>,
}

fn head<'a>(t: &Theme, c: &Chart, w: usize, wrap_w: usize) -> Vec<Line<'a>> {
    let mut out = vec![title_line(t, c, w)];
    out.extend(verdict_lines(t, c, wrap_w));
    out
}

fn context<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    if let Some(bar) = &c.bar {
        let mut out = Vec::new();
        for cells in chart_rows(t, bar, w.clamp(1, 512) as u16, 1) {
            out.push(Line::from(cells));
        }
        out.extend(legend_lines(t, &c.bar_legend, w));
        out.extend(context_chart(t, c, w));
        return out;
    }
    context_chart(t, c, w)
}

fn context_chart<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let mut out = Vec::new();
    // The threshold's name right-aligned above the chart (`auto-compact 967k`).
    let marks: Vec<String> = c
        .spec
        .thresholds
        .iter()
        .map(|th| format!("{} {}", th.name, axis_label(&c.spec.y.unit, th.y)))
        .collect();
    let mark = fmt::clip(&marks.join(" · "), w);
    out.push(Line::from(vec![
        pad(w.saturating_sub(mark.chars().count())),
        Span::styled(t.coach_text(&mark), role_style(t, Role::Warn)),
    ]));
    let d = dims(c, w);
    out.extend(gutter_rows(t, c, d));
    out.push(axis_row(t, c, d.gutter, d.cols as usize));
    out.extend(legend_lines(t, &c.legend, w));
    out
}

fn spend<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let d = dims(c, w);
    let mut out = gutter_rows(t, c, d);
    out.push(axis_row(t, c, d.gutter, d.cols as usize));
    out.extend(key_lines(t, &spend_key(c), w, 2));
    out
}

/// The spend chart's key: a `┃` per jump, the line its cells draw, as its
/// readout words it, then the object's legend (a budget, a spend limit).
/// The pane shows `●` where the chart is a picture, which draws a dot.
pub fn spend_key(c: &Chart) -> Vec<Legend> {
    let mut items: Vec<Legend> = c
        .spec
        .markers
        .iter()
        .filter(|m| m.kind == "jump")
        .filter_map(|m| {
            let r = c.readouts.iter().find(|r| r.x == m.x)?;
            Some(Legend {
                role: m.role,
                text: r.text.clone(),
                glyph: '┃',
            })
        })
        .collect();
    items.extend(c.legend.iter().cloned());
    items
}

fn cost_per_turn<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let d = dims(c, w);
    let mut out = gutter_rows(t, c, d);
    out.push(turn_numbers(t, c, d.gutter, d.cols as usize));
    out.extend(latest_readout(t, c, w));
    out.extend(legend_lines(t, &c.legend, w));
    out
}

/// The countdown bar's width in a section `w` cells wide: what is left
/// beside its label (`stays warm 4m`) and two cells, at most [`COUNTDOWN`].
/// The pane's `countdownWidth` is the same arithmetic.
pub fn countdown_width(note: &str, w: usize) -> usize {
    w.saturating_sub(note.chars().count() + 2)
        .clamp(1, COUNTDOWN)
}

/// The cache's countdown row: `stays warm` dim, how long in bold, the bar.
fn countdown<'a>(t: &Theme, note: &str, bar: &cctop_charts::ChartSpec, w: usize) -> Line<'a> {
    let (lead, rest) = match note.strip_prefix("stays warm ") {
        Some(rest) => ("stays warm ", rest),
        None => ("", note),
    };
    let room = countdown_width(note, w);
    let mut spans = vec![
        Span::styled(t.coach_text(lead), t.dim()),
        Span::styled(
            t.coach_text(rest),
            Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
        ),
        pad(2),
    ];
    if let Some(cells) = chart_rows(t, bar, room as u16, 1).pop() {
        spans.extend(cells);
    }
    Line::from(spans)
}

fn cache<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let Dims { cols, rows, .. } = dims(c, w);
    let mut out: Vec<Line> = chart_rows(t, &c.spec, cols, rows)
        .into_iter()
        .map(Line::from)
        .collect();
    out.push(turn_numbers(t, c, 0, cols as usize));
    out.extend(legend_lines(t, &c.legend, w));
    if let (Some(note), Some(bar)) = (&c.note, &c.bar) {
        out.push(countdown(t, note, bar, w));
    }
    if !c.prevent.is_empty() {
        out.push(blank());
        out.push(Line::from(Span::styled(
            "How to avoid each rebuild",
            t.dim().add_modifier(Modifier::BOLD),
        )));
        for p in &c.prevent {
            let head = format!("turn {}", p.turn);
            let indent = PREVENT_INDENT.max(head.chars().count() + 1);
            let cause = format!("{} · {}", p.cause, fmt::tokens(p.tokens));
            out.push(Line::from(vec![
                Span::styled(head.clone(), t.crit()),
                pad(indent - head.chars().count()),
                Span::styled(
                    t.coach_text(&fmt::clip(&cause, w.saturating_sub(indent))),
                    t.dim(),
                ),
            ]));
            out.push(Line::from(vec![
                pad(indent),
                Span::styled(
                    t.coach_text(&fmt::clip(p.habit, w.saturating_sub(indent))),
                    Style::default().fg(t.fg),
                ),
            ]));
        }
    }
    out
}

/// Where a rebuild's cause and habit start, after `turn 11 `.
pub const PREVENT_INDENT: usize = 8;

/// A tool's calls over the turns shown, beside its row of the heat map.
pub fn heat_total(s: &cctop_charts::Series) -> String {
    let n: f64 = s.points.iter().map(|p| p.y.max(0.0)).sum();
    format!("{}", n.round() as u64)
}

fn tool_calls<'a>(t: &Theme, c: &Chart, w: usize) -> Vec<Line<'a>> {
    let mut out = Vec::new();
    let Dims { gutter, cols, rows } = dims(c, w);
    let room = w.saturating_sub(gutter + cols as usize);
    for (i, cells) in chart_rows(t, &c.spec, cols, rows).into_iter().enumerate() {
        let name = c
            .spec
            .series
            .get(i)
            .map(|s| fmt::clip(&s.name, NAME_MAX))
            .unwrap_or_default();
        let mut spans = vec![Span::styled(
            t.coach_text(&format!("{name:>width$} ", width = gutter - 1)),
            t.dim(),
        )];
        spans.extend(cells);
        if let Some(s) = c.spec.series.get(i) {
            let total = heat_total(s);
            if room >= 2 + total.len() {
                spans.push(pad(2));
                spans.push(Span::styled(total, t.dim()));
            }
        }
        out.push(Line::from(spans));
    }
    out.push(turn_numbers(t, c, gutter, cols as usize));
    out.extend(key_lines(t, &c.legend, w, 3));
    out
}

fn section<'a>(t: &Theme, c: &Chart, w: usize, wrap_w: usize) -> Section<'a> {
    let head = head(t, c, w, wrap_w);
    let body = match c.id {
        "context" => context(t, c, w),
        "spend" => spend(t, c, w),
        "cost_per_turn" => cost_per_turn(t, c, w),
        "cache" => cache(t, c, w),
        _ => tool_calls(t, c, w),
    };
    Section { head, body }
}

/// A section stacked: its head, a blank row, its body.
fn stacked(s: Section<'_>) -> Vec<Line<'_>> {
    let mut out = s.head;
    out.push(blank());
    out.extend(s.body);
    out
}

/// Two sections side by side, a one-cell rule between: the heads padded to
/// one height so both bodies start on one row, the shorter side padded.
fn pair<'a>(t: &Theme, left: Section<'a>, right: Section<'a>, lw: usize) -> Vec<Line<'a>> {
    let heads = left.head.len().max(right.head.len());
    let column = |s: Section<'a>| -> Vec<Line<'a>> {
        let mut out = s.head;
        out.resize_with(heads + 1, blank);
        out.extend(s.body);
        out
    };
    let (left, right) = (column(left), column(right));
    let n = left.len().max(right.len());
    let (mut left, mut right) = (left.into_iter(), right.into_iter());
    (0..n)
        .map(|_| {
            let mut spans = left.next().map(|l| l.spans).unwrap_or_default();
            spans.push(pad(lw.saturating_sub(width_of(&spans))));
            spans.push(Span::styled(
                t.coach_text("│"),
                Style::default().fg(t.border),
            ));
            spans.extend(right.next().map(|l| l.spans).unwrap_or_default());
            Line::from(spans)
        })
        .collect()
}

fn rule<'a>(t: &Theme, w: usize) -> Line<'a> {
    Line::from(Span::styled(
        t.coach_text(&"─".repeat(w)),
        Style::default().fg(t.border),
    ))
}

fn indent(lines: Vec<Line<'_>>) -> Vec<Line<'_>> {
    lines
        .into_iter()
        .map(|mut l| {
            l.spans.insert(0, pad(1));
            l
        })
        .collect()
}

/// The overview's rows at `width`: no height limit, the caller cuts.
pub fn rows<'a>(t: &Theme, o: &Overview, width: u16) -> Vec<Line<'a>> {
    let l = layout(width);
    let by = |id: &str| o.charts.iter().find(|c| c.id == id);
    let mut out: Vec<Line> = Vec::new();
    let mut add = |lines: Vec<Line<'a>>| out.extend(indent(lines));
    if let Some(c) = by("context") {
        add(stacked(section(t, c, l.inner, l.inner)));
        add(vec![rule(t, l.inner)]);
    }
    for (a, b) in [("spend", "cost_per_turn"), ("cache", "tool_calls")] {
        let (Some(a), Some(b)) = (by(a), by(b)) else {
            continue;
        };
        if l.two {
            // The left verdict keeps a cell clear of the rule.
            let left = section(t, a, l.left, l.left.saturating_sub(1));
            add(pair(t, left, section(t, b, l.right, l.right), l.left));
        } else {
            add(stacked(section(t, a, l.inner, l.inner)));
            add(vec![blank()]);
            add(stacked(section(t, b, l.inner, l.inner)));
        }
        add(vec![rule(t, l.inner)]);
    }
    add(vec![Line::from(Span::styled(
        t.coach_text(&o.footer),
        t.dim(),
    ))]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::ui::state::{SessionInfo, State};
    use std::path::Path;

    fn load(name: &str) -> App {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(name);
        let mut app = App::new(
            crate::ui::panels::all(),
            Box::new(|l, s: &mut State| s.apply(l)),
        );
        app.caps = crate::theme::Caps::full();
        crate::attach::attach_headless(&mut app, &path, SessionInfo::from_fixture(&path));
        app.set_theme("default-dark");
        app
    }

    fn text(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn overview_snapshots() {
        let app = load("session-b.jsonl");
        for w in [80u16, 105, 122, 190] {
            let lines = rows(&app.state.theme, &build(&app.state, w), w);
            for l in &lines {
                assert!(width_of(&l.spans) <= w as usize, "{w}: {l:?}");
            }
            insta::assert_snapshot!(format!("overview_b_{w}"), text(&lines));
        }
    }

    /// Fixture T has 56 turns: at 122 columns the per-turn charts keep what
    /// fits at two cells a turn (26), labelled, not a fixed fifty.
    #[test]
    fn a_long_session_keeps_the_turns_that_fit_at_two_cells_each() {
        let app = load("session-t.jsonl");
        for w in [122u16, 190] {
            let o = build(&app.state, w);
            let l = layout(w);
            let narrowest = if l.two { l.right } else { l.inner };
            let cost = o.charts.iter().find(|c| c.id == "cost_per_turn").unwrap();
            let shown = turns_in(cost);
            assert!(shown >= 20, "{w}: {shown}");
            assert_eq!(shown, (narrowest - NAME_MAX - 1 - TOTALS) / 2, "{w}");
            assert_eq!(
                cost.label.as_deref(),
                Some(format!("last {shown} turns").as_str())
            );
            for c in o
                .charts
                .iter()
                .filter(|c| c.id != "context" && c.id != "spend")
            {
                let d = dims(c, l.section_width(c.id));
                assert!(
                    d.cols as usize >= turns_in(c) * 2,
                    "{w} {}: {} cells for {} turns",
                    c.id,
                    d.cols,
                    turns_in(c)
                );
            }
        }
        let lines = rows(&app.state.theme, &build(&app.state, 122), 122);
        insta::assert_snapshot!("overview_t_122", text(&lines));
    }

    /// Every chart of the overview is `render_cells` of its spec, cell for
    /// cell: the rows appear in the output as the very spans that cells
    /// give, and those spans expand back to the cells (the colour of
    /// `None` is the terminal's default).
    #[test]
    fn charts_are_the_cells_the_renderer_draws() {
        use cctop_charts::Theme as Charts;
        let mut app = load("session-b.jsonl");
        for (name, theme) in [
            ("default-dark", Charts::DARK),
            ("default-light", Charts::LIGHT),
        ] {
            app.set_theme(name);
            let t = &app.state.theme;
            for w in [80u16, 122, 190] {
                let o = build(&app.state, w);
                let lines = rows(t, &o, w);
                let l = layout(w);
                for c in &o.charts {
                    let Dims { cols, rows: n, .. } = dims(c, l.section_width(c.id));
                    let cells = cctop_charts::render_cells(&c.spec, cols, n, &theme);
                    for (r, row) in chart_rows(t, &c.spec, cols, n).iter().enumerate() {
                        assert!(
                            lines.iter().any(|l| l
                                .spans
                                .windows(row.len())
                                .any(|win| win == row.as_slice())),
                            "{w} {} row {r} is not drawn",
                            c.id
                        );
                        let back: Vec<_> = row
                            .iter()
                            .flat_map(|sp| {
                                sp.content.chars().map(|ch| (ch, sp.style.fg, sp.style.bg))
                            })
                            .collect();
                        let want: Vec<_> = cells[r * cols as usize..(r + 1) * cols as usize]
                            .iter()
                            .map(|c| (c.ch, Some(t.cell_color(c.fg)), Some(t.cell_color(c.bg))))
                            .collect();
                        assert_eq!(back, want, "{w} {} row {r}", c.id);
                    }
                }
            }
        }
    }

    /// The overview drawn in `theme` on a terminal with `caps`.
    fn drawn(app: &mut App, theme: &str, caps: crate::theme::Caps, w: u16) -> Vec<Line<'static>> {
        app.caps = caps;
        app.set_theme(theme);
        rows(&app.state.theme, &build(&app.state, w), w)
    }

    /// The colours of the cells that belong to a chart.
    fn chart_colours(lines: &[Line]) -> Vec<Option<Color>> {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|s| {
                let mut chars = s.content.chars();
                chars.any(|c| c != ' ' && cctop_charts::GLYPHS.contains(c))
            })
            .map(|s| s.style.fg)
            .collect()
    }

    /// Decided for #78: dark or light, never the six themes' accents.
    #[test]
    fn charts_follow_dark_or_light_only() {
        let mut app = load("session-b.jsonl");
        let full = crate::theme::Caps::full();
        let mut of = |theme| chart_colours(&drawn(&mut app, theme, full, 122));
        let dark = of("default-dark");
        assert!(dark.len() > 50, "{}", dark.len());
        for theme in ["nord", "gruvbox", "btop", "catppuccin-mocha"] {
            assert_eq!(of(theme), dark, "{theme}");
        }
        assert_ne!(of("default-light"), dark);
    }

    #[test]
    fn no_color_charts_keep_their_shapes() {
        use crate::theme::Caps;
        let mut app = load("session-b.jsonl");
        for w in [80u16, 122] {
            let colour = drawn(&mut app, "default-dark", Caps::full(), w);
            let mono = Caps {
                mono: true,
                ..Caps::full()
            };
            let plain = drawn(&mut app, "default-dark", mono, w);
            assert_eq!(text(&plain), text(&colour), "{w}");
            for s in plain.iter().flat_map(|l| &l.spans) {
                for c in [s.style.fg, s.style.bg].into_iter().flatten() {
                    assert_eq!(c, Color::Reset, "{w}: {s:?}");
                }
            }
        }
    }

    #[test]
    fn ascii_charts_are_ascii() {
        use crate::theme::Caps;
        let caps = Caps {
            ascii: true,
            ..Caps::full()
        };
        for name in ["session-b.jsonl", "session-r.jsonl", "session-c.jsonl"] {
            let mut app = load(name);
            for w in [80u16, 122] {
                for l in drawn(&mut app, "default-dark", caps, w) {
                    let row = text(std::slice::from_ref(&l));
                    assert!(row.is_ascii(), "{name} at {w}: {row}");
                }
            }
        }
        // Fixture R has rebuilt and reused turns.
        let mut app = load("session-r.jsonl");
        let lines = text(&drawn(&mut app, "default-dark", caps, 80));
        assert!(lines.contains('%') && lines.contains("##"), "{lines}");
        for c in cctop_charts::GLYPHS.chars().chain("■●".chars()) {
            assert!(
                ascii(c).is_ascii() && (c == ' ') == (ascii(c) == ' '),
                "{c}"
            );
        }
    }

    /// A bar's segments end in a gap; without block elements and colour that
    /// gap is the character a segment ends in, never the full block's.
    #[test]
    fn ascii_segments_do_not_run_together() {
        for c in "▏▎▍▌▋▊▉".chars() {
            assert_ne!(ascii(c), ascii('█'), "{c}");
        }
        let bar: String = "████▉▌████▊".chars().map(ascii).collect();
        assert_eq!(bar, "####]|####]");
    }

    /// Below 100 columns the pairs stack: no rule between columns.
    #[test]
    fn pairs_stack_below_a_hundred_columns() {
        let app = load("session-b.jsonl");
        let t = &app.state.theme;
        let has_rule = |w| {
            text(&rows(t, &build(&app.state, w), w))
                .lines()
                .any(|l| l.contains('│'))
        };
        assert!(!has_rule(99));
        assert!(has_rule(100));
    }

    /// A spend axis past $100 widens the label column: every chart row
    /// starts its cells at the same column, and the labels stay compact.
    #[test]
    fn a_wide_spend_axis_keeps_the_cells_aligned() {
        let app = load("session-b.jsonl");
        let t = &app.state.theme;
        let mut o = build(&app.state, 122);
        let spend = o.charts.iter_mut().find(|c| c.id == "spend").unwrap();
        for top in [123.4, 1234.5, 12345.0] {
            spend.spec.y.to = top;
            let lines = gutter_rows(t, spend, dims(spend, 58));
            let first: Vec<usize> = lines
                .iter()
                .map(|l| l.spans[0].content.chars().count())
                .collect();
            assert!(first.iter().all(|n| *n == first[0]), "{top}: {first:?}");
            let label = lines[0].spans[0].content.trim().to_string();
            assert!(label.starts_with('$') && label.len() <= 6, "{label}");
            assert_eq!(dims(spend, 58).gutter, first[0]);
            for l in &lines {
                assert!(width_of(&l.spans) <= 58, "{top}: {l:?}");
            }
        }
        assert_eq!(axis_label("USD", 123.4), "$123");
        assert_eq!(axis_label("USD", 1234.5), "$1.2k");
    }

    // -- PRD 1–7 contributions, present and absent (US-011) -----------------

    fn shown(app: &App) -> String {
        text(&rows(&app.state.theme, &build(&app.state, 190), 190))
    }

    /// Each fact is drawn when the state has it and gone when it does not;
    /// the same objects the pane draws (tests/pane/overview-charts.test.ts).
    #[test]
    fn prd_contributions_are_drawn_when_present_and_gone_when_absent() {
        use crate::ui::state::tests_support::llm_span;
        let mut app = load("session-b.jsonl");
        let base = shown(&app);
        for needle in [
            "thinking dropped",
            "budget $25.00",
            "past 200k",
            "spend limit",
            "retries",
            "Hooks add",
            "How to avoid each rebuild",
            "per /context",
        ] {
            let expect = needle == "per /context";
            assert_eq!(base.contains(needle), expect, "{needle}\n{base}");
        }
        let st = &mut app.state;
        let turn = st.agg.turns.last().unwrap().clone();
        st.agg.turns.last_mut().unwrap().thinking_dropped_blocks = 2;
        st.budget_usd = Some((10.0, 25.0, 15.0));
        st.status_facts.exceeds_200k_tokens = true;
        st.status_facts.spend_limit_usd = Some((412.0, Some(500.0)));
        st.status_facts.spend_limit_period = Some("monthly".into());
        let start_ns = (crate::metrics::cost::parse_ts_ms(turn.started_at.as_deref().unwrap())
            .unwrap() as u64
            + 1_000)
            * 1_000_000;
        st.apply_otel(&crate::otel::SessionData {
            spans: vec![
                llm_span(&turn.request_ids[0], 3, 16),
                crate::otel::Span::Hook {
                    ids: crate::otel::SpanIds {
                        trace_id: "tr".into(),
                        span_id: "h".into(),
                        parent_span_id: None,
                        start_ns,
                        end_ns: start_ns + 900_000_000,
                    },
                    hook_event: Some("Stop".into()),
                    hook_name: None,
                    num_hooks: Some(1),
                    duration_ms: Some(900),
                    num_blocking: None,
                },
            ]
            .into(),
            ..Default::default()
        });
        let with = shown(&app);
        for needle in [
            "thinking dropped",
            "budget $25.00",
            "past 200k",
            "spend limit",
            "retries",
            "Hooks add",
            "per /context",
        ] {
            assert!(with.contains(needle), "{needle}\n{with}");
        }
        // Located rebuilds: fixture R has them, B does not.
        let r = shown(&load("session-r.jsonl"));
        assert!(r.contains("How to avoid each rebuild"), "{r}");
        // A session with no capture draws no composition.
        assert!(!shown(&load("session-a.jsonl")).contains("per /context"));
        // Skill shell: its own heat-map row.
        let mut app = load("session-b.jsonl");
        let at = crate::metrics::cost::parse_ts_ms(
            app.state.agg.turns[0].started_at.as_deref().unwrap(),
        )
        .unwrap();
        app.state.apply_hook(&crate::hooks::HookEvent {
            at: at + 5_000,
            event: "PreSkillShellCommand".into(),
            session_id: "s".into(),
            tool_use_id: None,
            tool_name: None,
            payload: serde_json::json!({"command_name": "review", "tool_input": {"command": "git diff"}}),
        });
        assert!(shown(&app).contains("skill shell commands"));
    }
}
