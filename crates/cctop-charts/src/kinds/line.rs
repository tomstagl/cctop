//! What `area_forecast` and `cumulative_forecast` share: a filled line over
//! the x axis, a forecast past its end, threshold lines and markers.
//!
//! The first series is the line. Any later series is a band under it (the
//! context's fixed prefix): filled flat, with no line of its own.
//!
//! Cells: each column samples the series at its centre and rises to the
//! value in eighths. A band lies over the area, at least an eighth high, its
//! top never on a cell's edge, so that it ends in a gap or against the area
//! behind it; where both end in one cell the area shows, the band if it can.
//! Past the line's end the forecast rises in every second column in the
//! ramp's quietest step; one too narrow to hold such a column takes the one
//! it has. A threshold is a dash on the other columns, over everything, so a
//! budget stays visible once the line passes it; in a chart one row high it
//! has no height to show and takes blank cells only. A marker is a line from
//! its value to the axis. `now` is not drawn in cells (the line's end is now); a
//! picture gives it a dot.

use super::{col_of, frac, row_of, value_at};
use crate::canvas::{circle, polyline, solid, Canvas, Ink};
use crate::grid::{Grid, RISE};
use crate::spec::{ChartSpec, Point, Rgb};
use crate::theme::Theme;

/// How the area under the line is filled in a picture.
#[derive(Clone, Copy)]
pub(super) enum AreaFill {
    /// The series colour fading from 60 % at the top to 6 % at the bottom.
    Fade,
    /// The series colour at 14 % throughout.
    Flat,
}

/// A point on the picture, in pixels.
type Xy = (f32, f32);

fn sorted(points: &[Point]) -> Vec<Point> {
    let mut v = points.to_vec();
    v.sort_by(|a, b| a.x.total_cmp(&b.x));
    v
}

pub(super) fn cells(spec: &ChartSpec, g: &mut Grid, t: &Theme) {
    let (w, h) = (g.cols, g.rows);
    if w == 0 || h == 0 {
        return;
    }
    let span_x = spec.x.to - spec.x.from;
    let x_at = |c: usize| spec.x.from + (c as f64 + 0.5) / w as f64 * span_x;
    let eighths = |v: f64| (frac(v, &spec.y).clamp(0.0, 1.0) * (h * 8) as f64).round() as usize;
    let series: Vec<(Vec<Point>, _)> = spec
        .series
        .iter()
        .map(|s| (sorted(&s.points), t.role(s.role)))
        .collect();
    let end = series
        .iter()
        .filter_map(|(p, _)| p.last().map(|p| p.x))
        .fold(f64::MIN, f64::max);

    if let Some(f) = &spec.forecast {
        let ahead = |c: &usize| {
            let x = x_at(*c);
            x >= f.from.x && x <= f.to.x && x > end
        };
        let every_second = (0..w).step_by(2).any(|c| ahead(&c));
        for c in (0..w).filter(ahead) {
            if every_second && c % 2 == 1 {
                continue;
            }
            let x = x_at(c);
            let k = if f.to.x > f.from.x {
                (x - f.from.x) / (f.to.x - f.from.x)
            } else {
                1.0
            };
            let v = f.from.y + (f.to.y - f.from.y) * k;
            g.rise(c, eighths(v), t.quiet());
        }
    }
    for c in 0..w {
        // How high the column is filled by the series before.
        let mut under = 0;
        for (i, (points, colour)) in series.iter().enumerate() {
            let Some(v) = value_at(points, x_at(c)) else {
                continue;
            };
            let n = eighths(v);
            if i == 0 {
                g.rise(c, n, *colour);
                under = n;
                continue;
            }
            if v > spec.y.from {
                band(g, c, n.max(1), under, *colour);
                under = under.max(n);
            }
        }
    }
    for th in &spec.thresholds {
        let f = frac(th.y, &spec.y);
        if (0.0..=1.0).contains(&f) {
            let row = row_of(f, h);
            for c in (1..w).step_by(2) {
                if h > 1 || g.at(c, row).ch == ' ' {
                    g.put(c, row, '━', t.role(th.role), None);
                }
            }
        }
    }
    for m in spec.markers.iter().filter(|m| m.kind != "now") {
        let Some(c) = col_of(frac(m.x, &spec.x), w) else {
            continue;
        };
        let y =
            m.y.or_else(|| series.iter().find_map(|(p, _)| value_at(p, m.x)));
        let Some(y) = y else { continue };
        for row in row_of(frac(y, &spec.y), h)..h {
            g.put(c, row, '┃', t.role(m.role), None);
        }
    }
}

