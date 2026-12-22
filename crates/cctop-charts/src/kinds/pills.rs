//! The cache: one pill per turn, the full height of the chart, coloured by
//! the point's role (rebuilt, the first turn, no call) or the series'
//! (reused). A marker (`thinking_dropped`) sits at the top of its pill.

use super::Slots;
use crate::canvas::{rounded, solid, Canvas, Hatch};
use crate::grid::Grid;
use crate::spec::{ChartSpec, Role};
use crate::theme::Theme;

/// Cells: solid when reused, a checker when rebuilt (`crit`), only the lower
/// half of the last row when there is nothing to say (`dim`).
pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let mut pills = Vec::new();
    for s in &spec.series {
        for p in &s.points {
            let Some(i) = slots.index(p.x) else { continue };
            let role = p.role.unwrap_or(s.role);
            let c = t.role(role);
            pills.push((i, c));
            for x in slots.cols(i, g.cols) {
                match role {
                    Role::Dim => g.put(x, g.rows - 1, '▄', c, None),
                    Role::Crit => (0..g.rows).for_each(|r| g.put(x, r, '▚', c, None)),
                    _ => (0..g.rows).for_each(|r| g.put(x, r, '█', c, None)),
                }
            }
        }
    }
    for m in &spec.markers {
        let Some(i) = slots.index(m.x) else { continue };
        let pill = pills.iter().rev().find(|p| p.0 == i).map(|p| p.1);
        for x in slots.cols(i, g.cols) {
            if g.rows == 1 {
                g.put(x, 0, '▀', t.role(m.role), pill);
            } else {
                g.put(x, 0, '━', t.role(m.role), None);
            }
        }
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme) {
    let slots = Slots::of(&spec.x);
    let (top, ph) = (cv.h * 0.125, cv.h * 0.75);
    for s in &spec.series {
        for p in &s.points {
            let Some(i) = slots.index(p.x) else { continue };
            let (x, slot) = slots.px(i, cv.w);
            let pw = slot * 2.0 / 3.0;
            let role = p.role.unwrap_or(s.role);
            let r = ph * 7.0 / 24.0;
            match role {
                Role::Crit => cv.hatch(rounded(x, top, pw, ph, r), t.crit, Hatch::Checker, None),
                // Nothing to say about it: the lower third.
                Role::Dim => cv.fill(
                    rounded(x, top + ph * 2.0 / 3.0, pw, ph / 3.0, r),
                    &solid(t.dim, 1.0),
                ),
                _ => cv.fill(rounded(x, top, pw, ph, r), &solid(t.role(role), 1.0)),
            }
        }
    }
    for m in &spec.markers {
        let Some(i) = slots.index(m.x) else { continue };
        let (x, slot) = slots.px(i, cv.w);
        let pw = slot * 2.0 / 3.0;
        let r = pw.min(ph) * 0.18;
        cv.dot(x + pw / 2.0, top + ph * 0.1 + r, r, t.role(m.role));
    }
}
