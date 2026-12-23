//! The Overview page's context (#79): one column per turn in cells, on the
//! same slots as `bars`, `pills` and `heat`, a smooth area through the slots'
//! middles in a picture. A column is drawn in its point's role: past the
//! Watch line solid in another colour and under a `•` (`past_watch`), inside
//! the Act band a checker. The threshold is a dashed `━` over the columns
//! that do not reach it.

use super::{frac, row_of, Slots};
use crate::canvas::{polyline, rounded_top, solid, Canvas, Hatch};
use crate::grid::Grid;
use crate::spec::{ChartSpec, Point, Rgb, Role};
use crate::theme::Theme;

/// Each turn's (slot, value, role) in the order of the turns.
fn columns(spec: &ChartSpec, slots: &Slots) -> Vec<(usize, f64, Role)> {
    let Some(s) = spec.series.first() else {
        return Vec::new();
    };
    let mut out: Vec<_> = s
        .points
        .iter()
        .filter_map(|p: &Point| Some((slots.index(p.x)?, p.y, p.role.unwrap_or(s.role))))
        .collect();
    out.sort_by_key(|c| c.0);
    out
}

pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let fold = slots.fold(spec);
    let (w, rows) = (g.cols, g.rows);
    let all = columns(spec, &slots);
    let steps = |v: f64, steps: usize| {
        let n = (frac(v, &spec.y).clamp(0.0, 1.0) * steps as f64).round() as usize;
        n.max((v > spec.y.from) as usize)
    };
    for (i, v, role) in &all {
        for x in slots.cols(*i, w) {
            match role {
                _ if fold == Some(*i) => g.rise(x, steps(*v, rows * 8), t.dim),
                Role::Crit => g.textured(x, steps(*v, rows * 2), '▚', '▖', t.crit),
                r => g.rise(x, steps(*v, rows * 8), t.role(*r)),
            }
        }
    }
    // In one row a limit has no height to show.
    for th in spec.thresholds.iter().filter(|_| rows > 1) {
        let f = frac(th.y, &spec.y);
        if !(0.0..=1.0).contains(&f) {
            continue;
        }
        let row = row_of(f, rows);
        let past: Vec<_> = all
            .iter()
            .filter(|c| c.1 >= th.y)
            .map(|c| slots.span(c.0, w))
            .collect();
        // Not in the last cell: the limit's label stands right after it.
        for x in (0..w.saturating_sub(1)).step_by(2) {
            if g.at(x, row).ch == ' ' && !past.iter().any(|p| p.contains(&x)) {
                g.put(x, row, '━', t.role(th.role), None);
            }
        }
    }
    for m in spec.markers.iter().filter(|m| m.kind == "past_watch") {
        let Some((i, v, role)) = all.iter().find(|c| Some(c.0) == slots.index(m.x)) else {
            continue;
        };
        let e = steps(*v, rows * 8);
        let cols = slots.cols(*i, w);
        // The middle one of its cells: the others still show the column.
        let (at, top) = (cols.start + cols.len() / 2, e.div_ceil(8));
        if top < rows {
            g.put(at, rows - 1 - top, '•', t.role(m.role), None);
        } else if e >= 8 {
            // No row free: on the column's colour, in its highest full cell.
            g.put(at, rows - e / 8, '•', t.track, Some(t.role(*role)));
        } else {
            g.put(at, 0, '•', t.role(m.role), None);
        }
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let fold = slots.fold(spec);
    let (w, h, u) = (cv.w, cv.h, cv.u);
    let (base, full) = (h - u, h - 6.0 * u);
    let y = |v: f64| base - frac(v, &spec.y).clamp(0.0, 1.0) as f32 * full;
    let floor = h - 0.5 * u;
    cv.stroke(
        polyline(&[(0.0, floor), (w, floor)], false),
        t.track,
        u,
        None,
    );
    let bar = |i: usize| {
        let (x, slot) = slots.px(i, w);
        (x, slot * 2.0 / 3.0)
    };
    let all = columns(spec, &slots);
    for (i, v, _) in all.iter().filter(|c| fold == Some(c.0)) {
        let ((x, bw), top) = (bar(*i), y(*v));
        let shape = rounded_top(x, top, bw, base - top, bw * 0.2);
        cv.fill(shape, &solid(t.dim, 1.0));
    }
    // The curve: level over the first half of the first turn's column and the
    // last half of the last one's, straight between their middles.
    let turns: Vec<_> = all.iter().filter(|c| fold != Some(c.0)).collect();
    if let (Some(first), Some(last)) = (turns.first(), turns.last()) {
        let mut line: Vec<((f32, f32), Role)> = vec![((bar(first.0).0, y(first.1)), first.2)];
        for (i, v, role) in &turns {
            let (x, bw) = bar(*i);
            line.push((((x + bw / 2.0).round(), y(*v)), *role));
        }
        let (x, bw) = bar(last.0);
        line.push(((x + bw, y(last.1)), last.2));
        // One piece a colour, each from where the piece before it ends.
        let mut at = 0;
        while at + 1 < line.len() {
            let role = line[at + 1].1;
            let end = (at + 1..line.len())
                .take_while(|k| line[*k].1 == role)
                .last()
                .unwrap_or(at + 1);
            let piece: Vec<(f32, f32)> = line[at..=end].iter().map(|p| p.0).collect();
            let mut area = piece.clone();
            area.push((piece[piece.len() - 1].0, base));
            area.push((piece[0].0, base));
            let c: Rgb = t.role(role);
            match role {
                Role::Crit => cv.hatch(polyline(&area, true), c, Hatch::Checker, None),
                _ => cv.fill(polyline(&area, true), &solid(c, 0.25)),
            }
            cv.stroke(polyline(&piece, false), c, 2.2 * u, None);
            at = end;
        }
    }
    for th in &spec.thresholds {
        if (0.0..=1.0).contains(&frac(th.y, &spec.y)) {
            cv.stroke(
                polyline(&[(0.0, y(th.y)), (w, y(th.y))], false),
                t.role(th.role),
                1.3 * u,
                Some((4.0 * u, 4.0 * u)),
            );
        }
    }
    for m in spec.markers.iter().filter(|m| m.kind == "past_watch") {
        let Some((i, v, _)) = turns.iter().find(|c| Some(c.0) == slots.index(m.x)) else {
            continue;
        };
        let (x, bw) = bar(*i);
        cv.dot(x + bw / 2.0, y(*v), (bw / 4.0).min(3.0 * u), t.role(m.role));
    }
}
