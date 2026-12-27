//! Bars over turns, and lines from a turn down to what happened in it: the
//! part the Tools page (#89) shares with the pages of the agents and the
//! events. It knows none of them. A turn has a slot of four cells, a bar of
//! three and a gap. In a session longer than the slots the first one is the
//! grey average of all older turns, as on the Overview and the Coach page, or
//! several turns share each bar: the page's choice.
//! `plugin/hooks/views/timeline.tsx` is the twin of this file, row for row.

use crate::cells::Cells;
use cctop_charts::{Palette, Role};
use ratatui::style::{Color, Modifier, Style};

use super::coach_page::Block;
use super::files_page::name;
use super::fmt::clip;
use super::overview_view::{charts, role_color, role_style};
use crate::theme::Theme;

/// The cells of a turn, and of its bar.
const SLOT: usize = 4;
const BAR: usize = 3;
/// Between a note's own mark and its name.
const MARK: usize = 2;
/// The most notes a chart has lines for.
pub const NOTES: usize = 3;

/// A part of a bar, from the bottom up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub value: f64,
    pub paint: Paint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// What is there without being worth a word.
    Rest,
    /// What the notes are about.
    Strong,
    /// The average of the older turns.
    Older,
    /// What is there beside the news, where the news has two colours.
    Plain,
    /// What failed.
    Failed,
    /// A call that failed and was made good, and one that is still open. Both
    /// stand on top of a bar, in whole rows: one of a hundred is seen too. The
    /// open one is hatched in colours too: no hue alone says what is open.
    Solved,
    Open,
}

/// The colour of a part: sand, and the ramp's orange, which on a dark
/// background is the one that stays apart from the sand at 256 colours too. On
/// a light one the ramps' steps are too close together.
pub(super) fn color(t: &Theme, p: Paint) -> Color {
    let c = charts(t);
    t.cell_color(Some(match (p, t.palette()) {
        (Paint::Rest, _) => c.warm_ramp[1],
        (Paint::Strong | Paint::Solved, Palette::Dark) => c.calm_ramp[3],
        (Paint::Strong | Paint::Solved, Palette::Light) => c.warn,
        (Paint::Older, _) => c.dim,
        (Paint::Plain, _) => c.plain,
        (Paint::Failed | Paint::Open, _) => c.crit,
    }))
}

/// The character a part is drawn with where a cell is all of one: without
/// colours it is what tells the parts apart; a failed one is hatched, as a
/// failed turn is on the Overview, and what is still open always is.
pub(super) fn fill(t: &Theme, p: Paint) -> char {
    match (p, t.ascii, t.is_mono()) {
        (Paint::Strong | Paint::Solved, true, _) => '#',
        (Paint::Failed | Paint::Open, true, _) => 'x',
        (_, true, _) => ':',
        (Paint::Open, ..) | (Paint::Failed, _, true) => '▚',
        (Paint::Rest | Paint::Older | Paint::Plain, _, true) => '▒',
        _ => '█',
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub slots: usize,
    /// How many of the oldest turns share the first slot.
    pub older: usize,
    /// How many turns share each slot; 1 beside an average.
    pub per: usize,
}

/// `turns` turns in `w` cells where several share a bar in a long session.
pub fn shared(turns: usize, w: usize) -> Scale {
    let most = ((w + 1) / SLOT).max(1);
    let per = turns.div_ceil(most).max(1);
    Scale {
        slots: turns.div_ceil(per),
        older: 0,
        per,
    }
}

/// `turns` turns in `w` cells, the older ones averaged in a long session.
pub fn scale(turns: usize, w: usize) -> Scale {
    let most = ((w + 1) / SLOT).max(1);
    match turns <= most {
        true => Scale {
            slots: turns,
            older: 0,
            per: 1,
        },
        false => Scale {
            slots: most,
            older: turns - (most - 1),
            per: 1,
        },
    }
}

impl Scale {
    /// The slot of turn `n`, counted from 1.
    pub fn slot(&self, n: usize) -> usize {
        match self.older {
            0 => (n.max(1) - 1) / self.per,
            older => n.saturating_sub(older),
        }
    }

    /// Under the middle of turn `n`'s bar.
    fn line(&self, n: usize) -> usize {
        self.slot(n) * SLOT + BAR / 2
    }

    /// What stands under slot `i`: its turn, `‹47` for 47 older ones, the first
    /// of those that share it.
    fn label(&self, i: usize) -> String {
        match (self.older, i) {
            (0, i) => (i * self.per + 1).to_string(),
            (older, 0) => format!("‹{older}"),
            (older, i) => (older + i).to_string(),
        }
    }
}

/// The parts of the turns that share a bar: one of each paint, what failed on
/// top.
fn summed(turns: &[Vec<Part>]) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for p in turns.iter().flatten() {
        match out.iter_mut().find(|o| o.paint == p.paint) {
            Some(o) => o.value += p.value,
            None => out.push(*p),
        }
    }
    out.sort_by_key(|p| match p.paint {
        Paint::Open => 2,
        Paint::Solved => 1,
        _ => 0,
    });
    out
}

