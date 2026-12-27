//! Cost per turn: one bar per turn from the baseline, coloured by the
//! point's role (a helper agent, a cache rebuild) or the series'. A marker
//! (`over_200k`) sits on top of its turn's bar, or in one of its cells where
//! the bar leaves no row free. A `hill` is the same bars side by side, each
//! as wide as its slot.

use super::{frac, Slots};
use crate::canvas::{polyline, rect, rounded_top, solid, Canvas, Hatch, Ink};
use crate::grid::Grid;
use crate::spec::{ChartSpec, Kind, Point, Role};
use crate::theme::{mix, Theme, STEPS};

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

/// Whether the bars stand side by side, without a gap.
fn joined(spec: &ChartSpec) -> bool {
    spec.kind == Kind::Hill
}

/// A bar's colour: the fold's grey, the step of a `warm` one's height, else
/// its role's.
fn colour(spec: &ChartSpec, t: &Theme, fold: bool, v: f64, role: Role) -> crate::spec::Rgb {
    match role {
        _ if fold => t.dim,
        Role::Warm => {
            let step = (frac(v, &spec.y).clamp(0.0, 1.0) * STEPS as f64).ceil() as usize;
            t.step(role, step, spec.calm)
        }
        r => t.role(r),
    }
}

/// Cells: solid and in eighths for a turn; a cache rebuild (`crit`) is a
/// checker and a helper agent's turn (`s1`) a stripe, both in half cells, so
/// they are told apart without colour.
pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let fold = slots.fold(spec);
    let (rows, width) = (g.rows, g.cols);
    // How many of `steps` a value is high; any value at all shows.
    let steps = |v: f64, steps: usize| {
        let n = (frac(v, &spec.y).clamp(0.0, 1.0) * steps as f64).round() as usize;
        n.max((v > spec.y.from) as usize)
    };
    let eighths = |v: f64| steps(v, rows * 8);
    let halves = |v: f64| steps(v, rows * 2);
    let cols = |i: usize| match joined(spec) {
        true => slots.span(i, width),
        false => slots.cols(i, width),
    };
    // Each turn's bar as the cells it reaches into, for the marker above it.
    let mut tops = Vec::new();
    for (i, v, role) in bars(spec) {
        let folded = fold == Some(i);
        let c = colour(spec, t, folded, v, role);
        let (e, h) = (eighths(v), halves(v));
        let patterned = !folded && matches!(role, Role::Crit | Role::S1);
        let top = if patterned {
            h.div_ceil(2)
        } else {
            e.div_ceil(8)
        };
        tops.push((i, top, c));
        for x in cols(i) {
            match role {
                _ if folded => g.rise(x, e, c),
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
            Some(b) => g.mark(cols(i), t.role(m.role), b.2),
            // The row above the bar.
            None => {
                let row = rows.saturating_sub(1 + bar.map_or(0, |b| b.1));
                for x in cols(i) {
                    g.put(x, row, '━', t.role(m.role), None);
                }
            }
        }
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let fold = slots.fold(spec);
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
    // A bar's left edge and width; joined ones meet on a whole pixel, so no
    // seam shows between them.
    let place = |i: usize| {
        let (x, slot) = slots.px(i, w);
        match joined(spec) {
            true => (x.round(), (x + slot).round() - x.round()),
            false => (x, slot * 2.0 / 3.0),
        }
    };
    let all = bars(spec);
    for (i, v, role) in &all {
        let bh = height(*v);
        if bh <= 0.0 {
            continue;
        }
        let (x, bw) = place(*i);
        let top = base - bh;
        let folded = fold == Some(*i);
        let c = colour(spec, t, folded, *v, *role);
        let shape = match joined(spec) {
            true => rect(x, top, bw, bh),
            false => rounded_top(x, top, bw, bh, bw * 0.2),
        };
        match role {
            _ if folded => cv.fill(shape, &solid(c, 1.0)),
            Role::Crit => cv.hatch(shape, c, Hatch::Checker, None),
            Role::S1 => cv.hatch(shape, c, Hatch::Stripe, None),
            _ => {
                let paint = Ink::Vertical {
                    top: (mix(c, (255, 255, 255), 0.25), 1.0),
                    bottom: (mix(c, (0, 0, 0), 0.35), 1.0),
                    y0: top,
                    y1: base,
                    flat: (c, 1.0),
                };
                cv.fill(shape, &paint);
            }
        }
    }
    for m in &spec.markers {
        let Some(i) = slots.index(m.x) else { continue };
        let bh = all.iter().find(|b| b.0 == i).map_or(0.0, |b| height(b.1));
        let (x, bw) = place(i);
        let r = (bw / 4.0).min(2.0 * u);
        let y = (base - bh + r + u).min(base - r);
        cv.dot(x + bw / 2.0, y, r, t.role(m.role));
    }
}
