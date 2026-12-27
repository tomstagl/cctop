//! The picture canvas: the few shapes the chart kinds draw with, put down as
//! antialiased pixels (a tiny-skia pixmap) or as the text of an SVG (#82), so
//! the two show the same. There is no text API here on purpose.

use std::fmt::Write as _;

use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient,
    Mask, Paint, Path, PathBuilder, PathSegment, Pattern, Pixmap, Point, PremultipliedColorU8,
    Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

use crate::spec::Rgb;

/// A fill that is told from a solid one without its colour: the pictures'
/// answer to the cells' `▚` and `▐`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hatch {
    Checker,
    /// Upright stripes.
    Stripe,
}

/// What a shape is filled with.
#[derive(Clone, Copy)]
pub(crate) enum Ink {
    Solid(Rgb, f32),
    /// From `top` at `y0` to `bottom` at `y1`; `flat` where there are no
    /// gradients (an SVG).
    Vertical {
        top: (Rgb, f32),
        bottom: (Rgb, f32),
        y0: f32,
        y1: f32,
        flat: (Rgb, f32),
    },
}

/// Where the shapes go.
enum Sheet {
    Pixels(Pixmap),
    Svg(Svg),
}

/// The parts of an SVG: `defs` once each, `body` in drawing order, and the
/// dots, which come last and clear a ring of `body` around them.
#[derive(Default)]
struct Svg {
    defs: String,
    patterns: Vec<(Rgb, Hatch)>,
    body: String,
    rings: String,
    dots: String,
}

/// What a shape is cut to.
pub(crate) enum Clip {
    Pixels(Mask),
    /// The one clip path of an SVG.
    Svg,
}

pub(crate) struct Canvas {
    sheet: Sheet,
    pub w: f32,
    pub h: f32,
    /// The stroke unit: 1 px per 128 px of height, never below 1 (a chart
    /// eight cells high at 1× has 1 px lines; at 2×, 2 px).
    pub u: f32,
}

impl Canvas {
    pub fn new(px_w: u32, px_h: u32) -> Option<Canvas> {
        Some(Canvas::on(
            Sheet::Pixels(Pixmap::new(px_w, px_h)?),
            px_w,
            px_h,
        ))
    }

    /// A canvas that writes an SVG; its sides are the pixels at 1x.
    pub fn svg(px_w: u32, px_h: u32) -> Canvas {
        Canvas::on(Sheet::Svg(Svg::default()), px_w, px_h)
    }

    fn on(sheet: Sheet, px_w: u32, px_h: u32) -> Canvas {
        let (w, h) = (px_w as f32, px_h as f32);
        Canvas {
            sheet,
            w,
            h,
            u: (h / 128.0).max(1.0),
        }
    }

    pub fn fill(&mut self, path: Option<Path>, ink: &Ink) {
        self.fill_in(path, ink, None);
    }

    pub fn fill_masked(&mut self, path: Option<Path>, ink: &Ink, clip: &Clip) {
        self.fill_in(path, ink, Some(clip));
    }

    fn fill_in(&mut self, path: Option<Path>, ink: &Ink, clip: Option<&Clip>) {
        let Some(p) = path else { return };
        match &mut self.sheet {
            Sheet::Pixels(pixmap) => pixmap.fill_path(
                &p,
                &paint(ink),
                FillRule::Winding,
                Transform::identity(),
                mask_of(clip),
            ),
            Sheet::Svg(svg) => {
                let (Ink::Solid(c, a) | Ink::Vertical { flat: (c, a), .. }) = *ink;
                svg.shape(&p, &hex(c), a, clip.is_some());
            }
        }
    }

