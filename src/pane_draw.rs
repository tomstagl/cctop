//! The pane's chart boxes, computed in Rust (#77): every box the pane's
//! overview draws a chart in at a given body width, and which of them its
//! picture budget lets be pictures. These are the twins of the pane's
//! `pictureJobs` (plugin/hooks/views/overview-charts.tsx) and `imagePlan`
//! (plugin/hooks/charts.ts), on top of the TUI's own sizes
//! ([`crate::ui::overview_view`]), so that `cctop` can draw each chart at
//! exactly the box the pane shows it in. `tests/pane_boxes.rs` pins them and
//! a node test compares the pin with the pane's own functions; a box that
//! does not match is drawn by the pane's wasm, as before.

use serde::{Deserialize, Serialize};

use crate::overview::{Chart, Overview};
use crate::ui::overview_view::{chart_size, countdown_width, dims, layout, COUNTDOWN, GUTTER};

/// Below this many body columns every chart is one row of cells (the pane's `SPARKLINE`).
pub const SPARKLINE: u16 = 60;
/// The widest and tallest an `Image` may be, in cells.
pub const IMAGE_MAX_CELLS: u16 = 255;
/// The most `Image` source Claude Code takes in one tree, in decoded bytes.
pub const IMAGE_SOURCE_LIMIT: u64 = 2 * 1024 * 1024;
/// Kept free below the limit.
pub const IMAGE_RESERVE: u64 = 64 * 1024;
/// Everything a PNG carries beside its pixels: signature, IHDR, IDAT and
/// IEND framing (57), the zlib header and checksum (6), and a full palette
/// with its alphas (12 + 768, 12 + 256).
const PNG_FRAMING: u64 = 57 + 6 + 780 + 268;
/// The widest a Raster may be.
const MAX_COLS: usize = 512;

/// The pixels a PNG gives one cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellPx {
    pub w: u32,
    pub h: u32,
}

/// One box the pane draws a chart (or a chart's bar) in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PaneBox {
    /// `chart-<id>` or `chart-<id>-bar`: the pane's picture key.
    pub key: String,
    /// The chart's index in [`Overview::charts`].
    pub chart: usize,
    /// The chart's bar, not its spec.
    pub bar: bool,
    pub cols: u16,
    pub rows: u16,
    /// What the picture plan charges: the widest this box gets at this width.
    pub widest: u16,
    /// Cells only, whatever the mode (the sparkline form).
    pub cells_only: bool,
}

/// The pane's picture order: the area charts first, the countdown last.
const PICTURE_ORDER: [&str; 7] = [
    "chart-context",
    "chart-spend",
    "chart-context-bar",
    "chart-cache",
    "chart-tool_calls",
    "chart-cost_per_turn",
    "chart-cache-bar",
];

fn rank(key: &str) -> usize {
    PICTURE_ORDER
        .iter()
        .position(|k| *k == key)
        .unwrap_or(PICTURE_ORDER.len())
}

/// The most cells `c` gets in a section `w` wide whatever its y axis says
/// (the pane's `widestCols`): the cache has no label column, the heat map's
/// names change only with its tools.
fn widest_cols(c: &Chart, w: usize, cols: u16) -> u16 {
    if c.id == "cache" || c.id == "tool_calls" {
        return cols;
    }
    chart_size(c, w.saturating_sub(GUTTER)).0
}

/// Every box the pane draws at `columns` body columns, in its picture order.
pub fn boxes(o: &Overview, columns: u16) -> Vec<PaneBox> {
    let l = layout(columns);
    let sparkline = columns < SPARKLINE;
    let mut out = Vec::new();
    for (i, c) in o.charts.iter().enumerate() {
        let w = l.section_width(c.id);
        let (cols, rows) = if sparkline {
            (chart_size(c, w).0, 1)
        } else {
            let d = dims(c, w);
            (d.cols, d.rows)
        };
        out.push(PaneBox {
            key: format!("chart-{}", c.id),
            chart: i,
            bar: false,
            cols,
            rows,
            widest: widest_cols(c, w, cols),
            cells_only: sparkline,
        });
        if c.bar.is_none() {
            continue;
        }
        let bar = |cols: usize, widest: usize| PaneBox {
            key: format!("chart-{}-bar", c.id),
            chart: i,
            bar: true,
            cols: cols as u16,
            rows: 1,
            widest: widest as u16,
            cells_only: sparkline,
        };
        if c.id == "context" {
            let cols = w.clamp(1, MAX_COLS);
            out.push(bar(cols, cols));
        } else if let ("cache", Some(note)) = (c.id, c.note.as_deref()) {
            out.push(bar(countdown_width(note, w), COUNTDOWN));
        }
    }
    // Stable, as the pane's sort.
    out.sort_by_key(|b| rank(&b.key));
    out
}

/// The most bytes a PNG of `cols` × `rows` cells can take at `cell`,
/// whatever is drawn in it (the pane's `pngBound`): one byte a pixel and one
/// before each line, stored in blocks of 65535 (5 bytes each) when
/// compressing does not make it smaller, and the framing.
pub fn png_bound(cols: u16, rows: u16, cell: CellPx) -> u64 {
    let raw = rows as u64 * cell.h as u64 * (cols as u64 * cell.w as u64 + 1);
    raw + raw.div_ceil(65535) * 5 + PNG_FRAMING
}

