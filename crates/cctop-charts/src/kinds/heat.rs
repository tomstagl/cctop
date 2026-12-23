//! Tool calls: one row per series, one cell per turn, taller = more calls
//! (eight levels relative to the y axis's top, each a step of the row's
//! ramp too). A marker with a `row` (`failed`) paints that cell.

use super::{frac, Slots};
use crate::canvas::{rounded, solid, Canvas, Hatch};
use crate::grid::{Grid, RISE};
use crate::spec::{ChartSpec, Rgb, Role};
use crate::theme::{Theme, STEPS};

/// The level of `v` calls, 1 to [`STEPS`]; `None` without a call.
fn level(spec: &ChartSpec, v: f64) -> Option<usize> {
    if v <= 0.0 {
        return None;
    }
    if spec.y.to <= spec.y.from {
        return Some(STEPS);
    }
    let f = frac(v, &spec.y);
    Some(((f * STEPS as f64).ceil() as usize).clamp(1, STEPS))
}

/// Each call-bearing (row, slot, level, role), then the markers'
/// (row, slot, role).
type Marks = (Vec<(usize, usize, usize, Role)>, Vec<(usize, usize, Role)>);

fn marks(spec: &ChartSpec) -> Marks {
    let slots = Slots::of(&spec.x);
    let mut calls = Vec::new();
    for (r, s) in spec.series.iter().enumerate() {
        for p in &s.points {
            if let (Some(i), Some(l)) = (slots.index(p.x), level(spec, p.y)) {
                calls.push((r, i, l, p.role.unwrap_or(s.role)));
            }
        }
    }
    let failed = spec
        .markers
        .iter()
        .filter_map(|m| Some((m.row?, slots.index(m.x)?, m.role)))
        .filter(|m| m.0 < spec.series.len())
        .collect();
    (calls, failed)
}

/// Cells: a level is a height in eighths and a step of the ramp, a failure
/// a checker. Tools that share a row (the one-row form) show the one with
/// the most calls.
pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let n = spec.series.len();
    if n == 0 {
        return;
    }
    let fold = slots.fold(spec);
    let rows = g.rows;
    let row = |r: usize| r * rows / n;
    let (mut calls, failed) = marks(spec);
    // The tallest of a cell is drawn last; of equals, the first tool.
    calls.sort_by_key(|c| (c.2, std::cmp::Reverse(c.0)));
    for (r, i, l, role) in calls {
        for x in slots.cols(i, g.cols) {
            g.put(
                x,
                row(r),
                RISE[l],
                colour(spec, t, fold == Some(i), role, l),
                None,
            );
        }
    }
    for (r, i, role) in failed {
        for x in slots.cols(i, g.cols) {
            g.put(x, row(r), '▚', t.role(role), None);
        }
    }
}

/// A cell's colour: the step of its row's ramp, the older turns' plain grey.
fn colour(spec: &ChartSpec, t: &Theme, fold: bool, role: Role, level: usize) -> Rgb {
    if fold {
        t.dim
    } else {
        t.step(role, level, spec.calm)
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let fold = slots.fold(spec);
    let rows = spec.series.len();
    if rows == 0 {
        return;
    }
    let band = cv.h / rows as f32;
    let (bh, by) = (band * 0.75, band * 0.125);
    let cv_w = cv.w;
    let (calls, failed) = marks(spec);
    let bw = slots.px(0, cv.w).1 * 0.87;
    // `share` of the band's height, from its bottom.
    let shape = |r: usize, i: usize, share: f32| {
        let (x, slot) = slots.px(i, cv_w);
        let (y, h) = (r as f32 * band + by + bh * (1.0 - share), bh * share);
        rounded(x + (slot - bw) / 2.0, y, bw, h, bw.min(bh) * 0.25)
    };
    // A failed cell is the checker alone, not the calls behind it.
    let fails = |r: usize, i: usize| failed.iter().any(|f| (f.0, f.1) == (r, i));
    for (r, i, l, role) in calls.iter().filter(|c| !fails(c.0, c.1)) {
        let paint = solid(colour(spec, t, fold == Some(*i), *role, *l), 1.0);
        cv.fill(shape(*r, *i, *l as f32 / STEPS as f32), &paint);
    }
    for (r, i, role) in &failed {
        cv.hatch(shape(*r, *i, 1.0), t.role(*role), Hatch::Checker, None);
    }
}
