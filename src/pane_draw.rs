//! The pane's chart boxes, computed in Rust (#77): every box the screen that
//! is open ([`Screen`], #79) draws a chart in at a given body width, and
//! which of them its picture budget lets be pictures. These are the twins of
//! the pane's `pageJobs`, `pictureJobs` and `coachJobs` (plugin/hooks/views/) and
//! `imagePlan` (plugin/hooks/charts.ts), on top of the TUI's own sizes
//! ([`crate::ui::overview_page`], [`crate::ui::overview_view`],
//! [`crate::ui::coach_page`]), so that `cctop` can draw each chart at
//! exactly the box the pane shows it in. `tests/pane_boxes.rs` pins them and
//! a node test compares the pin with the pane's own functions; a box that
//! does not match is drawn by the pane's wasm, as before.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::coach_page::CoachPage;
use crate::overview::{Chart, ChartSpec, Overview, Palette, Raster};
use crate::ui::overview_page::page_dims;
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

/// What the pane shows: the Overview page, the charts behind one of its four,
/// or the Coach page (#88).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Page,
    Context,
    Cache,
    Cost,
    Tools,
    Coach,
}

/// The names of all but the Overview page (`query --body`, a want's `body`).
pub const BODIES: [&str; 5] = ["context", "cache", "cost", "tools", "coach"];

impl Screen {
    /// The page without a name, the detail named, `None` for any other name.
    pub fn of(body: Option<&str>) -> Option<Screen> {
        Some(match body {
            None => Screen::Page,
            Some("context") => Screen::Context,
            Some("cache") => Screen::Cache,
            Some("cost") => Screen::Cost,
            Some("tools") => Screen::Tools,
            Some("coach") => Screen::Coach,
            Some(_) => return None,
        })
    }

    /// The name [`Screen::of`] takes.
    pub fn body(self) -> Option<&'static str> {
        match self {
            Screen::Page => None,
            Screen::Context => Some(BODIES[0]),
            Screen::Cache => Some(BODIES[1]),
            Screen::Cost => Some(BODIES[2]),
            Screen::Tools => Some(BODIES[3]),
            Screen::Coach => Some(BODIES[4]),
        }
    }

    /// The verb whose answer has this screen's charts.
    pub fn verb(self) -> &'static str {
        match self {
            Screen::Coach => "coach",
            _ => "overview",
        }
    }

    /// The ids in [`Overview::charts`] this detail shows; none for the page.
    pub fn charts(self) -> &'static [&'static str] {
        match self {
            Screen::Page | Screen::Coach => &[],
            Screen::Context => &["context"],
            Screen::Cache => &["cache"],
            Screen::Cost => &["spend", "cost_per_turn"],
            Screen::Tools => &["tool_calls"],
        }
    }
}

/// Which drawing of the overview a box holds, by index (of the Coach page's
/// charts for its boxes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// A chart of [`Overview::page`].
    Page(usize),
    /// A chart of [`Overview::charts`].
    Chart(usize),
    /// ... and its one-row bar.
    Bar(usize),
}

impl Holds {
    pub fn spec(self, o: &Overview) -> &ChartSpec {
        match self {
            Holds::Page(i) => &o.page.charts[i].spec,
            Holds::Chart(i) => &o.charts[i].spec,
            Holds::Bar(i) => o.charts[i].bar.as_ref().unwrap_or(&o.charts[i].spec),
        }
    }

    pub fn drawn(self, o: &mut Overview) -> &mut Option<Drawn> {
        match self {
            Holds::Page(i) => &mut o.page.charts[i].drawn,
            Holds::Chart(i) => &mut o.charts[i].drawn,
            Holds::Bar(i) => &mut o.charts[i].bar_drawn,
        }
    }
}

