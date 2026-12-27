//! The cell canvas: `cols` × `rows` character cells, each blank or one of
//! [`crate::GLYPHS`]. Heights and widths step in eighths of a cell.

use crate::spec::{Cell, Rgb};

/// A cell filled from the bottom, by eighths.
pub(crate) const RISE: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// A cell filled from the left, by eighths.
pub(crate) const RUN: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

const BLANK: Cell = Cell {
    ch: ' ',
    fg: None,
    bg: None,
};

pub(crate) struct Grid {
    pub cols: usize,
    pub rows: usize,
    cells: Vec<Cell>,
}

impl Grid {
    pub fn new(cols: u16, rows: u16) -> Grid {
        let (cols, rows) = (cols as usize, rows as usize);
        Grid {
            cols,
            rows,
            cells: vec![BLANK; cols * rows],
        }
    }

    /// The cell at column `x` of `row`, 0 on top; blank off the grid.
    pub fn at(&self, x: usize, row: usize) -> Cell {
        if x < self.cols && row < self.rows {
            self.cells[row * self.cols + x]
        } else {
            BLANK
        }
    }

    /// Replaces one cell; off the grid is a no-op. A full one gets its colour
    /// as the background too: a font whose `█` does not reach the cell's
    /// edges then leaves no seam.
    pub fn put(&mut self, x: usize, row: usize, ch: char, fg: Rgb, bg: Option<Rgb>) {
        if x < self.cols && row < self.rows {
            let bg = if ch == RISE[8] { Some(fg) } else { bg };
            self.cells[row * self.cols + x] = Cell {
                ch,
                fg: Some(fg),
                bg,
            };
        }
    }

    /// A solid column `eighths` high from the bottom.
    pub fn rise(&mut self, x: usize, eighths: usize, c: Rgb) {
        for up in 0..eighths.div_ceil(8).min(self.rows) {
            let n = (eighths - up * 8).min(8);
            self.put(x, self.rows - 1 - up, RISE[n], c, None);
        }
    }

    /// A patterned column `halves` half cells high from the bottom: `full` in
    /// the cells it fills, `half` in one it fills to the middle.
    pub fn textured(&mut self, x: usize, halves: usize, full: char, half: char, c: Rgb) {
        for up in 0..halves.div_ceil(2).min(self.rows) {
            let ch = if halves - up * 2 >= 2 { full } else { half };
            self.put(x, self.rows - 1 - up, ch, c, None);
        }
    }

    /// A `━` in the top row of a mark that fills it: in the last of its cells,
    /// so the others still show the mark, or on its colour where it has one.
    pub fn mark(&mut self, cols: std::ops::Range<usize>, c: Rgb, under: Rgb) {
        let bg = (cols.len() == 1).then_some(under);
        if let Some(x) = cols.last() {
            self.put(x, 0, '━', c, bg);
        }
    }

    /// A solid run in `row`, `eighths` long from the start of cell `from`.
    pub fn run(&mut self, row: usize, from: usize, eighths: usize, c: Rgb) {
        for i in 0..eighths.div_ceil(8) {
            self.put(from + i, row, RUN[(eighths - i * 8).min(8)], c, None);
        }
    }

    /// Row-major cells.
    pub fn into_cells(self) -> Vec<Cell> {
        self.cells
    }
}