/// A band `n` eighths high in column `c`, over an area `under` eighths high.
///
/// Where both end in one cell the area must still show, by its shape and not
/// by a colour behind the band alone: the cell is the band to its middle and
/// the area above (`▀`), or the area at its own height without the band's
/// part of that cell, whichever paints fewer eighths wrong.
fn band(g: &mut Grid, c: usize, n: usize, under: usize, colour: Rgb) {
    let n = if n % 8 == 0 && under > n { n - 1 } else { n };
    let cell = n.div_ceil(8);
    let top = g.rows - cell;
    let behind = g.at(c, top);
    g.rise(c, n, colour);
    let Some(area) = behind.fg.filter(|_| under > n) else {
        return;
    };
    if under.div_ceil(8) > cell {
        g.put(c, top, RISE[n % 8], colour, Some(area));
        return;
    }
    let (band, area_n) = (n - (cell - 1) * 8, under - (cell - 1) * 8);
    if band.abs_diff(4) + (8 - area_n) < band {
        g.put(c, top, '▀', area, Some(colour));
    } else {
        g.put(c, top, RISE[area_n], area, None);
    }
}

pub(super) fn picture(spec: &ChartSpec, cv: &mut Canvas, t: &Theme, fill: AreaFill) {
    let (w, h, u) = (cv.w, cv.h, cv.u);
    let margin = 2.0 * u;
    // The right edge keeps a dot's radius clear: `now` and a compaction at
    // the last turn are whole dots, not halves (POC 7).
    let inset = 5.0 * u;
    let px = |x: f64| (frac(x, &spec.x).clamp(0.0, 1.0) as f32) * (w - inset);
    let py = |y: f64| (h - margin) - (frac(y, &spec.y).clamp(0.0, 1.0) as f32) * (h - 2.0 * margin);
    // A series' line and the area under it, down to the bottom edge.
    let shape = |points: &[Point]| -> Option<(Vec<Xy>, Vec<Xy>)> {
        let (first, last) = (points.first()?, points.last()?);
        let line: Vec<Xy> = points.iter().map(|p| (px(p.x), py(p.y))).collect();
        let mut area = line.clone();
        area.push((px(last.x), h));
        area.push((px(first.x), h));
        Some((line, area))
    };

    // The midline.
    cv.stroke(
        polyline(&[(0.0, h / 2.0), (w, h / 2.0)], false),
        t.track,
        u,
        None,
    );
    if let Some(f) = &spec.forecast {
        let cone = [
            (px(f.from.x), py(f.from.y)),
            (px(f.to.x), py(f.high)),
            (px(f.to.x), py(f.low)),
        ];
        cv.fill(polyline(&cone, true), &solid(t.role(f.role), 0.09));
    }
    let mut line = None;
    if let Some(s) = spec.series.first() {
        if let Some((l, area)) = shape(&sorted(&s.points)) {
            let colour = t.role(s.role);
            let paint = match fill {
                AreaFill::Fade => Ink::Vertical {
                    top: (colour, 0.6),
                    bottom: (colour, 0.06),
                    y0: py(spec.y.to),
                    y1: h,
                    flat: (colour, 0.25),
                },
                AreaFill::Flat => solid(colour, 0.14),
            };
            cv.fill(polyline(&area, true), &paint);
            line = Some((l, colour));
        }
    }
    for s in spec.series.iter().skip(1) {
        if let Some((_, area)) = shape(&sorted(&s.points)) {
            cv.fill(polyline(&area, true), &solid(t.role(s.role), 0.75));
        }
    }
    if let Some((l, colour)) = line {
        cv.stroke(polyline(&l, false), colour, 2.2 * u, None);
    }
    if let Some(f) = &spec.forecast {
        let fc = [(px(f.from.x), py(f.from.y)), (px(f.to.x), py(f.to.y))];
        cv.stroke(
            polyline(&fc, false),
            t.role(f.role),
            1.6 * u,
            Some((5.0 * u, 4.0 * u)),
        );
    }
    for th in &spec.thresholds {
        let f = frac(th.y, &spec.y);
        if (0.0..=1.0).contains(&f) {
            let y = py(th.y);
            cv.stroke(
                polyline(&[(0.0, y), (w, y)], false),
                t.role(th.role),
                1.3 * u,
                Some((4.0 * u, 4.0 * u)),
            );
        }
    }
    for m in &spec.markers {
        if !(0.0..=1.0).contains(&frac(m.x, &spec.x)) {
            continue;
        }
        let y = m.y.or_else(|| {
            spec.series
                .iter()
                .find_map(|s| value_at(&sorted(&s.points), m.x))
        });
        let Some(y) = y else { continue };
        let r = if m.kind == "now" { 4.0 * u } else { 4.5 * u };
        cv.fill(circle(px(m.x), py(y), r), &solid(t.role(m.role), 1.0));
    }
}