/// One box the pane draws a chart (or a chart's bar) in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PaneBox {
    /// `page-<id>`, `chart-<id>`, `chart-<id>-bar` or `coach-<id>`: the pane's
    /// picture key.
    pub key: String,
    pub holds: Holds,
    pub cols: u16,
    pub rows: u16,
    /// What the picture plan charges: the widest this box gets at this width.
    pub widest: u16,
    /// Cells only, whatever the mode (the sparkline form).
    pub cells_only: bool,
}

/// The pane's picture order: the area charts first, the countdown last.
const PICTURE_ORDER: [&str; 11] = [
    "page-context",
    "page-cost",
    "page-tools",
    "page-cache",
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

/// Every box `screen` draws at `columns` body columns, in its picture order.
/// A detail has the width to itself: one column whatever the width.
pub fn boxes(o: &Overview, columns: u16, screen: Screen) -> Vec<PaneBox> {
    let sparkline = columns < SPARKLINE;
    let mut out = Vec::new();
    if screen == Screen::Page {
        for (i, c) in o.page.charts.iter().enumerate() {
            let d = page_dims(&o.page, c, columns);
            out.push(PaneBox {
                key: format!("page-{}", c.id),
                holds: Holds::Page(i),
                cols: d.cols,
                rows: d.rows,
                widest: d.cols,
                cells_only: sparkline,
            });
        }
    }
    let w = layout(columns).inner;
    let shown = |c: &&(usize, &Chart)| screen.charts().contains(&c.1.id);
    for (i, c) in o
        .charts
        .iter()
        .enumerate()
        .collect::<Vec<_>>()
        .iter()
        .filter(shown)
    {
        let (cols, rows) = if sparkline {
            (chart_size(c, w).0, 1)
        } else {
            let d = dims(c, w);
            (d.cols, d.rows)
        };
        out.push(PaneBox {
            key: format!("chart-{}", c.id),
            holds: Holds::Chart(*i),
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
            holds: Holds::Bar(*i),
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

/// The Coach page's boxes at `columns` body columns, in its picture order:
/// the hill, then the block after `/clear` where it has its place.
pub fn coach_boxes(p: &CoachPage, columns: u16) -> Vec<PaneBox> {
    use crate::ui::coach_page::{dims, has_after};
    let shown = |id: &str| id != "after" || has_after(p, columns);
    let charts = p.charts.iter().enumerate().filter(|(_, c)| shown(c.id));
    charts
        .map(|(i, c)| {
            let (cols, rows) = dims(p, c.id, columns);
            PaneBox {
                key: format!("coach-{}", c.id),
                holds: Holds::Page(i),
                cols,
                rows,
                widest: cols,
                cells_only: columns < SPARKLINE,
            }
        })
        .collect()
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

/// A chart drawn at its box: cells as the pane's Raster takes them, or a
/// PNG (base64) at `cell` pixels a cell for its Image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    pub key: String,
    pub cols: u16,
    pub rows: u16,
    /// What it was drawn in: a pane on the other background draws it again.
    #[serde(default)]
    pub palette: Palette,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
    /// The pixels a cell has in `png`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellPx>,
    /// In-between cells from the drawing before to this one (#80), the
    /// last being `cells`; only when asked.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub frames: Vec<String>,
}

/// Whether two specs draw the same shape: the kind, the series and their x
/// values, the markers' kinds. Only then do in-between frames mean motion.
fn same_shape(a: &ChartSpec, b: &ChartSpec) -> bool {
    a.kind == b.kind
        && a.x == b.x
        && a.fold == b.fold
        && a.series.len() == b.series.len()
        && a.series.iter().zip(&b.series).all(|(s, t)| {
            s.points.len() == t.points.len()
                && s.points.iter().zip(&t.points).all(|(p, q)| p.x == q.x)
        })
        && a.markers.len() == b.markers.len()
        && a.markers
            .iter()
            .zip(&b.markers)
            .all(|(m, n)| m.kind == n.kind)
}

/// `n - 1` in-between cells from `before` to `after` at `cols` × `rows`
/// (#80): every `y` and the y axis eased linearly, the rest of `after`; the
/// last step is `after` itself, which is not among them. Empty when `n < 2`
/// or the shapes differ ([`same_shape`]); `n` is at most [`MAX_FRAMES`].
pub fn frames(
    before: &ChartSpec,
    after: &ChartSpec,
    cols: u16,
    rows: u16,
    n: u8,
    palette: Palette,
) -> Vec<String> {
    let n = n.min(MAX_FRAMES);
    if n < 2 || !same_shape(before, after) {
        return Vec::new();
    }
    let ease = |a: f64, b: f64, k: u8| a + (b - a) * k as f64 / n as f64;
    (1..n)
        .map(|k| {
            let mut s = after.clone();
            s.y.from = ease(before.y.from, after.y.from, k);
            s.y.to = ease(before.y.to, after.y.to, k);
            for (series, old) in s.series.iter_mut().zip(&before.series) {
                for (p, q) in series.points.iter_mut().zip(&old.points) {
                    p.y = ease(q.y, p.y, k);
                }
            }
            Raster::of(&s, cols, rows, palette).cells
        })
        .collect()
}

/// The most in-between frames a changed chart brings (#80).
pub const MAX_FRAMES: u8 = 8;

/// What a box was last drawn from: its spec, size and, for a PNG, the cell.
struct Memo {
    spec: ChartSpec,
    cols: u16,
    rows: u16,
    png: Option<CellPx>,
    drawn: Drawn,
}

/// `spec` drawn at `cols` × `rows` in `palette`: a PNG at `png` pixels a cell (the
/// stronger compression, `encode_png_small`), else cells.
fn drawn(
    key: &str,
    spec: &ChartSpec,
    cols: u16,
    rows: u16,
    png: Option<CellPx>,
    palette: Palette,
) -> Drawn {
    let mut d = Drawn {
        key: key.to_string(),
        cols,
        rows,
        palette,
        cells: None,
        png: None,
        cell: None,
        frames: Vec::new(),
    };
    match png {
        Some(cell) => {
            let (w, h) = (cols as u32 * cell.w, rows as u32 * cell.h);
            let rgba = cctop_charts::render_rgba(spec, w, h, cctop_charts::Theme::of(palette));
            let bytes = cctop_charts::encode_png_small(&rgba, w, h);
            d.png = Some(String::from_utf8(cctop_charts::base64(&bytes)).unwrap_or_default());
            d.cell = Some(cell);
        }
        None => d.cells = Some(Raster::of(spec, cols, rows, palette).cells),
    }
    d
}

/// Draws the overview's charts at the pane's boxes for one body width (and,
/// for pictures, one cell size), keeping each drawing until its spec, box
/// or mode moves.
pub struct PaneDraw {
    columns: u16,
    cell: Option<CellPx>,
    frames: u8,
    palette: Palette,
    screen: Screen,
    memo: HashMap<String, Memo>,
    rendered: usize,
}

impl PaneDraw {
    /// For a pane `columns` wide; `cell` asks for pictures where the plan
    /// lets them be (cells otherwise); `frames` for #80's in-between frames;
    /// `palette` for the background it sits on; `screen` for what is open.
    pub fn new(
        columns: u16,
        cell: Option<CellPx>,
        frames: u8,
        palette: Palette,
        screen: Screen,
    ) -> PaneDraw {
        PaneDraw {
            columns,
            cell,
            frames,
            palette,
            screen,
            memo: HashMap::new(),
            rendered: 0,
        }
    }

    pub fn columns(&self) -> u16 {
        self.columns
    }

    pub fn cell(&self) -> Option<CellPx> {
        self.cell
    }

    /// How many in-between frames from the next change on; nothing is drawn again for it.
    pub fn set_frames(&mut self, n: u8) {
        self.frames = n;
    }

    pub fn frames(&self) -> u8 {
        self.frames
    }

    /// How many boxes the last [`PaneDraw::draw`] rendered, not reused.
    pub fn rendered(&self) -> usize {
        self.rendered
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Fills `drawn` (and `bar_drawn`) of every chart of the overview that is
    /// on the screen, at its box. A box whose spec, size and mode did not move
    /// since the last call keeps its drawing; a box that is gone is forgotten.
    pub fn draw(&mut self, o: &mut Overview) {
        let boxes = boxes(o, self.columns, self.screen);
        let specs: Vec<&ChartSpec> = boxes.iter().map(|b| b.holds.spec(o)).collect();
        let drawn = self.drawings(&boxes, &specs);
        for (b, d) in boxes.iter().zip(drawn) {
            *b.holds.drawn(o) = Some(d);
        }
    }

    /// [`PaneDraw::draw`] for the Coach page's two charts.
    pub fn draw_coach(&mut self, p: &mut CoachPage) {
        let boxes = coach_boxes(p, self.columns);
        let specs: Vec<&ChartSpec> = p.charts.iter().map(|c| &c.spec).collect();
        let drawn = self.drawings(&boxes, &specs);
        for (c, d) in p.charts.iter_mut().zip(drawn) {
            c.drawn = Some(d);
        }
    }

    /// Every box's drawing of its spec, by the picture plan of them all.
    fn drawings(&mut self, boxes: &[PaneBox], specs: &[&ChartSpec]) -> Vec<Drawn> {
        let planned = plan(boxes, self.cell);
        self.rendered = 0;
        let mut out = Vec::with_capacity(boxes.len());
        let mut memo = HashMap::with_capacity(boxes.len());
        for (b, spec) in boxes.iter().zip(specs) {
            let png = self.cell.filter(|_| planned.contains(&b.key));
            let before = self.memo.remove(&b.key);
            let mut m = match before {
                Some(m)
                    if m.png == png && m.cols == b.cols && m.rows == b.rows && m.spec == **spec =>
                {
                    m
                }
                before => {
                    self.rendered += 1;
                    let mut d = drawn(&b.key, spec, b.cols, b.rows, png, self.palette);
                    // The motion of #80: cells that moved in a box that did not.
                    if let Some(m) = before.filter(|m| {
                        png.is_none() && m.png.is_none() && m.cols == b.cols && m.rows == b.rows
                    }) {
                        d.frames = frames(&m.spec, spec, b.cols, b.rows, self.frames, self.palette);
                    }
                    Memo {
                        spec: (*spec).clone(),
                        cols: b.cols,
                        rows: b.rows,
                        png,
                        drawn: d,
                    }
                }
            };
            out.push(m.drawn.clone());
            // The frames lead to this drawing once: a resend has nothing to move from.
            m.drawn.frames.clear();
            memo.insert(b.key.clone(), m);
        }
        self.memo = memo;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::{build_with, Options, Point};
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
                page_slots: None,
                chain_usd: None,
                fallback_cells: false,
                palette: Palette::Dark,
            },
        )
    }

    const CELL: CellPx = CellPx { w: 16, h: 32 };

    const SCREENS: [Screen; 5] = [
        Screen::Page,
        Screen::Context,
        Screen::Cache,
        Screen::Cost,
        Screen::Tools,
    ];

    #[test]
    fn a_screen_has_the_name_it_is_asked_by() {
        for s in SCREENS.into_iter().chain([Screen::Coach]) {
            assert_eq!(Screen::of(s.body()), Some(s));
        }
        assert_eq!(Screen::of(Some("page")), None);
        assert!(BODIES.iter().all(|b| Screen::of(Some(b)).is_some()));
    }

    #[test]
    fn boxes_of_the_page_are_the_tui_dims() {
        for w in [59u16, 62, 80, 99, 105, 122, 140, 190, 340] {
            let o = crate::ui::overview_page::build_page(&fixture("fixtures/session-t.jsonl"), w);
            let b = boxes(&o, w, Screen::Page);
            assert_eq!(b.len(), 4, "{w}");
            for (i, c) in o.page.charts.iter().enumerate() {
                let own = b.iter().find(|x| x.holds == Holds::Page(i)).unwrap();
                let d = page_dims(&o.page, c, w);
                assert_eq!((own.cols, own.rows), (d.cols, d.rows), "{} at {w}", c.id);
                assert_eq!(own.cells_only, w < 60);
            }
            // Every picture fits, up to the widest a pane gets.
            if (60..=190).contains(&w) {
                let keys = ["page-context", "page-cost", "page-tools", "page-cache"];
                assert_eq!(plan(&b, Some(CELL)), keys, "{w}");
            }
        }
    }

    /// #88: the coach's charts at the TUI's sizes, both of them pictures.
    #[test]
    fn boxes_of_the_coach_are_the_tui_dims() {
        use crate::coach_page::tests_support::{fresh, page_of, quiet};
        use crate::ui::coach_page::dims;
        for w in [40u16, 59, 62, 80, 99, 105, 122, 140, 190, 340] {
            for (s, ids) in [(fresh(), &["cost", "after"][..]), (quiet(), &["cost"])] {
                let mut p = page_of(&s, w);
                let b = coach_boxes(&p, w);
                let ids = if w < 42 { &ids[..1] } else { ids };
                let keys: Vec<String> = ids.iter().map(|id| format!("coach-{id}")).collect();
                assert_eq!(
                    b.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
                    keys,
                    "{w}"
                );
                for (b, id) in b.iter().zip(ids) {
                    assert_eq!((b.cols, b.rows), dims(&p, id, w), "{id} at {w}");
                    assert_eq!(b.cells_only, w < 60);
                }
                if (60..=190).contains(&w) {
                    assert_eq!(plan(&b, Some(CELL)), keys, "{w}");
                }
                let mut d = PaneDraw::new(w, None, 0, Palette::Dark, Screen::Coach);
                d.draw_coach(&mut p);
                assert_eq!(d.rendered(), b.len());
                for (c, b) in p.charts.iter().zip(&b) {
                    let cells = Raster::of(&c.spec, b.cols, b.rows, Palette::Dark).cells;
                    let drawn = c.drawn.as_ref().unwrap();
                    assert_eq!((&drawn.key, drawn.cells.as_ref()), (&b.key, Some(&cells)));
                }
                d.draw_coach(&mut p);
                assert_eq!(d.rendered(), 0, "nothing moved");
            }
        }
    }

    #[test]
    fn a_details_boxes_have_the_width_to_themselves() {
        let o = overview_at(122);
        let w = layout(122).inner;
        for (i, c) in o.charts.iter().enumerate() {
            let screen = SCREENS.into_iter().find(|s| s.charts().contains(&c.id));
            let b = boxes(&o, 122, screen.unwrap());
            let d = dims(c, w);
            let own = b.iter().find(|x| x.holds == Holds::Chart(i)).unwrap();
            assert_eq!((own.cols, own.rows), (d.cols, d.rows), "{}", c.id);
            let bar = b.iter().find(|x| x.holds == Holds::Bar(i));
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
    fn only_the_open_screen_is_drawn() {
        for screen in SCREENS {
            let mut o = overview_at(122);
            PaneDraw::new(122, None, 0, Palette::Dark, screen).draw(&mut o);
            let page = o.page.charts.iter().filter(|c| c.drawn.is_some()).count();
            assert_eq!(page, if screen == Screen::Page { 4 } else { 0 });
            for c in &o.charts {
                let shown = screen.charts().contains(&c.id);
                assert_eq!(c.drawn.is_some(), shown, "{screen:?} {}", c.id);
                assert_eq!(c.bar_drawn.is_some(), shown && c.bar.is_some(), "{}", c.id);
            }
        }
    }

    #[test]
    fn below_sixty_columns_every_box_is_one_row_of_cells() {
        let o = overview_at(59);
        for screen in SCREENS {
            let b = boxes(&o, 59, screen);
            assert!(!b.is_empty());
            assert!(b.iter().all(|x| x.rows == 1 && x.cells_only), "{b:?}");
            assert!(plan(&b, Some(CELL)).is_empty());
        }
    }

    #[test]
    fn boxes_come_in_picture_order() {
        for screen in SCREENS {
            let b = boxes(&overview_at(122), 122, screen);
            let ranks: Vec<usize> = b.iter().map(|b| rank(&b.key)).collect();
            assert!(ranks.windows(2).all(|w| w[0] < w[1]), "{b:?}");
            assert!(ranks.iter().all(|r| *r < PICTURE_ORDER.len()), "{b:?}");
        }
    }

    #[test]
    fn drawn_cells_are_render_cells_at_the_box() {
        for screen in SCREENS {
            let mut o = overview_at(122);
            PaneDraw::new(122, None, 0, Palette::Dark, screen).draw(&mut o);
            for x in &boxes(&o, 122, screen) {
                let want = Raster::of(x.holds.spec(&o), x.cols, x.rows, Palette::Dark).cells;
                let drawn = x.holds.drawn(&mut o).as_ref();
                let drawn = drawn.unwrap_or_else(|| panic!("{} not drawn", x.key));
                assert_eq!(
                    (drawn.key.as_str(), drawn.cols, drawn.rows),
                    (x.key.as_str(), x.cols, x.rows)
                );
                assert_eq!(drawn.cells.as_deref(), Some(want.as_str()), "{}", x.key);
                assert!(drawn.png.is_none() && drawn.cell.is_none() && drawn.frames.is_empty());
            }
        }
    }

    #[test]
    fn an_unchanged_box_is_not_drawn_again() {
        let base = overview_at(122);
        let n = boxes(&base, 122, Screen::Page).len();
        let mut d = PaneDraw::new(122, None, 0, Palette::Dark, Screen::Page);
        let mut o = base.clone();
        d.draw(&mut o);
        assert_eq!(d.rendered(), n);
        let mut o = base.clone();
        d.draw(&mut o);
        assert_eq!(d.rendered(), 0);
        assert!(
            o.page.charts.iter().all(|c| c.drawn.is_some()),
            "reused, still filled"
        );
        let mut o = base.clone();
        let p = &mut o.page.charts[0].spec.series[0].points;
        let last = p.len() - 1;
        p[last].y += 1.0;
        d.draw(&mut o);
        assert_eq!(d.rendered(), 1);
    }

    /// #78: a pane on a light background gets the light cells and pictures.
    #[test]
    fn a_light_palette_draws_light_cells_and_pictures() {
        let light = Palette::Light;
        let mut o = overview_at(140);
        PaneDraw::new(140, Some(CELL), 0, light, Screen::Context).draw(&mut o);
        let b = boxes(&o, 140, Screen::Context);
        let planned = plan(&b, Some(CELL));
        assert!(!planned.is_empty() && planned.len() <= b.len());
        for x in &b {
            let drawn = x.holds.drawn(&mut o).clone().unwrap();
            assert_eq!(drawn.palette, light, "{}", x.key);
            let spec = x.holds.spec(&o);
            if let Some(png) = &drawn.png {
                let (w, h) = (x.cols as u32 * CELL.w, x.rows as u32 * CELL.h);
                let rgba = cctop_charts::render_rgba(spec, w, h, &cctop_charts::Theme::LIGHT);
                let want = cctop_charts::encode_png_small(&rgba, w, h);
                assert!(unbase64(png) == want, "{}", x.key);
            }
        }
        PaneDraw::new(140, None, 0, light, Screen::Context).draw(&mut o);
        for x in &b {
            let drawn = x.holds.drawn(&mut o).clone().unwrap();
            let cells = drawn.cells.as_deref();
            let of = |p| Raster::of(x.holds.spec(&o), x.cols, x.rows, p).cells;
            assert_eq!(cells, Some(of(light).as_str()), "{}", x.key);
            assert_ne!(of(light), of(Palette::Dark), "{}", x.key);
        }
    }

    /// The bytes of standard base64 (the crate encodes, the test decodes).
    fn unbase64(text: &str) -> Vec<u8> {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let (mut n, mut bits) = (0u32, 0);
        for c in text.bytes().filter(|c| *c != b'=') {
            n = (n << 6) | A.iter().position(|a| *a == c).unwrap() as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((n >> bits) as u8);
            }
        }
        out
    }

    #[test]
    fn a_planned_box_is_a_small_png_at_the_cell() {
        let mut o = overview_at(140);
        let mut d = PaneDraw::new(140, Some(CELL), 0, Palette::Dark, Screen::Page);
        d.draw(&mut o);
        let b = boxes(&o, 140, Screen::Page);
        let planned = plan(&b, Some(CELL));
        assert!(!planned.is_empty());
        for x in &b {
            let drawn = x.holds.drawn(&mut o).clone().unwrap();
            if planned.contains(&x.key) {
                let png = unbase64(drawn.png.as_deref().unwrap());
                assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{}", x.key);
                let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
                let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
                assert_eq!(
                    (w, h),
                    (x.cols as u32 * 16, x.rows as u32 * 32),
                    "{}",
                    x.key
                );
                assert_eq!(drawn.cell, Some(CELL));
                assert!(drawn.cells.is_none());
                assert!(png.len() as u64 <= png_bound(x.cols.max(x.widest), x.rows, CELL));
            } else {
                assert!(drawn.cells.is_some() && drawn.png.is_none(), "{}", x.key);
            }
        }
    }

    #[test]
    fn without_a_draw_the_answer_has_no_drawn() {
        let s = fixture("fixtures/session-b.jsonl");
        let text = crate::query::overview(&s, 50).to_string();
        assert!(!text.contains("\"drawn\""), "drawn in the plain answer");
        assert!(
            !text.contains("\"bar_drawn\""),
            "bar_drawn in the plain answer"
        );
    }

    /// Fixture B's context chart, and the same with every `y` doubled and the axis widened.
    fn moved_context() -> (ChartSpec, ChartSpec) {
        let o = overview_at(122);
        let before = o.charts[0].spec.clone();
        let mut after = before.clone();
        for s in &mut after.series {
            for p in &mut s.points {
                p.y *= 2.0;
            }
        }
        after.y.to *= 2.0;
        (before, after)
    }

    #[test]
    fn frames_ease_y_from_old_to_new() {
        let (before, after) = moved_context();
        let f = frames(&before, &after, 98, 8, 4, Palette::Dark);
        assert_eq!(f.len(), 3);
        for (k, cells) in f.iter().enumerate() {
            let k = k + 1;
            let mut s = after.clone();
            s.y.to = before.y.to + (after.y.to - before.y.to) * k as f64 / 4.0;
            s.y.from = before.y.from + (after.y.from - before.y.from) * k as f64 / 4.0;
            for (series, old) in s.series.iter_mut().zip(&before.series) {
                for (p, q) in series.points.iter_mut().zip(&old.points) {
                    p.y = q.y + (p.y - q.y) * k as f64 / 4.0;
                }
            }
            assert_eq!(
                *cells,
                Raster::of(&s, 98, 8, Palette::Dark).cells,
                "frame {k}"
            );
            assert_ne!(
                *cells,
                Raster::of(&after, 98, 8, Palette::Dark).cells,
                "frame {k} is the end"
            );
            assert_ne!(
                *cells,
                Raster::of(&before, 98, 8, Palette::Dark).cells,
                "frame {k} is the start"
            );
        }
    }

    #[test]
    fn no_frames_when_the_shape_changed() {
        let (before, mut after) = moved_context();
        let last = after.series[0].points.last().unwrap().clone();
        after.series[0].points.push(Point {
            x: last.x + 1.0,
            ..last
        });
        assert!(
            frames(&before, &after, 98, 8, 4, Palette::Dark).is_empty(),
            "a turn added"
        );
        let (before, mut after) = moved_context();
        after.kind = crate::overview::Kind::Bars;
        assert!(
            frames(&before, &after, 98, 8, 4, Palette::Dark).is_empty(),
            "another kind"
        );
        let (before, after) = moved_context();
        assert!(
            frames(&before, &after, 98, 8, 1, Palette::Dark).is_empty(),
            "one step is the end"
        );
    }

    #[test]
    fn frames_are_at_most_eight() {
        let (before, after) = moved_context();
        assert_eq!(frames(&before, &after, 98, 8, 20, Palette::Dark).len(), 7);
    }

    #[test]
    fn no_frames_unless_asked() {
        let base = overview_at(122);
        let mut moved = base.clone();
        let p = &mut moved.page.charts[0].spec.series[0].points;
        let last = p.len() - 1;
        p[last].y *= 2.0;
        for (asked, want) in [(0u8, 0usize), (4, 3)] {
            let mut d = PaneDraw::new(122, None, asked, Palette::Dark, Screen::Page);
            d.draw(&mut base.clone());
            let mut o = moved.clone();
            d.draw(&mut o);
            let context = o.page.charts[0].drawn.as_ref().unwrap();
            assert_eq!(context.frames.len(), want, "frames {asked}");
            let text = serde_json::to_string(context).unwrap();
            assert_eq!(text.contains("\"frames\""), want > 0, "{asked}");
            assert!(
                o.page.charts[1].drawn.as_ref().unwrap().frames.is_empty(),
                "unchanged: none"
            );
        }
    }

    /// The page's context chart drawn from `o`, and how many boxes were rendered.
    fn context_of(d: &mut PaneDraw, o: &Overview) -> (Drawn, usize) {
        let mut o = o.clone();
        d.draw(&mut o);
        (o.page.charts[0].drawn.clone().unwrap(), d.rendered())
    }

    /// A page, and the same with the last turn's context doubled.
    fn moved_page() -> (Overview, Overview) {
        let base = overview_at(122);
        let mut moved = base.clone();
        let p = &mut moved.page.charts[0].spec.series[0].points;
        let last = p.len() - 1;
        p[last].y *= 2.0;
        (base, moved)
    }

    #[test]
    fn frames_are_handed_out_once() {
        let (a, b) = moved_page();
        let mut d = PaneDraw::new(122, None, 5, Palette::Dark, Screen::Page);
        context_of(&mut d, &a);
        let (first, _) = context_of(&mut d, &b);
        assert_eq!(first.frames.len(), 4);
        let (again, rendered) = context_of(&mut d, &b);
        assert_eq!(rendered, 0, "the drawing is kept");
        assert_eq!(again.cells, first.cells);
        assert!(again.frames.is_empty(), "an old motion would play again");
    }

    #[test]
    fn another_number_of_frames_keeps_the_drawing() {
        let (a, b) = moved_page();
        let mut d = PaneDraw::new(122, None, 0, Palette::Dark, Screen::Page);
        context_of(&mut d, &a);
        d.set_frames(5);
        assert_eq!(context_of(&mut d, &a).1, 0);
        assert_eq!(context_of(&mut d, &b).0.frames.len(), 4);
    }

    #[test]
    fn png_bound_is_the_panes() {
        assert_eq!(png_bound(98, 8, CELL), 402_810);
        assert_eq!(png_bound(30, 1, CellPx { w: 12, h: 32 }), 12_668);
    }

    fn synthetic(key: &str, cols: u16, rows: u16) -> PaneBox {
        PaneBox {
            key: key.into(),
            holds: Holds::Chart(0),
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