    /// Fills `path` with a pattern of `colour` in squares or stripes three
    /// units wide, as much of it open as painted.
    pub fn hatch(&mut self, path: Option<Path>, colour: Rgb, hatch: Hatch, clip: Option<&Clip>) {
        let side = (3.0 * self.u).round() as u32;
        let Some(p) = path else { return };
        match &mut self.sheet {
            Sheet::Pixels(pixmap) => {
                let Some(tile) = tile(colour, hatch, side) else {
                    return;
                };
                let paint = Paint {
                    shader: Pattern::new(
                        tile.as_ref(),
                        SpreadMode::Repeat,
                        FilterQuality::Nearest,
                        1.0,
                        Transform::identity(),
                    ),
                    anti_alias: true,
                    ..Paint::default()
                };
                let mask = mask_of(clip);
                pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), mask);
            }
            Sheet::Svg(svg) => {
                let id = svg.pattern(colour, hatch, side);
                svg.shape(&p, &format!("url(#p{id})"), 1.0, clip.is_some());
            }
        }
    }

    /// A marker on a mark: a dot in a ring of nothing, so that it shows
    /// whatever it lies on.
    pub fn dot(&mut self, x: f32, y: f32, r: f32, colour: Rgb) {
        let ring = r + self.u;
        if let Sheet::Svg(svg) = &mut self.sheet {
            if let (Some(ring), Some(dot)) = (circle(x, y, ring), circle(x, y, r)) {
                svg.rings.push_str(&d(&ring));
                let _ = write!(
                    svg.dots,
                    r#"<path fill="{}" d="{}"/>"#,
                    hex(colour),
                    d(&dot)
                );
            }
            return;
        }
        if let (Sheet::Pixels(pixmap), Some(p)) = (&mut self.sheet, circle(x, y, ring)) {
            let clear = Paint {
                blend_mode: BlendMode::Clear,
                ..paint(&solid(colour, 1.0))
            };
            pixmap.fill_path(&p, &clear, FillRule::Winding, Transform::identity(), None);
        }
        self.fill(circle(x, y, r), &solid(colour, 1.0));
    }

    /// What is inside `path`. A chart has one.
    pub fn mask(&mut self, path: &Option<Path>) -> Option<Clip> {
        let p = path.as_ref()?;
        match &mut self.sheet {
            Sheet::Pixels(pixmap) => {
                let mut m = Mask::new(pixmap.width(), pixmap.height())?;
                m.fill_path(p, FillRule::Winding, true, Transform::identity());
                Some(Clip::Pixels(m))
            }
            Sheet::Svg(svg) => {
                let _ = write!(
                    svg.defs,
                    r#"<clipPath id="c"><path d="{}"/></clipPath>"#,
                    d(p)
                );
                Some(Clip::Svg)
            }
        }
    }

    /// Stroke `path` `width` wide; `dash` is (on, off).
    pub fn stroke(&mut self, path: Option<Path>, c: Rgb, width: f32, dash: Option<(f32, f32)>) {
        let Some(p) = path else { return };
        match &mut self.sheet {
            Sheet::Pixels(pixmap) => {
                let stroke = Stroke {
                    width,
                    line_cap: if dash.is_some() {
                        LineCap::Butt
                    } else {
                        LineCap::Round
                    },
                    line_join: LineJoin::Round,
                    dash: dash.and_then(|(on, off)| StrokeDash::new(vec![on, off], 0.0)),
                    ..Stroke::default()
                };
                let paint = paint(&solid(c, 1.0));
                pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            Sheet::Svg(svg) => {
                let ends = match dash {
                    Some((on, off)) => format!(r#"stroke-dasharray="{} {}""#, num(on), num(off)),
                    None => r#"stroke-linecap="round""#.into(),
                };
                let _ = write!(
                    svg.body,
                    r#"<path fill="none" stroke="{}" stroke-width="{}" stroke-linejoin="round" {ends} d="{}"/>"#,
                    hex(c),
                    num(width),
                    d(&p)
                );
            }
        }
    }

    /// Straight (not premultiplied) RGBA, row-major. Demultiplied in
    /// integers (rounded to nearest): exact, and most pixels are fully
    /// transparent or opaque and skip the division.
    pub fn into_rgba(self) -> Vec<u8> {
        let Sheet::Pixels(pixmap) = self.sheet else {
            return Vec::new();
        };
        let mut out = pixmap.take();
        for p in out.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// The SVG's text; empty for a canvas of pixels.
    pub fn into_svg(self) -> String {
        let Sheet::Svg(mut s) = self.sheet else {
            return String::new();
        };
        let (w, h) = (num(self.w), num(self.h));
        if !s.dots.is_empty() {
            let _ = write!(
                s.defs,
                r##"<mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{h}"><path fill="#fff" d="M0 0H{w}V{h}H0Z"/><path d="{}"/></mask>"##,
                s.rings
            );
            s.body = format!(r#"<g mask="url(#m)">{}</g>{}"#, s.body, s.dots);
        }
        if !s.defs.is_empty() {
            s.defs = format!("<defs>{}</defs>", s.defs);
        }
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{}{}</svg>"#,
            s.defs, s.body
        )
    }
}

impl Svg {
    fn shape(&mut self, p: &Path, fill: &str, alpha: f32, is_clipped: bool) {
        let _ = write!(self.body, r#"<path fill="{fill}""#);
        if alpha < 1.0 {
            let _ = write!(self.body, r#" fill-opacity="{}""#, num(alpha));
        }
        if is_clipped {
            self.body.push_str(r#" clip-path="url(#c)""#);
        }
        let _ = write!(self.body, r#" d="{}"/>"#, d(p));
    }

    /// The number of the pattern, written down at its first use.
    fn pattern(&mut self, colour: Rgb, hatch: Hatch, side: u32) -> usize {
        if let Some(i) = self.patterns.iter().position(|p| *p == (colour, hatch)) {
            return i;
        }
        let (id, all) = (self.patterns.len(), 2 * side);
        self.patterns.push((colour, hatch));
        let painted = match hatch {
            Hatch::Checker => {
                format!("M0 0h{side}v{side}h-{side}ZM{side} {side}h{side}v{side}h-{side}Z")
            }
            Hatch::Stripe => format!("M0 0h{side}v{all}h-{side}Z"),
        };
        let _ = write!(
            self.defs,
            r#"<pattern id="p{id}" patternUnits="userSpaceOnUse" width="{all}" height="{all}"><path fill="{}" d="{painted}"/></pattern>"#,
            hex(colour)
        );
        id
    }
}

/// A number of an SVG: two decimals at most, no zeros after them.
fn num(v: f32) -> String {
    // Adding 0.0 makes a -0 a 0.
    ((v * 100.0).round() / 100.0 + 0.0).to_string()
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// A path as an SVG's `d`.
fn d(p: &Path) -> String {
    let mut out = String::new();
    let xy = |p: Point| format!("{} {}", num(p.x), num(p.y));
    for s in p.segments() {
        let _ = match s {
            PathSegment::MoveTo(p) => write!(out, "M{}", xy(p)),
            PathSegment::LineTo(p) => write!(out, "L{}", xy(p)),
            PathSegment::QuadTo(a, p) => write!(out, "Q{} {}", xy(a), xy(p)),
            PathSegment::CubicTo(a, b, p) => write!(out, "C{} {} {}", xy(a), xy(b), xy(p)),
            PathSegment::Close => write!(out, "Z"),
        };
    }
    out
}

fn mask_of(clip: Option<&Clip>) -> Option<&Mask> {
    match clip? {
        Clip::Pixels(m) => Some(m),
        Clip::Svg => None,
    }
}

/// The square a hatch repeats, two sides wide.
fn tile(colour: Rgb, hatch: Hatch, side: u32) -> Option<Pixmap> {
    let mut tile = Pixmap::new(2 * side, 2 * side)?;
    let on = PremultipliedColorU8::from_rgba(colour.0, colour.1, colour.2, 255)?;
    for (i, px) in tile.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i as u32 % (2 * side) / side, i as u32 / (2 * side) / side);
        let painted = match hatch {
            Hatch::Checker => x == y,
            Hatch::Stripe => x == 0,
        };
        if painted {
            *px = on;
        }
    }
    Some(tile)
}

pub(crate) fn solid(c: Rgb, alpha: f32) -> Ink {
    Ink::Solid(c, alpha)
}

fn paint(ink: &Ink) -> Paint<'static> {
    let colour = |(c, a): (Rgb, f32)| Color::from_rgba8(c.0, c.1, c.2, alpha_u8(a));
    let shader = match *ink {
        Ink::Solid(c, a) => Shader::SolidColor(colour((c, a))),
        Ink::Vertical {
            top,
            bottom,
            y0,
            y1,
            ..
        } => LinearGradient::new(
            Point::from_xy(0.0, y0),
            Point::from_xy(0.0, y1),
            vec![
                GradientStop::new(0.0, colour(top)),
                GradientStop::new(1.0, colour(bottom)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(Shader::SolidColor(colour(top))),
    };
    Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    }
}

fn alpha_u8(a: f32) -> u8 {
    (a.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?))
}

/// A rectangle with all four corners rounded by `r` (clamped to fit).
pub(crate) fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r == 0.0 {
        return rect(x, y, w, h);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

/// A rectangle standing on `y + h` with its two top corners rounded.
pub(crate) fn rounded_top(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h).max(0.0);
    if r == 0.0 {
        return rect(x, y, w, h);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x, y + h);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h);
    pb.close();
    pb.finish()
}

pub(crate) fn circle(cx: f32, cy: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(cx, cy, r)
}

/// An open line through `points`; `close` makes it a polygon.
pub(crate) fn polyline(points: &[(f32, f32)], close: bool) -> Option<Path> {
    let (first, rest) = points.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    if close {
        pb.close();
    }
    pb.finish()
}
