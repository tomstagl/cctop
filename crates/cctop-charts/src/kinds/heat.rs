//! Tool calls: one row per series, one cell per turn, taller = more calls
//! (eight levels relative to the y axis's top, each a step of the row's
//! ramp too). A marker with a `row` (`failed`) paints that cell.

use super::{frac, Slots};
use crate::canvas::{rounded, solid, Canvas};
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
    let rows = g.rows;
    let row = |r: usize| r * rows / n;
    let (mut calls, failed) = marks(spec);
    // The tallest of a cell is drawn last; of equals, the first tool.
    calls.sort_by_key(|c| (c.2, std::cmp::Reverse(c.0)));
    for (r, i, l, role) in calls {
        for x in slots.cols(i, g.cols) {
            g.put(x, row(r), RISE[l], t.ramp(role)[l - 1], None);
        }
    }
    for (r, i, role) in failed {
        for x in slots.cols(i, g.cols) {
            g.put(x, row(r), '▚', t.role(role), None);
        }
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let rows = spec.series.len();
    if rows == 0 {
        return;
    }
    let band = cv.h / rows as f32;
    let (bh, by) = (band * 0.75, band * 0.125);
    let (calls, failed) = marks(spec);
    let colour = |l: usize, role| -> Rgb { t.ramp(role)[l - 1] };
    let calls = calls
        .into_iter()
        .map(|(r, i, l, role)| (r, i, colour(l, role)));
    let failed = failed.into_iter().map(|(r, i, role)| (r, i, t.role(role)));
    for (r, i, colour) in calls.chain(failed) {
        let (x, slot) = slots.px(i, cv.w);
        let bw = slot * 0.87;
        cv.fill(
            rounded(
                x + (slot - bw) / 2.0,
                r as f32 * band + by,
                bw,
                bh,
                bw.min(bh) * 0.25,
            ),
            &solid(colour, 1.0),
        );
    }
}
