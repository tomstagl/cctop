//! The WebAssembly surface: what `plugin/hooks/charts.wasm` exports, for the
//! pane's `$.wasm.compile`. No imports, no wasm-bindgen: plain `extern "C"`
//! functions over linear memory.
//!
//! - `alloc(len) -> ptr` and `free(ptr, len)` hand the caller buffers (the
//!   spec goes in through one; a result comes out through [`render`]).
//! - `render(kind, spec_ptr, spec_len, cols, rows, scale, mode) -> ptr`
//!   draws the spec JSON (`kind` is the [`Kind`] index, overriding the
//!   spec's own) and returns `[u32 LE len][bytes]`; free it with
//!   `free(ptr, 4 + len)`. `mode` 0 is a PNG of `cols*8*scale` ×
//!   `rows*16*scale` pixels on a dark background, `mode` 2 the same on a
//!   light one; `mode` 1 (dark) and 3 (light) is the cells as the Raster element's
//!   `cells` prop: standard padded base64 (ASCII) of little-endian u32
//!   triplets `[code point, fg, bg]`, a colour `0x00RRGGBB` or `0x01000000`
//!   for the terminal's default. `mode` 4 (dark) and 5 (light) is the text of
//!   an SVG (#82). Anything that fails (bad JSON, a size over
//!   the limits) returns `len` 0.
//! - `render_cell_px(kind, spec_ptr, spec_len, cols, rows, cell_w, cell_h,
//!   mode) -> ptr` is `render` with the cell's pixels given (1 to 64 each),
//!   so a PNG is `cols*cell_w` × `rows*cell_h`: the pane draws pictures in
//!   the proportion of the terminal's cells. `render` is it at
//!   `8*scale` × `16*scale`.

use crate::{
    encode_cells, encode_png_limited, render_cells, render_rgba, render_svg, ChartSpec, Kind, Theme,
};

/// The kinds by index, in the order of [`Kind`]'s variants.
const KINDS: [Kind; 9] = [
    Kind::AreaForecast,
    Kind::CumulativeForecast,
    Kind::Bars,
    Kind::Pills,
    Kind::Heat,
    Kind::StackedBar,
    Kind::Progress,
    Kind::TurnArea,
    Kind::Hill,
];

#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::leak(vec![0u8; len].into_boxed_slice()).as_mut_ptr()
}

/// # Safety
/// `ptr` and `len` are exactly what `alloc(len)` (or `render`'s `4 + len`)
/// returned, freed once.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub unsafe extern "C" fn free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

/// # Safety
/// `spec_ptr..spec_ptr + spec_len` is readable memory (from `alloc`).
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub unsafe extern "C" fn render(
    kind: u32,
    spec_ptr: *const u8,
    spec_len: usize,
    cols: u32,
    rows: u32,
    scale: u32,
    mode: u32,
) -> *mut u8 {
    let json = std::slice::from_raw_parts(spec_ptr, spec_len);
    framed(draw(kind, json, cols, rows, scale, mode))
}

/// # Safety
/// `spec_ptr..spec_ptr + spec_len` is readable memory (from `alloc`).
#[cfg(target_arch = "wasm32")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn render_cell_px(
    kind: u32,
    spec_ptr: *const u8,
    spec_len: usize,
    cols: u32,
    rows: u32,
    cell_w: u32,
    cell_h: u32,
    mode: u32,
) -> *mut u8 {
    let json = std::slice::from_raw_parts(spec_ptr, spec_len);
    framed(draw_px(kind, json, cols, rows, cell_w, cell_h, mode))
}

/// `[u32 LE len][bytes]`, leaked for the caller to `free(ptr, 4 + len)`; `len` 0 for nothing.
#[cfg(target_arch = "wasm32")]
fn framed(bytes: Option<Vec<u8>>) -> *mut u8 {
    let bytes = bytes.unwrap_or_default();
    let mut out = Vec::with_capacity(4 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&bytes);
    Box::leak(out.into_boxed_slice()).as_mut_ptr()
}

/// The largest cell side `render_cell_px` takes, in pixels.
const CELL_PX_MAX: u32 = 64;

fn draw(kind: u32, json: &[u8], cols: u32, rows: u32, scale: u32, mode: u32) -> Option<Vec<u8>> {
    if mode == 1 || mode == 3 {
        // Cells know no pixels: the scale is not read.
        return draw_px(kind, json, cols, rows, 8, 16, mode);
    }
    draw_px(
        kind,
        json,
        cols,
        rows,
        8u32.checked_mul(scale)?,
        16u32.checked_mul(scale)?,
        mode,
    )
}

