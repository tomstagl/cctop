//! Cost per turn: one bar per turn from the baseline, coloured by the
//! point's role (a helper agent, a cache rebuild) or the series'. A marker
//! (`over_200k`) sits on top of its turn's bar, or in one of its cells where
//! the bar leaves no row free.

use super::{frac, Slots};
use crate::canvas::{polyline, rounded_top, vertical, Canvas, Hatch};
use crate::grid::Grid;
use crate::spec::{ChartSpec, Point, Role};
use crate::theme::{mix, Theme};

/// Each turn's (slot, value, role) of the first series.
fn bars(spec: &ChartSpec) -> Vec<(usize, f64, Role)> {
    let slots = Slots::of(&spec.x);
    let Some(s) = spec.series.first() else {
        return Vec::new();
    };
    s.points
        .iter()
        .filter_map(|p: &Point| Some((slots.index(p.x)?, p.y, p.role.unwrap_or(s.role))))
        .collect()
}

/// Cells: solid and in eighths for a turn; a cache rebuild (`crit`) is a
/// checker and a helper agent's turn (`s1`) a stripe, both in half cells, so
/// they are told apart without colour.
pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let rows = g.rows;
    // How many of `steps` a value is high; any value at all shows.
    let steps = |v: f64, steps: usize| {
        let n = (frac(v, &spec.y).clamp(0.0, 1.0) * steps as f64).round() as usize;
        n.max((v > spec.y.from) as usize)
    };
    let eighths = |v: f64| steps(v, rows * 8);
    let halves = |v: f64| steps(v, rows * 2);
    // Each turn's bar as the cells it reaches into, for the marker above it.
    let mut tops = Vec::new();
    for (i, v, role) in bars(spec) {
        let (e, h, c) = (eighths(v), halves(v), t.role(role));
        let patterned = matches!(role, Role::Crit | Role::S1);
        let top = if patterned {
            h.div_ceil(2)
        } else {
            e.div_ceil(8)
        };
        tops.push((i, top, c));
        for x in slots.cols(i, g.cols) {
            match role {
                Role::Crit => g.textured(x, h, '▚', '▖', c),
                Role::S1 => g.textured(x, h, '▐', '▗', c),
                _ => g.rise(x, e, c),
            }
        }
    }
    for m in &spec.markers {
        let Some(i) = slots.index(m.x) else { continue };
        let bar = tops.iter().find(|b| b.0 == i);
        match bar.filter(|b| b.1 >= rows) {
            Some(b) => g.mark(slots.cols(i, g.cols), t.role(m.role), b.2),
            // The row above the bar.
            None => {
                let row = rows.saturating_sub(1 + bar.map_or(0, |b| b.1));
                for x in slots.cols(i, g.cols) {
                    g.put(x, row, '━', t.role(m.role), None);
                }
            }
        }
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let (w, h, u) = (cv.w, cv.h, cv.u);
    let base = h - u;
    let full = h - 4.0 * u;
    cv.stroke(
        polyline(&[(0.0, h - 0.5 * u), (w, h - 0.5 * u)], false),
        t.track,
        u,
        None,
    );
    let height = |v: f64| {
        let bh = frac(v, &spec.y).clamp(0.0, 1.0) as f32 * full;
        if v > spec.y.from {
            bh.max(u)
        } else {
            bh
        }
    };
    let all = bars(spec);
    for (i, v, role) in &all {
        let bh = height(*v);
        if bh <= 0.0 {
            continue;
        }
        let (x, slot) = slots.px(*i, w);
        let bw = slot * 2.0 / 3.0;
        let top = base - bh;
        let c = t.role(*role);
        let shape = rounded_top(x, top, bw, bh, bw * 0.2);
        match role {
            Role::Crit => cv.hatch(shape, c, Hatch::Checker, None),
            Role::S1 => cv.hatch(shape, c, Hatch::Stripe, None),
            _ => {
                let paint = vertical(
                    (mix(c, (255, 255, 255), 0.25), 1.0),
                    (mix(c, (0, 0, 0), 0.35), 1.0),
                    top,
                    base,
                );
                cv.fill(shape, &paint);
            }
        }
    }
    for m in &spec.markers {
        let Some(i) = slots.index(m.x) else { continue };
        let bh = all.iter().find(|b| b.0 == i).map_or(0.0, |b| height(b.1));
        let (x, slot) = slots.px(i, w);
        let bw = slot * 2.0 / 3.0;
        let r = (bw / 4.0).min(2.0 * u);
        let y = (base - bh + r + u).min(base - r);
        cv.dot(x + bw / 2.0, y, r, t.role(m.role));
    }
}
