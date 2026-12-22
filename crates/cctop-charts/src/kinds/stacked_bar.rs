//! The window's composition: one segment per series in order, each as wide
//! as its first point's `y` is of the x axis; what is left is the track.
//! A `dim` segment is space nothing uses (free) and is drawn as the track;
//! a `crit` segment is space held back (the buffer).

use super::{frac, track};
use crate::canvas::{rect, rounded, solid, Canvas};
use crate::grid::Grid;
use crate::spec::{ChartSpec, Role};
use crate::theme::Theme;

fn colour(t: &Theme, role: Role) -> crate::spec::Rgb {
    match role {
        Role::Dim => t.track,
        r => t.role(r),
    }
}

/// Each segment's (start, end) as fractions of the width, and its role.
fn segments(spec: &ChartSpec) -> Vec<(f64, f64, Role)> {
    let mut at = spec.x.from;
    let mut out = Vec::new();
    for s in &spec.series {
        let v = s.points.first().map_or(0.0, |p| p.y.max(0.0));
        let a = frac(at, &spec.x).clamp(0.0, 1.0);
        at += v;
        let b = frac(at, &spec.x).clamp(0.0, 1.0);
        if v > 0.0 {
            out.push((a, b, s.role));
        }
    }
    out
}

/// Cells: each segment starts on a cell of its own and ends at its share in
/// eighths, never on a cell's edge, so there is always a gap to the next one.
/// Free space is the low track, the reserve a checker.
pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let width = g.cols * 8;
    let segments = segments(spec);
    let n = segments.len();
    // Every row is the same; the cell the next segment starts in.
    let mut start = 0;
    for (i, (_, b, role)) in segments.into_iter().enumerate() {
        if start >= g.cols {
            break;
        }
        // At least half a cell, and a cell left for each segment to come.
        let room = g.cols.saturating_sub(n - 1 - i) * 8;
        let end = ((b * width as f64).round() as usize)
            .min(room)
            .max(start * 8 + 4);
        let next = end.div_ceil(8);
        for row in 0..g.rows {
            match role {
                Role::Dim => track(g, row, start, next, t),
                Role::Crit => (start..next).for_each(|x| g.put(x, row, '▚', t.crit, None)),
                _ => {
                    let end = if end % 8 == 0 { end - 1 } else { end };
                    g.run(row, start, end - start * 8, t.role(role));
                }
            }
        }
        start = next;
    }
    for row in 0..g.rows {
        track(g, row, start, g.cols, t);
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let (top, bh) = (cv.h * 3.0 / 16.0, cv.h * 10.0 / 16.0);
    let track = rounded(0.0, top, cv.w, bh, bh / 2.0);
    let Some(mask) = cv.mask(&track) else { return };
    cv.fill(track, &solid(t.track, 1.0));
    for (a, b, role) in segments(spec) {
        let (x0, x1) = (a as f32 * cv.w, b as f32 * cv.w);
        cv.fill_masked(
            rect(x0, top, x1 - x0, bh),
            &solid(colour(t, role), 1.0),
            &mask,
        );
    }
}