/// The parts of every slot: the average has one, over all the older turns.
fn stacked(turns: &[Vec<Part>], s: Scale) -> Vec<Vec<Part>> {
    if s.per > 1 {
        return turns.chunks(s.per).map(summed).collect();
    }
    let (old, shown) = turns.split_at(s.older.min(turns.len()));
    let mut out = Vec::new();
    if !old.is_empty() {
        let sum: f64 = old.iter().flatten().map(|p| p.value).sum();
        out.push(vec![Part {
            value: sum / old.len() as f64,
            paint: Paint::Older,
        }]);
    }
    out.extend(shown.iter().cloned());
    out
}

/// The height of `value` in eighths of a row; what is there is seen.
fn eighths(value: f64, largest: f64, rows: usize) -> usize {
    match value > 0.0 && largest > 0.0 {
        true => ((value / largest * (rows * 8) as f64).round() as usize).clamp(1, rows * 8),
        false => 0,
    }
}

/// `n` eighths of a cell from below.
fn eighth(n: usize) -> char {
    [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][n.min(8)]
}

/// A failed part on top of another takes whole rows, whatever its share, and
/// the ones below give way: the bar does not grow for it. In a bar of one row
/// the open part has it all.
fn raised(tops: &mut [(usize, Paint)]) {
    for i in (1..tops.len()).rev() {
        let (top, paint) = tops[i];
        if matches!(paint, Paint::Solved | Paint::Open) {
            let below = &mut tops[i - 1].0;
            *below = (*below).min(top.saturating_sub(1) / 8 * 8);
        }
    }
}

/// One cell of a bar whose parts end at `tops` (in eighths, from below).
fn cell(t: &Theme, tops: &[(usize, Paint)], row: usize) -> Option<(char, Style)> {
    let (from, to) = (row * 8, row * 8 + 8);
    // Whole rows where there are no colours or no eighths.
    let is_whole = t.is_mono() || t.ascii;
    let up = |e: usize| if is_whole { e.div_ceil(8) * 8 } else { e };
    let mut here: Vec<(usize, Paint)> = Vec::new();
    let mut below = 0;
    for (top, paint) in tops {
        let (a, b) = (up(below).max(from), up(*top).min(to));
        if b > a {
            here.push((b - a, *paint));
        }
        below = *top;
    }
    let filled: usize = here.iter().map(|h| h.0).sum();
    let style = |p| Style::default().fg(color(t, p));
    match here[..] {
        [] => None,
        [(_, p)] if filled == 8 => Some((fill(t, p), style(p))),
        [(n, low), (_, high)] if filled == 8 => Some((eighth(n), style(low).bg(color(t, high)))),
        // One cell has two colours at most: where the bar ends in it, or a
        // third part begins, the largest part has it.
        _ => {
            let (_, p) = here.iter().rev().max_by_key(|h| h.0).copied()?;
            Some((eighth(filled), style(p)))
        }
    }
}

/// `rows` rows of bars and the one of their turns; those in `bold` stand out.
/// The newest turn has its number, then the older ones' average and the bold
/// ones, then from the left whatever keeps a blank on both sides.
pub(super) fn bars(
    t: &Theme,
    turns: &[Vec<Part>],
    bold: &[usize],
    s: Scale,
    w: usize,
    rows: usize,
) -> Block {
    let mut b = Block::new(w);
    let stacks = stacked(turns, s);
    let sum = |p: &Vec<Part>| p.iter().map(|p| p.value).sum::<f64>();
    let largest = stacks.iter().map(sum).fold(0.0, f64::max);
    for _ in 0..=rows {
        b.row();
    }
    for (i, parts) in stacks.iter().enumerate() {
        let mut total = eighths(sum(parts), largest, rows);
        if parts.last().is_some_and(|p| p.paint == Paint::Open) {
            // Only a whole cell can be hatched.
            total = total.div_ceil(8) * 8;
        }
        let mut below = 0.0;
        let last = parts.len().saturating_sub(1);
        let mut tops: Vec<(usize, Paint)> = Vec::new();
        for (n, p) in parts.iter().enumerate() {
            below += p.value;
            let top = if n == last {
                total
            } else {
                eighths(below, largest, rows).min(total)
            };
            tops.push((top, p.paint));
        }
        raised(&mut tops);
        for row in 0..rows {
            if let Some((c, style)) = cell(t, &tops, row) {
                b.put(rows - 1 - row, i * SLOT, &c.to_string().repeat(BAR), style);
            }
        }
    }
    let is_bold = |i: usize| bold.iter().any(|n| s.slot(*n) == i);
    let last = s.slots.saturating_sub(1);
    let mut order: Vec<usize> = (0..s.slots).collect();
    order.sort_by_key(|i| (*i != last, s.older == 0 || *i > 0, !is_bold(*i), *i));
    let mut placed: Vec<(usize, usize)> = Vec::new();
    for i in order {
        let label = s.label(i);
        let n = label.cells();
        let at = i * SLOT + usize::from(n < 2);
        let is_free =
            |at: usize| at + n <= w && !placed.iter().any(|(a, end)| at <= *end && *a <= at + n);
        // A bold one moves a cell rather than go: its note names no turn.
        let moved = at + usize::from(is_bold(i) && !is_free(at));
        if !is_free(moved) {
            continue;
        }
        let at = moved;
        placed.push((at, at + n));
        let style = match is_bold(i) {
            true => Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
            false => t.dim(),
        };
        b.put(rows, at, &t.coach_text(&label), style);
    }
    b
}