fn draw_px(
    kind: u32,
    json: &[u8],
    cols: u32,
    rows: u32,
    cell_w: u32,
    cell_h: u32,
    mode: u32,
) -> Option<Vec<u8>> {
    let mut spec: ChartSpec = serde_json::from_slice(json).ok()?;
    spec.kind = *KINDS.get(kind as usize)?;
    // The Raster's own bounds: 1..=512 columns, 1..=256 rows.
    let (c, r) = (u16::try_from(cols).ok()?, u16::try_from(rows).ok()?);
    if c == 0 || r == 0 || c > 512 || r > 256 {
        return None;
    }
    let theme = match mode {
        0 | 1 | 4 => &Theme::DARK,
        2 | 3 | 5 => &Theme::LIGHT,
        _ => return None,
    };
    match mode {
        0 | 2 | 4 | 5 => {
            if !(1..=CELL_PX_MAX).contains(&cell_w) || !(1..=CELL_PX_MAX).contains(&cell_h) {
                return None;
            }
            let (w, h) = (cols * cell_w, rows * cell_h);
            if mode >= 4 {
                let svg = render_svg(&spec, w, h, theme);
                return (!svg.is_empty()).then(|| svg.into_bytes());
            }
            let rgba = render_rgba(&spec, w, h, theme);
            // Limited, so the pane knows the most a picture can take before
            // it draws one (`pngBound` in plugin/hooks/charts.ts).
            let png = encode_png_limited(&rgba, w, h);
            (!png.is_empty()).then_some(png)
        }
        _ => Some(encode_cells(&render_cells(&spec, c, r, theme))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `bars` spec of the POC fixture, as JSON.
    fn bars_json() -> Vec<u8> {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/poc.json")).unwrap();
        let f = all
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["spec"]["kind"] == "bars")
            .unwrap();
        serde_json::to_vec(&f["spec"]).unwrap()
    }

    const KIND_BARS: u32 = 2;

    fn ihdr(png: &[u8]) -> (u32, u32) {
        let be = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        (be(16), be(20))
    }

    #[test]
    fn render_cell_px_is_cols_times_cell_wide() {
        let png = draw_px(KIND_BARS, &bars_json(), 10, 3, 14, 32, 0).unwrap();
        assert_eq!(ihdr(&png), (140, 96));
    }

    #[test]
    fn render_is_render_cell_px_at_eight_by_sixteen_times_scale() {
        let json = bars_json();
        let by_scale = draw(KIND_BARS, &json, 10, 3, 2, 0).unwrap();
        assert_eq!(
            by_scale,
            draw_px(KIND_BARS, &json, 10, 3, 16, 32, 0).unwrap()
        );
        assert_eq!(ihdr(&by_scale), (160, 96));
    }

    #[test]
    fn modes_2_and_3_are_the_light_picture_and_cells() {
        let json = bars_json();
        let mut spec: ChartSpec = serde_json::from_slice(&json).unwrap();
        spec.kind = Kind::Bars;
        for (mode, theme) in [(1, &Theme::DARK), (3, &Theme::LIGHT)] {
            let want = encode_cells(&render_cells(&spec, 10, 3, theme));
            assert_eq!(draw(KIND_BARS, &json, 10, 3, 1, mode), Some(want), "{mode}");
        }
        let light = draw(KIND_BARS, &json, 10, 3, 1, 2).unwrap();
        assert_eq!(ihdr(&light), (80, 48));
        assert_ne!(Some(light), draw(KIND_BARS, &json, 10, 3, 1, 0));
        assert_eq!(draw(KIND_BARS, &json, 10, 3, 1, 6), None);
    }

    #[test]
    fn modes_4_and_5_are_the_svg() {
        let mut spec: ChartSpec = serde_json::from_slice(&bars_json()).unwrap();
        spec.kind = Kind::Bars;
        for (mode, theme) in [(4, &Theme::DARK), (5, &Theme::LIGHT)] {
            let want = render_svg(&spec, 160, 96, theme).into_bytes();
            assert_eq!(draw(KIND_BARS, &bars_json(), 10, 3, 2, mode), Some(want));
        }
    }

    #[test]
    fn render_cell_px_refuses_a_zero_or_huge_cell() {
        let json = bars_json();
        for (w, h) in [(0, 32), (16, 0), (65, 32), (16, 65)] {
            assert_eq!(draw_px(KIND_BARS, &json, 10, 3, w, h, 0), None, "{w} x {h}");
        }
        assert!(draw_px(KIND_BARS, &json, 10, 3, 64, 64, 0).is_some());
    }
}