fn widest(b: &PaneBox) -> u16 {
    b.cols.max(b.widest)
}

fn fits_image(b: &PaneBox) -> bool {
    !b.cells_only && widest(b) <= IMAGE_MAX_CELLS && b.rows <= IMAGE_MAX_CELLS
}

/// The keys drawn as pictures (the pane's `imagePlan`): the boxes in order,
/// each charged the most its box can take, skipping one that no longer fits
/// what is left. Empty for `None` (cells).
pub fn plan(boxes: &[PaneBox], cell: Option<CellPx>) -> Vec<String> {
    let Some(cell) = cell else {
        return Vec::new();
    };
    let mut left = IMAGE_SOURCE_LIMIT - IMAGE_RESERVE;
    let mut out = Vec::new();
    for b in boxes.iter().filter(|b| fits_image(b)) {
        let bytes = png_bound(widest(b), b.rows, cell);
        if bytes > left {
            continue;
        }
        left -= bytes;
        out.push(b.key.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::{build_with, Options};
    use crate::ui::overview_view::max_turns;
    use crate::ui::State;

    fn fixture(name: &str) -> State {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        crate::load::state_from(&path, crate::ui::state::SessionInfo::from_fixture(&path))
    }

    fn overview_at(columns: u16) -> Overview {
        build_with(
            &fixture("fixtures/session-b.jsonl"),
            &Options {
                max_turns: max_turns(columns),
                chain_usd: None,
                fallback_cells: false,
            },
        )
    }

    const CELL: CellPx = CellPx { w: 16, h: 32 };

    #[test]
    fn boxes_are_the_tui_dims_in_the_two_column_form() {
        let o = overview_at(122);
        let l = layout(122);
        let b = boxes(&o, 122);
        for (i, c) in o.charts.iter().enumerate() {
            let w = l.section_width(c.id);
            let d = dims(c, w);
            let own = b.iter().find(|x| x.chart == i && !x.bar).unwrap();
            assert_eq!((own.cols, own.rows), (d.cols, d.rows), "{}", c.id);
            assert!(!own.cells_only);
            let bar = b.iter().find(|x| x.chart == i && x.bar);
            match (c.id, &c.bar, c.note.as_deref()) {
                ("context", Some(_), _) => {
                    let bar = bar.unwrap();
                    assert_eq!((bar.cols, bar.rows), (w.clamp(1, 512) as u16, 1));
                }
                ("cache", Some(_), Some(note)) => {
                    let bar = bar.unwrap();
                    assert_eq!((bar.cols, bar.rows), (countdown_width(note, w) as u16, 1));
                    assert_eq!(bar.widest, 30);
                }
                _ => assert!(bar.is_none(), "{}", c.id),
            }
        }
    }

    #[test]
    fn below_sixty_columns_every_box_is_one_row_of_cells() {
        let o = overview_at(59);
        let b = boxes(&o, 59);
        assert!(!b.is_empty());
        assert!(b.iter().all(|x| x.rows == 1 && x.cells_only), "{b:?}");
        assert!(plan(&b, Some(CELL)).is_empty());
    }

    #[test]
    fn boxes_come_in_picture_order() {
        let keys: Vec<String> = boxes(&overview_at(122), 122)
            .into_iter()
            .map(|b| b.key)
            .collect();
        let mut at = 0;
        for k in &keys {
            let i = PICTURE_ORDER[at..]
                .iter()
                .position(|o| o == k)
                .unwrap_or_else(|| panic!("{k} out of order in {keys:?}"));
            at += i + 1;
        }
        assert!(keys.len() >= 5, "{keys:?}");
    }

    #[test]
    fn png_bound_is_the_panes() {
        assert_eq!(png_bound(98, 8, CELL), 402_810);
        assert_eq!(png_bound(30, 1, CellPx { w: 12, h: 32 }), 12_668);
    }

    fn synthetic(key: &str, cols: u16, rows: u16) -> PaneBox {
        PaneBox {
            key: key.into(),
            chart: 0,
            bar: false,
            cols,
            rows,
            widest: cols,
            cells_only: false,
        }
    }

    #[test]
    fn the_plan_skips_what_no_longer_fits_and_keeps_order() {
        // 250 × 8 at 16 × 32: about 1 MB each; two fit the 1.94 MiB budget only with room for the small one.
        let b = vec![
            synthetic("a", 250, 8),
            synthetic("b", 250, 8),
            synthetic("c", 30, 1),
            synthetic("wide", 100, 1),
        ];
        let big = png_bound(250, 8, CELL);
        assert!(big * 2 > IMAGE_SOURCE_LIMIT - IMAGE_RESERVE);
        assert_eq!(plan(&b, Some(CELL)), ["a", "c", "wide"]);
        assert!(plan(&b, None).is_empty());
        let mut over = synthetic("over", 100, 1);
        over.widest = 256;
        let mut cells = synthetic("cells", 10, 1);
        cells.cells_only = true;
        assert!(plan(&[over, cells], Some(CELL)).is_empty());
    }
}
