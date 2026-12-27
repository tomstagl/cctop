//! cctop's chart renderer: one [`ChartSpec`] drawn either as
//! terminal cells ([`render_cells`], for the TUI and the pane's Raster) or
//! as an antialiased picture ([`render_rgba`] then [`encode_png_limited`], for the
//! pane's Image). Both come from the same code and the same spec, so the
//! two versions of a chart cannot disagree about what it shows.
//!
//! No text is ever drawn: every label field of a spec (`name`, `unit`) is
//! ignored here. Labels are terminal text the surface places beside the
//! chart, on whole cells.

mod canvas;
pub mod colour;
mod grid;
mod kinds;
mod palette;
mod raster;
mod spec;
mod theme;
// The exports are wasm32 only; the drawing behind them is tested on the host too.
#[cfg(any(target_arch = "wasm32", test))]
mod wasm;
pub use raster::{base64, encode_cells};

pub use palette::PALETTE_MAX;
pub use spec::{
    Axis, Cell, ChartSpec, Forecast, Kind, Marker, Point, Rgb, Role, Series, Threshold,
};
pub use theme::{Palette, Theme, STEPS};

/// Every character a chart's cells use: half, quadrant and eighth blocks and
/// two box drawing lines and the bullet, which every target terminal has glyphs for. No
/// braille, sextants, octants or shades: some terminals lack or restyle them.
pub const GLYPHS: &str = " ▀▄█▌▐▖▗▚▁▂▃▅▆▇▏▎▍▋▊▉━┃•";

/// The largest picture [`render_rgba`] draws, in pixels (16 MiB of RGBA).
pub const MAX_PIXELS: u64 = 4 << 20;

/// The chart as `cols` × `rows` cells, row-major, drawn in eighths of
/// a cell with [`GLYPHS`] only ([`Cell`] says which means what). Every mark
/// has a shape of its own, so a chart reads without colour. Every colour is
/// one of `theme`'s, all 12-bit; what nothing paints is `None`, the
/// terminal's default. A spec with a non-finite number draws an empty chart.
pub fn render_cells(spec: &ChartSpec, cols: u16, rows: u16, theme: &Theme) -> Vec<Cell> {
    let mut g = grid::Grid::new(cols, rows);
    if spec.is_finite() && cols > 0 && rows > 0 {
        kinds::cells(spec, &mut g, theme);
    }
    g.into_cells()
}

/// The chart as a `px_w` × `px_h` picture: straight (not premultiplied)
/// RGBA, row-major, antialiased, on a transparent background. Empty when
/// either side is 0 or the picture is over [`MAX_PIXELS`]; a spec with a
/// non-finite number draws an empty (transparent) picture.
pub fn render_rgba(spec: &ChartSpec, px_w: u32, px_h: u32, theme: &Theme) -> Vec<u8> {
    if px_w as u64 * px_h as u64 > MAX_PIXELS {
        return Vec::new();
    }
    let Some(mut cv) = canvas::Canvas::new(px_w, px_h) else {
        return Vec::new();
    };
    if spec.is_finite() {
        kinds::picture(spec, &mut cv, theme);
    }
    cv.into_rgba()
}

/// The most characters an SVG may have: what Claude Code's `Svg` takes.
pub const SVG_MAX: usize = 131_072;

/// The chart as the text of an SVG (#82), `px_w` × `px_h` at 1×: the shapes
/// of [`render_rgba`] on a transparent background, without gradients. Empty
/// when a side is 0 or the text is over [`SVG_MAX`]; a spec with a non-finite
/// number gives an SVG with nothing in it.
pub fn render_svg(spec: &ChartSpec, px_w: u32, px_h: u32, theme: &Theme) -> String {
    if px_w == 0 || px_h == 0 {
        return String::new();
    }
    let mut cv = canvas::Canvas::svg(px_w, px_h);
    if spec.is_finite() {
        kinds::picture(spec, &mut cv, theme);
    }
    let svg = cv.into_svg();
    match svg.len() <= SVG_MAX {
        true => svg,
        false => String::new(),
    }
}

/// `rgba` (straight RGBA, `w` × `h`) as a PNG file, pixel for pixel: one
/// byte a pixel and a palette when it has at most [`PALETTE_MAX`] colours,
/// four bytes a pixel otherwise. Empty when the buffer's length is not
/// `w * h * 4` or a side is 0.
pub fn encode_png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    encode(rgba, w, h, false, FAST)
}

/// [`encode_png`], always one byte a pixel, so that the file is at most a
/// quarter of the RGBA and a palette whatever is drawn: in a picture with
/// more than [`PALETTE_MAX`] colours the rarest become the nearest of the
/// others.
pub fn encode_png_limited(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    encode(rgba, w, h, true, FAST)
}

/// [`encode_png_limited`] with a stronger deflate level, for the native
/// engine (`cctop serve`, #77), never the wasm, which runs without a JIT.
/// The same pixels; on fixture B's planned pictures at 140 columns 12.6 KB
/// instead of 557 KB, the slowest chart 4.2 ms instead of 2.6 ms (release
/// build). Of `Balanced` and `High`, each without and with adaptive filters,
/// `Balanced` without filters was both the smallest and the fastest.
///
/// Pixels that do not compress come out larger at that level than stored as
/// they are, which is what the fast level does with them: then the fast one
/// is taken, so the pane's `pngBound` holds for both.
pub fn encode_png_small(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let small = encode(rgba, w, h, true, SMALL);
    // One byte a pixel and one a line: more than that did not compress.
    let raw = h as usize * (w as usize + 1);
    if small.len() > raw {
        let fast = encode(rgba, w, h, true, FAST);
        if fast.len() < small.len() {
            return fast;
        }
    }
    small
}

/// How the wasm and the pictures of [`encode_png`] compress: fast, without
/// filters (plugin code runs without a JIT).
const FAST: (png::Compression, png::Filter) = (png::Compression::Fast, png::Filter::NoFilter);
/// How [`encode_png_small`] compresses.
const SMALL: (png::Compression, png::Filter) = (png::Compression::Balanced, png::Filter::NoFilter);

fn encode(
    rgba: &[u8],
    w: u32,
    h: u32,
    limit: bool,
    how: (png::Compression, png::Filter),
) -> Vec<u8> {
    if w == 0 || h == 0 || rgba.len() as u64 != w as u64 * h as u64 * 4 {
        return Vec::new();
    }
    let mut picture = palette::Indexed::new(rgba);
    if limit {
        picture.limit();
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(how.0);
    enc.set_filter(how.1);
    let pixels: Vec<u8>;
    let data = if picture.fits_palette() {
        let colours = picture.colours.iter().map(|c| c.to_le_bytes());
        enc.set_color(png::ColorType::Indexed);
        enc.set_palette(
            colours
                .clone()
                .flat_map(|[r, g, b, _]| [r, g, b])
                .collect::<Vec<u8>>(),
        );
        enc.set_trns(colours.map(|[_, _, _, a]| a).collect::<Vec<u8>>());
        pixels = picture.pixels.iter().map(|&i| i as u8).collect();
        &pixels[..]
    } else {
        enc.set_color(png::ColorType::Rgba);
        rgba
    };
    let written = enc
        .write_header()
        .and_then(|mut wr| wr.write_image_data(data).and_then(|_| wr.finish()));
    if written.is_err() {
        return Vec::new();
    }
    out
}