/// What the bars are and what their colours mean, for the parts that are drawn:
/// the first form that leaves all in one row, else the keys have rows of their
/// own. `said` and the words of a key are long and short.
pub(super) fn caption(
    t: &Theme,
    said: &[String; 2],
    keys: &[(Paint, [&'static str; 2])],
    w: usize,
) -> Block {
    let mut b = Block::new(w);
    let chars = |s: &str| s.cells();
    // A blank, `██` and a blank before the words of each.
    let need = |k: usize| {
        keys.iter()
            .map(|(_, words)| 4 + chars(words[k]))
            .sum::<usize>()
    };
    let draw = |b: &mut Block, row: usize, mut x: usize, keys: &[(Paint, [&str; 2])], k: usize| {
        for (paint, words) in keys {
            let mark = fill(t, *paint).to_string().repeat(2);
            b.put(row, x, &mark, Style::default().fg(color(t, *paint)));
            b.put(row, x + 3, &t.coach_text(words[k]), t.dim());
            x += 4 + chars(words[k]);
        }
    };
    let row = b.row();
    let put = |b: &mut Block, said: &str| b.put(row, 0, &t.coach_text(said), t.dim());
    let one = [(0, 0), (0, 1), (1, 0), (1, 1)]
        .into_iter()
        .find(|(s, k): &(usize, usize)| chars(&said[*s]) + need(*k) <= w);
    if let Some((s, k)) = one {
        put(&mut b, &said[s]);
        draw(&mut b, row, chars(&said[s]) + 1, keys, k);
        return b;
    }
    let fits = said.iter().find(|s| chars(s) <= w).unwrap_or(&said[1]);
    put(&mut b, &clip(fits, w));
    // The first has no blank before it.
    match [0, 1].into_iter().find(|k| need(*k) <= w + 1) {
        Some(k) => {
            let row = b.row();
            draw(&mut b, row, 0, keys, k);
        }
        None => {
            for i in 0..keys.len() {
                let row = b.row();
                draw(&mut b, row, 0, &keys[i..=i], 1);
            }
        }
    }
    b
}

/// What happened in a turn.
pub struct Note<'a> {
    pub turn: usize,
    /// Its name, longest first.
    pub names: &'a [String],
    /// Under it, longest first. A leading `≈` hangs in the cell before.
    pub said: Vec<String>,
    pub mark: (char, Role),
    /// The colour of its line: `Dim`, or `Crit` for what is still open.
    pub line: Role,
}

/// Where a note's text goes, and what is free for it there.
#[derive(Clone, Copy)]
struct Place {
    /// Of the notes left.
    note: usize,
    /// The mark's cell, left or right of the line.
    at: usize,
    is_left: bool,
    /// The cells free for the name, and for what stands under it.
    name: usize,
    said: usize,
}

/// The four places a note can have next: the leftmost beside its line on the
/// left or on the right, the rightmost on the right or on the left.
fn places(lines: &[usize], w: usize) -> [Place; 4] {
    let last = lines.len() - 1;
    let place = |note: usize, is_left: bool| {
        let x = lines[note];
        // The next line on each side, and whether this one goes on below.
        let before = lines.iter().filter(|l| **l < x).max();
        let after = lines.iter().filter(|l| **l > x).min();
        let goes_on = lines.iter().filter(|l| **l == x).count() > 1;
        let at = match is_left {
            true => before.map_or(0, |b| b + 2),
            false => x + 2,
        };
        let from = at + MARK;
        let right = after.map_or(w, |a| a - 1);
        let (name, right) = match is_left {
            // A blank and one `─` before the corner.
            true => (
                x.saturating_sub(2 + from),
                if goes_on { x - 1 } else { right },
            ),
            false => (right.saturating_sub(from), right),
        };
        Place {
            note,
            at,
            is_left,
            name,
            said: right.saturating_sub(from),
        }
    };
    [
        place(0, true),
        place(0, false),
        place(last, false),
        place(last, true),
    ]
}

/// How many cells `said` takes from the name's first on.
fn hanging(said: &str) -> usize {
    said.cells() - usize::from(said.starts_with('≈'))
}

fn fits(p: &Place, name: &str, said: &str) -> bool {
    name.cells() <= p.name && hanging(said) <= p.said
}

/// Which note comes next and where, by its index in `notes`: the first place
/// its longest name and words fit, then any name of it, then the widest.
fn placed(notes: &[Note], s: Scale, w: usize) -> Vec<(usize, Place)> {
    let mut left: Vec<usize> = (0..notes.len().min(NOTES)).collect();
    left.sort_by_key(|i| s.slot(notes[*i].turn));
    let mut lines: Vec<usize> = left.iter().map(|i| s.line(notes[*i].turn)).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let all = places(&lines, w);
        let first = |p: &&Place| {
            let n = &notes[left[p.note]];
            fits(p, &n.names[0], &n.said[0])
        };
        let any = |p: &&Place| {
            let n = &notes[left[p.note]];
            n.names.iter().any(|name| fits(p, name, &n.said[0]))
        };
        let widest = || all.iter().rev().max_by_key(|p| p.name.min(p.said));
        let p = all.iter().find(first).or_else(|| all.iter().find(any));
        let Some(p) = p.or_else(widest).copied() else {
            break;
        };
        out.push((left.remove(p.note), p));
        lines.remove(p.note);
    }
    out
}

/// The first note, by its index, that [`notes`] would have to cut.
pub(super) fn first_cut(notes: &[Note], s: Scale, w: usize) -> Option<usize> {
    let is_cut = |(i, p): &(usize, Place)| {
        let n = &notes[*i];
        let fits = |name: &String| n.said.iter().any(|said| fits(p, name, said));
        !n.names.iter().any(fits)
    };
    placed(notes, s, w).into_iter().find(is_cut).map(|(i, _)| i)
}

/// Lines from the notes' turns down to the notes: one row of lines, then two
/// rows a note, its name and what is said about it. What is left of the lines
/// runs on until its turn comes.
pub(super) fn notes(t: &Theme, notes: &[Note], s: Scale, w: usize) -> Block {
    let mut b = Block::new(w);
    let order = placed(notes, s, w);
    if order.is_empty() {
        return b;
    }
    let dim = t.dim();
    let bold = Style::default().fg(t.fg).add_modifier(Modifier::BOLD);
    let line = |role: Role| match role {
        Role::Dim => dim,
        _ => Style::default().fg(role_color(t, role)),
    };
    // Of the lines in one cell the coloured one is seen.
    let at = |lines: &[(usize, Role)], x: usize| {
        let mut here = lines.iter().filter(|l| l.0 == x).map(|l| l.1);
        line(here.find(|r| *r != Role::Dim).unwrap_or(Role::Dim))
    };
    let draw = |b: &mut Block, row: usize, lines: &[(usize, Role)]| {
        for (x, _) in lines {
            b.put(row, *x, &t.coach_text("│"), at(lines, *x));
        }
    };
    // In the order `placed` counts them.
    let mut lines: Vec<(usize, Role)> = (0..notes.len().min(NOTES))
        .map(|i| (s.line(notes[i].turn), notes[i].line))
        .collect();
    lines.sort_by_key(|l| l.0);
    let row = b.row();
    draw(&mut b, row, &lines);
    for (i, p) in order {
        let note = &notes[i];
        let style = at(&lines, s.line(note.turn));
        let (x, role) = lines.remove(p.note);
        let (row, under) = (b.row(), b.row());
        draw(&mut b, row, &lines);
        draw(&mut b, under, &lines);
        let goes_on = lines.iter().any(|l| l.0 == x);
        let name = name(note.names, p.name);
        b.put(
            row,
            p.at,
            &t.coach_text(&note.mark.0.to_string()),
            role_mark(t, note.mark.1),
        );
        b.put(row, p.at + MARK, &t.coach_text(&name), bold);
        if p.is_left {
            let from = p.at + MARK + name.cells() + 1;
            let corner = if goes_on { "┤" } else { "╯" };
            let to = "─".repeat(x.saturating_sub(from));
            b.put(row, from.min(x), &t.coach_text(&to), line(role));
            b.put(row, x, &t.coach_text(corner), style);
        } else {
            let corner = if goes_on { "├" } else { "╰" };
            b.put(row, x, &t.coach_text(corner), style);
        }
        let said = note.said.iter().find(|s| hanging(s) <= p.said);
        let said = match said.or(note.said.last()) {
            Some(s) => clip(s, p.said + usize::from(s.starts_with('≈'))),
            None => continue,
        };
        let at = p.at + MARK - usize::from(said.starts_with('≈'));
        b.put(under, at, &t.coach_text(&said), dim);
    }
    b
}

/// The style of a mark before a name: bold, but for a dim one.
pub(super) fn role_mark(t: &Theme, role: Role) -> Style {
    match role {
        Role::Dim => role_style(t, role),
        _ => Style::default()
            .fg(role_color(t, role))
            .add_modifier(Modifier::BOLD),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Caps;
    use crate::ui::coach_page::{line_of, Cell};

    fn dark(caps: Caps) -> Theme {
        Theme::bundled("default-dark").unwrap().for_caps(caps)
    }

    /// The rows without the page's margin.
    fn text(b: Block) -> Vec<String> {
        let row = |r: Vec<Cell>| -> String {
            let l = line_of(r);
            l.spans.iter().skip(1).map(|s| s.content.as_ref()).collect()
        };
        b.rows
            .into_iter()
            .map(|r| row(r).trim_end().to_string())
            .collect()
    }

    fn drawn(of: &[(usize, &[String], &str)], turns: usize, w: usize) -> Vec<String> {
        let all: Vec<Note> = of
            .iter()
            .map(|(turn, names, said)| Note {
                turn: *turn,
                names,
                said: vec![said.to_string(), "≈22k".into()],
                mark: ('●', Role::Dim),
                line: Role::Dim,
            })
            .collect();
        text(notes(&dark(Caps::full()), &all, scale(turns, w), w))
    }

    fn plain(value: f64) -> Vec<Part> {
        vec![Part {
            value,
            paint: Paint::Rest,
        }]
    }

    #[test]
    fn the_lines_are_the_drawings() {
        let names = ["docs/metrics.md", "src/state.rs", "cargo test"].map(|n| vec![n.to_string()]);
        let got = drawn(
            &[
                (4, &names[0], "≈14k in one read"),
                (9, &names[1], "≈22k in one read"),
                (11, &names[2], "≈18k of output"),
            ],
            14,
            60,
        );
        let want = "
             │                   │       │
             ╰ ● docs/metrics.md │       │
                ≈14k in one read │       │
● src/state.rs ──────────────────╯       │
 ≈22k in one read                        │
● cargo test ────────────────────────────╯
 ≈18k of output";
        assert_eq!(got.join("\n"), want.trim_start_matches('\n'));
    }

    /// Follows one line up from the end of its note's row.
    fn check(rows: &[String], turns: &[usize], s: Scale, w: usize, what: &str) {
        let cells: Vec<Vec<char>> = rows
            .iter()
            .map(|r| {
                assert!(r.cells() <= w, "{what}: {r}");
                let mut c: Vec<char> = r.chars().collect();
                c.resize(w, ' ');
                c
            })
            .collect();
        assert_eq!(rows.len(), 1 + 2 * turns.len(), "{what}");
        let mut ends: Vec<usize> = Vec::new();
        for (y, row) in cells.iter().enumerate().skip(1).step_by(2) {
            let mark = row.iter().position(|c| *c == '●').unwrap();
            assert_eq!(row.iter().filter(|c| **c == '●').count(), 1, "{what}");
            let corner = row.iter().position(|c| "╰╯├┤".contains(*c)).expect(what);
            ends.push(corner);
            // Its line comes down to it without a break.
            for above in &cells[..y] {
                assert!("│├┤".contains(above[corner]), "{what}: {rows:#?}");
            }
            let name: String = row[mark + 2..].iter().take_while(|c| **c != ' ').collect();
            let n = name.cells();
            assert!(!name.contains('…') || n >= 6, "{what}: {rows:#?}");
            if corner > mark {
                let between = &row[mark + 2 + name.cells()..corner];
                assert!(between.len() >= 2 && between[0] == ' ', "{what}: {rows:#?}");
                assert!(between[1..].iter().all(|c| *c == '─'), "{what}: {rows:#?}");
            } else {
                assert_eq!(corner + 2, mark, "{what}");
            }
            assert!(cells[y + 1][mark + 1] == '≈', "{what}: {rows:#?}");
        }
        ends.sort_unstable();
        let mut want: Vec<usize> = turns.iter().map(|t| s.line(*t)).collect();
        want.sort_unstable();
        assert_eq!(ends, want, "{what}: {rows:#?}");
    }

    #[test]
    fn every_note_has_a_place() {
        let names: Vec<Vec<String>> = [4, 9, 15, 24, 40, 60]
            .map(|n| vec![format!("{:a<n$}", "a")])
            .to_vec();
        for w in [40, 58, 60, 62, 77, 97, 128] {
            for turns in [15, 100] {
                let s = scale(turns, w);
                let first = if s.older > 0 { s.older } else { 1 };
                for a in first..=turns.min(first + 14) {
                    for b in (a..=turns.min(first + 14)).step_by(2) {
                        for c in b..=turns.min(first + 14) {
                            let n = |i: usize| &names[(a + b * 2 + c * 3 + i * 5) % names.len()];
                            let of = [a, b, c];
                            let all: Vec<(usize, &[String], &str)> = of
                                .iter()
                                .enumerate()
                                .map(|(i, t)| (*t, n(i).as_slice(), "≈22k in one read"))
                                .collect();
                            check(&drawn(&all, turns, w), &of, s, w, &format!("{w}: {of:?}"));
                            check(&drawn(&all[..1], turns, w), &of[..1], s, w, "one");
                            check(&drawn(&all[1..], turns, w), &of[1..], s, w, "two");
                        }
                    }
                }
            }
        }
    }

    /// A name is cut only where it would not fit anywhere, and then keeps
    /// what tells it apart.
    #[test]
    fn a_cut_name_keeps_its_end() {
        let long = [vec![
            "packages/server/src/observability/handler.rs".to_string()
        ]];
        let got = drawn(
            &[
                (6, &long[0], "≈14k in one read"),
                (7, &long[0], "≈22k in one read"),
                (8, &long[0], "≈18k of output"),
            ],
            14,
            60,
        );
        assert_eq!(got.join("\n").matches("handler.rs").count(), 3, "{got:#?}");
    }

    #[test]
    fn older_turns_share_the_first_slot() {
        let t = dark(Caps::full());
        for n in [0, 1, 14, 15, 16, 100, 1_000, 5_000] {
            let s = scale(n, 60);
            assert_eq!(s.slots, n.min(15), "{n}");
            assert_eq!(s.older, if n > 15 { n - 14 } else { 0 }, "{n}");
            let turns: Vec<Vec<Part>> = (0..n).map(|i| plain(i as f64)).collect();
            let rows = text(bars(&t, &turns, &[n / 2], scale(turns.len(), 60), 60, 6));
            assert_eq!(rows.len(), 7);
            let numbers: Vec<&str> = rows[6].split_whitespace().collect();
            let newest = n.to_string();
            assert_eq!(numbers.last().copied(), (n > 0).then_some(newest.as_str()));
            if s.older > 0 {
                assert_eq!(numbers[0], format!("‹{}", s.older));
                assert_eq!(s.slot(1), 0);
                assert_eq!(s.slot(s.older + 1), 1);
            }
            assert_eq!(n.clamp(1, 15) - 1, s.slot(n.max(1)));
        }
        let mean = &stacked(
            &[plain(2.0), plain(4.0), plain(9.0)],
            Scale {
                slots: 2,
                older: 2,
                per: 1,
            },
        )[0];
        assert_eq!((mean[0].value, mean[0].paint), (3.0, Paint::Older));
    }

    /// A long `‹286` leaves no blank before the next number: that one moves a
    /// cell when its turn has a note, which says no turn itself.
    #[test]
    fn a_bold_turn_beside_the_older_ones_has_its_number() {
        let t = dark(Caps::full());
        let turns: Vec<Vec<Part>> = (0..300).map(|_| plain(1.0)).collect();
        let axis = |bold: &[usize]| {
            text(bars(&t, &turns, bold, scale(turns.len(), 60), 60, 6))
                .pop()
                .unwrap()
        };
        assert!(axis(&[]).starts_with("‹286    288 "), "{}", axis(&[]));
        assert!(axis(&[287]).starts_with("‹286 287 "), "{}", axis(&[287]));
        assert!(axis(&[287, 288]).contains(" 288"), "{}", axis(&[287, 288]));
    }

    #[test]
    fn bars_are_in_proportion() {
        let t = dark(Caps::full());
        let turns: Vec<Vec<Part>> = [1_000_000.0, 500_000.0, 1.0, 0.0].map(plain).to_vec();
        let rows = text(bars(&t, &turns, &[], scale(turns.len(), 60), 60, 6));
        assert_eq!(
            rows,
            [
                "███",
                "███",
                "███",
                "███ ███",
                "███ ███",
                "███ ███ ▁▁▁",
                " 1   2   3   4"
            ]
        );
    }

    fn two(strong: f64, rest: f64) -> Vec<Part> {
        vec![
            Part {
                value: strong,
                paint: Paint::Strong,
            },
            Part {
                value: rest,
                paint: Paint::Rest,
            },
        ]
    }

    #[test]
    fn a_bar_with_two_tops_in_one_cell_keeps_its_height() {
        let t = dark(Caps::full());
        let turns = [two(4.0, 1.0), two(20.0, 28.0)];
        // Of 48 eighths: 5 in all, 4 of them strong; 20 and 48.
        let b = bars(&t, &turns, &[], scale(turns.len(), 8), 8, 6);
        let (strong, rest) = (color(&t, Paint::Strong), color(&t, Paint::Rest));
        let (c, style) = &b.rows[5][0];
        assert_eq!((c.one(), style.fg, style.bg), ('▅', Some(strong), None));
        let (c, style) = &b.rows[3][4];
        assert_eq!(
            (c.one(), style.fg, style.bg),
            ('▄', Some(strong), Some(rest))
        );
        assert_eq!(b.rows[4][4].1.fg, Some(strong));
        assert_eq!(b.rows[0][4].1.fg, Some(rest));
    }

    /// Without colours the strong part has another shape, in whole rows.
    #[test]
    fn the_parts_differ_without_colour() {
        let caps = Caps::full();
        let turns = [two(1.0, 9.0), plain(10.0), two(10.0, 0.0)];
        let mono = dark(Caps { mono: true, ..caps });
        assert_eq!(
            text(bars(&mono, &turns, &[], scale(turns.len(), 12), 12, 3)),
            ["▒▒▒ ▒▒▒ ███", "▒▒▒ ▒▒▒ ███", "███ ▒▒▒ ███", " 1   2   3"]
        );
        let ascii = dark(Caps {
            ascii: true,
            ..caps
        });
        assert_eq!(
            text(bars(&ascii, &turns, &[], scale(turns.len(), 12), 12, 3)),
            ["::: ::: ###", "::: ::: ###", "### ::: ###", " 1   2   3"]
        );
    }

    /// Seen on the background, and the two far enough apart: as `cctop run` and
    /// as Claude Code show them, in truecolor and at 256 colours.
    #[test]
    fn the_two_colours_are_apart() {
        use cctop_charts::colour::{contrast, text256, xterm256};
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let rgb = |p| match color(&t, p) {
                Color::Rgb(r, g, b) => (r, g, b),
                c => panic!("{c:?}"),
            };
            let (rest, strong) = (rgb(Paint::Rest), rgb(Paint::Strong));
            for shown in [|c| c, |c| xterm256(c).1, |c| text256(c).1] {
                let (rest, strong, bg) = (shown(rest), shown(strong), charts(&t).bg);
                // The palette's sand is 2.93:1 on a light background where
                // Claude Code shows it at 256 colours.
                assert!(contrast(rest, bg) >= 2.9, "{name}");
                assert!(contrast(strong, bg) >= 3.0, "{name}");
                assert!(contrast(rest, strong) >= 1.5, "{name}: {rest:?} {strong:?}");
            }
        }
    }

    /// Claude's own part, the helpers' and a failed one's: seen on the
    /// background and apart from each other.
    #[test]
    fn the_three_paints_are_apart() {
        use cctop_charts::colour::{contrast, rgb_to_oklab, text256, xterm256};
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let rgb = |p| match color(&t, p) {
                Color::Rgb(r, g, b) => (r, g, b),
                c => panic!("{c:?}"),
            };
            let all = [Paint::Plain, Paint::Strong, Paint::Failed].map(rgb);
            for shown in [|c| c, |c| xterm256(c).1, |c| text256(c).1] {
                let [plain, strong, failed] = all.map(shown);
                for c in [plain, strong, failed] {
                    assert!(contrast(c, charts(&t).bg) >= 3.0, "{name}: {c:?}");
                }
                // No 12-bit grey is 3:1 on a light background and 1.4:1 from
                // the red as a 256-colour text at once.
                for c in [strong, failed] {
                    let got = contrast(plain, c);
                    assert!(got >= 1.35, "{name}: {plain:?} {c:?} {got:.2}");
                }
                // Orange and red are as light as each other at 256 colours:
                // their hue tells them apart, and the mark at the line's end.
                let (a, b) = (rgb_to_oklab(strong), rgb_to_oklab(failed));
                let d = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
                assert!(d >= 0.08, "{name}: {strong:?} {failed:?} {d:.3}");
            }
        }
    }

    #[test]
    fn a_failed_part_differs_without_colour() {
        let part = |value, paint| Part { value, paint };
        let turn = vec![
            part(1.0, Paint::Failed),
            part(1.0, Paint::Strong),
            part(1.0, Paint::Plain),
        ];
        let caps = Caps::full();
        let mono = dark(Caps { mono: true, ..caps });
        let drawn = |t: &Theme| text(bars(t, std::slice::from_ref(&turn), &[], scale(1, 4), 4, 3));
        assert_eq!(drawn(&mono), ["▒▒▒", "███", "▚▚▚", " 1"]);
        let ascii = dark(Caps {
            ascii: true,
            ..caps
        });
        assert_eq!(drawn(&ascii), [":::", "###", "xxx", " 1"]);
    }

    #[test]
    fn a_caption_keeps_its_keys() {
        let t = dark(Caps::full());
        let said = ["What each turn cost.", "Cost of each turn."].map(String::from);
        let keys = [
            (Paint::Strong, ["a helper", "helper"]),
            (Paint::Failed, ["a helper that failed", "failed"]),
        ];
        for w in 20..=80 {
            let rows = text(caption(&t, &said, &keys, w));
            for r in &rows {
                assert!(r.cells() <= w, "{w}: {rows:#?}");
                assert!(!r.contains('…'), "{w}: {rows:#?}");
            }
            let all = rows.join("\n");
            assert_eq!(all.matches("██").count(), 2, "{w}: {all}");
            assert!(all.contains("helper") && all.contains("failed"), "{w}");
        }
        assert_eq!(
            text(caption(&t, &said, &keys, 60)),
            ["What each turn cost. ██ a helper ██ a helper that failed"]
        );
        assert_eq!(text(caption(&t, &said, &[], 60)), ["What each turn cost."]);
    }

    fn part(value: f64, paint: Paint) -> Part {
        Part { value, paint }
    }

    #[test]
    fn turns_share_a_bar() {
        let t = dark(Caps::full());
        for n in [0, 1, 14, 15, 16, 100, 120, 1_000, 5_000] {
            let s = shared(n, 60);
            assert!(s.slots <= 15 && s.older == 0, "{n}: {s:?}");
            if n <= 16 {
                assert_eq!(s.per, if n > 15 { 2 } else { 1 }, "{n}");
            }
            for turn in 1..=n {
                assert!(s.slot(turn) < s.slots, "{turn} of {n}");
            }
            let turns: Vec<Vec<Part>> = (0..n)
                .map(|i| vec![part(1.0, Paint::Open), part(i as f64, Paint::Rest)])
                .collect();
            let all = stacked(&turns, s);
            assert_eq!(all.len(), s.slots);
            let sum = |of: &[Vec<Part>]| of.iter().flatten().map(|p| p.value).sum::<f64>();
            assert_eq!(sum(&all), sum(&turns), "{n}");
            if s.per > 1 {
                let paints: Vec<Paint> = all[0].iter().map(|p| p.paint).collect();
                assert_eq!(paints, [Paint::Rest, Paint::Open], "what failed on top");
            }
            let axis = text(bars(&t, &turns, &[n / 2], s, 60, 7)).pop().unwrap();
            let numbers: Vec<usize> = axis
                .split_whitespace()
                .map(|w| w.parse().unwrap())
                .collect();
            assert_eq!(numbers.first().copied(), (n > 0).then_some(1), "{axis}");
            assert!(numbers.iter().all(|x| (x - 1) % s.per == 0), "{axis}");
        }
    }

    #[test]
    fn a_failed_call_is_always_seen() {
        let caps = Caps::full();
        let themes = [
            dark(caps),
            dark(Caps { mono: true, ..caps }),
            dark(Caps {
                ascii: true,
                ..caps
            }),
        ];
        for t in &themes {
            for rows in [4, 7] {
                for paint in [Paint::Solved, Paint::Open] {
                    for of in 1..=400usize {
                        let with = |failed: f64| {
                            let rest = part(of as f64 - failed, Paint::Rest);
                            let all = [rest, part(failed, paint)];
                            all.into_iter().filter(|p| p.value > 0.0).collect()
                        };
                        let most = vec![part(400.0, Paint::Rest)];
                        let column = |bar: Vec<Part>| {
                            let turns = [bar, most.clone()];
                            let b = bars(t, &turns, &[], shared(2, 8), 8, rows);
                            (0..rows)
                                .map(|y| (b.rows[y][0].0.one(), b.rows[y][0].1))
                                .collect::<Vec<_>>()
                        };
                        let (bar, plain) = (column(with(1.0)), column(with(0.0)));
                        let is_it = |(c, style): &(char, Style)| match t.is_mono() || t.ascii {
                            true => *c == fill(t, paint),
                            false => style.fg == Some(color(t, paint)),
                        };
                        assert!(bar.iter().any(is_it), "1 of {of} at {rows}: {bar:?}");
                        let height = |cells: &[(char, Style)]| {
                            cells.iter().filter(|(c, _)| *c != ' ').count()
                        };
                        assert_eq!(height(&bar), height(&plain), "1 of {of} at {rows}");
                        if !(t.is_mono() || t.ascii) {
                            let top = |cells: &[(char, Style)]| {
                                cells.iter().map(|c| c.0).find(|c| *c != ' ')
                            };
                            let want = match paint {
                                Paint::Open => Some('▚'),
                                _ => top(&plain),
                            };
                            assert_eq!(top(&bar), want, "1 of {of} at {rows}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn solved_and_open_in_one_bar() {
        let caps = Caps::full();
        let mono = dark(Caps { mono: true, ..caps });
        let turn = [vec![
            part(98.0, Paint::Rest),
            part(1.0, Paint::Solved),
            part(1.0, Paint::Open),
        ]];
        let drawn = |rows| text(bars(&mono, &turn, &[], shared(1, 4), 4, rows));
        assert_eq!(drawn(4), ["▚▚▚", "███", "▒▒▒", "▒▒▒", " 1"]);
        assert_eq!(drawn(2), ["▚▚▚", "███", " 1"]);
        assert_eq!(drawn(1), ["▚▚▚", " 1"]);
    }

    /// Two hues of one brightness are no difference for everyone: what is open
    /// is hatched in colours too, whole cells of it, in the bar and in its key.
    #[test]
    fn an_open_part_is_hatched_in_colours() {
        let t = dark(Caps::full());
        let drawn = |paint, other: f64| {
            let turns = [
                vec![part(5.0, Paint::Rest), part(1.0, paint)],
                vec![part(other, Paint::Rest)],
            ];
            text(bars(&t, &turns, &[], shared(2, 8), 8, 7))
        };
        for other in 1..60 {
            let of = |paint| {
                let rows = drawn(paint, other as f64);
                rows.iter().any(|r| r.starts_with("▚▚▚"))
            };
            assert!(of(Paint::Open) && !of(Paint::Solved), "{other}");
        }
        assert_eq!(fill(&t, Paint::Open), '▚');
        assert_eq!(fill(&t, Paint::Solved), '█');
    }

    /// From the bar to the corner; where two lines share a cell the open one's
    /// is seen.
    #[test]
    fn an_open_line_is_red_all_the_way() {
        let t = dark(Caps::full());
        let crit = Style::default().fg(role_color(&t, Role::Crit));
        let names = ["make site", "git push", "npm test"].map(|n| vec![n.to_string()]);
        let drawn = |of: [(usize, Role); 3]| {
            let all: Vec<Note> = of
                .iter()
                .zip(&names)
                .map(|((turn, line), names)| Note {
                    turn: *turn,
                    names,
                    said: vec!["14:04".into()],
                    mark: ('x', Role::Dim),
                    line: *line,
                })
                .collect();
            notes(&t, &all, shared(14, 60), 60).rows
        };
        let is_line = |c: char| "│─╯╰┤├".contains(c);
        let rows = drawn([(11, Role::Dim), (12, Role::Dim), (13, Role::Crit)]);
        let mut red = 0;
        for (y, row) in rows.iter().enumerate() {
            for (x, (c, style)) in row.iter().enumerate().filter(|(_, c)| is_line(c.0.one())) {
                let is_open = x == 49 || y == 5;
                assert_eq!(*style == crit, is_open, "{x},{y}: {c:?}");
                red += usize::from(is_open);
            }
        }
        assert!(red > 30, "{red}");
        // Two notes on one bar, the open one below the other.
        let rows = drawn([(13, Role::Dim), (13, Role::Crit), (13, Role::Dim)]);
        let last = rows
            .iter()
            .rposition(|r| r.iter().any(|c| "╯╰".contains(c.0.one()) && c.1 != crit));
        assert!(last.is_some());
        assert_eq!((rows[0][49].0.one(), rows[0][49].1), ('│', crit));
        let open = rows.iter().position(|r| {
            r.iter()
                .map(|c| c.0.one())
                .collect::<String>()
                .contains("git push")
        });
        for row in &rows[..=open.unwrap()] {
            let c = &row[49];
            assert!(is_line(c.0.one()) && c.1 == crit, "{c:?}");
        }
    }

    /// Sand, and the two paints of what failed.
    #[test]
    fn sand_orange_and_red_are_apart() {
        use cctop_charts::colour::{contrast, rgb_to_oklab, text256, xterm256};
        for name in ["default-dark", "default-light"] {
            let t = Theme::bundled(name).unwrap().for_caps(Caps::full());
            let rgb = |p| match color(&t, p) {
                Color::Rgb(r, g, b) => (r, g, b),
                c => panic!("{c:?}"),
            };
            let all = [Paint::Rest, Paint::Solved, Paint::Open].map(rgb);
            for shown in [|c| c, |c| xterm256(c).1, |c| text256(c).1] {
                let [sand, orange, red] = all.map(shown);
                for c in [orange, red] {
                    assert!(contrast(c, charts(&t).bg) >= 3.0, "{name}: {c:?}");
                    let got = contrast(sand, c);
                    assert!(got >= 1.4, "{name}: {sand:?} {c:?} {got:.2}");
                }
                let (a, b) = (rgb_to_oklab(orange), rgb_to_oklab(red));
                let d = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
                assert!(d >= 0.08, "{name}: {orange:?} {red:?} {d:.3}");
            }
        }
    }
}
