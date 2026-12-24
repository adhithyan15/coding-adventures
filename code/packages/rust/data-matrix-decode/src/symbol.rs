//! # From a module grid to data codewords
//!
//! A Data Matrix symbol is read in four steps, each undoing one step of
//! printing it:
//!
//! ```text
//!   modules --drop frames--> mapping matrix --Annex F--> codewords
//!   codewords --de-interleave--> blocks --Reed-Solomon--> data codewords
//! ```
//!
//! ## The frame
//!
//! Every data region is surrounded by one module of fixed pattern. That is
//! how a reader finds the symbol and counts its modules:
//!
//! ```text
//!   # . # . # .     top:    clock, dark at even columns
//!   # ? ? ? ? #     right:  clock, dark at odd rows
//!   # ? ? ? ? .     left:   solid
//!   # ? ? ? ? #     bottom: solid
//!   # ? ? ? ? .
//!   # # # # # #
//! ```

use alloc::vec;
use alloc::vec::Vec;
use gf256::Field;
use reed_solomon::correct_in_field;

/// One row of ISO/IEC 16022 Table 7.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Size {
    pub rows: usize,
    pub cols: usize,
    /// Data modules per region, without the frame.
    pub region_rows: usize,
    pub region_cols: usize,
    pub data: usize,
    /// Check codewords per Reed-Solomon block.
    pub check: usize,
    pub blocks: usize,
}

const fn size(
    rows: usize,
    cols: usize,
    region_rows: usize,
    region_cols: usize,
    data: usize,
    check: usize,
    blocks: usize,
) -> Size {
    Size {
        rows,
        cols,
        region_rows,
        region_cols,
        data,
        check,
        blocks,
    }
}

/// The 24 square and 6 rectangular ECC200 sizes.
pub(crate) const SIZES: [Size; 30] = [
    size(10, 10, 8, 8, 3, 5, 1),
    size(12, 12, 10, 10, 5, 7, 1),
    size(14, 14, 12, 12, 8, 10, 1),
    size(16, 16, 14, 14, 12, 12, 1),
    size(18, 18, 16, 16, 18, 14, 1),
    size(20, 20, 18, 18, 22, 18, 1),
    size(22, 22, 20, 20, 30, 20, 1),
    size(24, 24, 22, 22, 36, 24, 1),
    size(26, 26, 24, 24, 44, 28, 1),
    size(32, 32, 14, 14, 62, 36, 1),
    size(36, 36, 16, 16, 86, 42, 1),
    size(40, 40, 18, 18, 114, 48, 1),
    size(44, 44, 20, 20, 144, 56, 1),
    size(48, 48, 22, 22, 174, 68, 1),
    size(52, 52, 24, 24, 204, 42, 2),
    size(64, 64, 14, 14, 280, 56, 2),
    size(72, 72, 16, 16, 368, 36, 4),
    size(80, 80, 18, 18, 456, 48, 4),
    size(88, 88, 20, 20, 576, 56, 4),
    size(96, 96, 22, 22, 696, 68, 4),
    size(104, 104, 24, 24, 816, 56, 6),
    size(120, 120, 18, 18, 1050, 68, 6),
    size(132, 132, 20, 20, 1304, 62, 8),
    size(144, 144, 22, 22, 1558, 62, 10),
    size(8, 18, 6, 16, 5, 7, 1),
    size(8, 32, 6, 14, 10, 11, 1),
    size(12, 26, 10, 24, 16, 14, 1),
    size(12, 36, 10, 16, 22, 18, 1),
    size(16, 36, 14, 16, 32, 24, 1),
    size(16, 48, 14, 22, 49, 28, 1),
];

pub(crate) fn find_size(rows: usize, cols: usize) -> Option<&'static Size> {
    SIZES.iter().find(|s| s.rows == rows && s.cols == cols)
}

impl Size {
    /// The fixed value of module `(row, col)`, or `None` for a data module.
    pub(crate) fn frame(&self, row: usize, col: usize) -> Option<bool> {
        let (height, width) = (self.region_rows + 2, self.region_cols + 2);
        let (y, x) = (row % height, col % width);
        if x == 0 || y == height - 1 {
            Some(true)
        } else if y == 0 {
            Some(col.is_multiple_of(2))
        } else if x == width - 1 {
            Some(row % 2 == 1)
        } else {
            None
        }
    }

    /// Every frame module with its expected value.
    pub(crate) fn frame_modules(&self) -> Vec<(usize, usize, bool)> {
        (0..self.rows)
            .flat_map(|r| (0..self.cols).map(move |c| (r, c)))
            .filter_map(|(r, c)| self.frame(r, c).map(|dark| (r, c, dark)))
            .collect()
    }

    fn mapping(&self) -> (usize, usize) {
        (
            self.rows / (self.region_rows + 2) * self.region_rows,
            self.cols / (self.region_cols + 2) * self.region_cols,
        )
    }

    pub(crate) fn total_codewords(&self) -> usize {
        self.data + self.blocks * self.check
    }
}

/// Marks a mapping-matrix cell that no codeword uses.
const UNUSED: u16 = u16::MAX;

/// The placement program of ISO/IEC 16022 Annex F, run backwards in effect:
/// it records which codeword bit lives in each cell instead of writing one.
struct Placement {
    rows: i32,
    cols: i32,
    /// `codeword * 8 + bit`, bit 0 being the most significant.
    cells: Vec<u16>,
}

impl Placement {
    fn at(&self, row: i32, col: i32) -> Option<usize> {
        (row >= 0 && row < self.rows && col >= 0 && col < self.cols)
            .then(|| (row * self.cols + col) as usize)
    }

    fn free(&self, row: i32, col: i32) -> bool {
        self.at(row, col).is_some_and(|i| self.cells[i] == UNUSED)
    }

    /// Put the eight bits of codeword `n` at `positions`, wrapping any that
    /// stick out of the top or left edge back in on the other side.
    fn shape(&mut self, n: usize, positions: [(i32, i32); 8]) {
        for (bit, (mut row, mut col)) in positions.into_iter().enumerate() {
            if row < 0 {
                row += self.rows;
                col += 4 - ((self.rows + 4) % 8);
            }
            if col < 0 {
                col += self.cols;
                row += 4 - ((self.cols + 4) % 8);
            }
            if self.free(row, col) {
                let index = (row * self.cols + col) as usize;
                self.cells[index] = (n * 8 + bit) as u16;
            }
        }
    }

    /// The normal L-shaped "Utah" arrangement whose last bit is at `(r, c)`.
    fn utah(&mut self, n: usize, r: i32, c: i32) {
        self.shape(
            n,
            [
                (r - 2, c - 2),
                (r - 2, c - 1),
                (r - 1, c - 2),
                (r - 1, c - 1),
                (r - 1, c),
                (r, c - 2),
                (r, c - 1),
                (r, c),
            ],
        );
    }

    fn run(rows: usize, cols: usize) -> Vec<u16> {
        let (r, c) = (rows as i32, cols as i32);
        let mut p = Placement {
            rows: r,
            cols: c,
            cells: vec![UNUSED; rows * cols],
        };
        // Codewords the matrix has room for; the loop is bounded by it.
        let total = rows * cols / 8;
        let (mut n, mut row, mut col) = (0usize, 4i32, 0i32);
        while n < total {
            // The four corner shapes.
            #[rustfmt::skip]
            let corners = [
                (row == r && col == 0,
                 [(r-1,0),(r-1,1),(r-1,2),(0,c-2),(0,c-1),(1,c-1),(2,c-1),(3,c-1)]),
                (row == r - 2 && col == 0 && c % 4 != 0,
                 [(r-3,0),(r-2,0),(r-1,0),(0,c-4),(0,c-3),(0,c-2),(0,c-1),(1,c-1)]),
                (row == r - 2 && col == 0 && c % 8 == 4,
                 [(r-3,0),(r-2,0),(r-1,0),(0,c-2),(0,c-1),(1,c-1),(2,c-1),(3,c-1)]),
                (row == r + 4 && col == 2 && c % 8 == 0,
                 [(r-1,0),(r-1,c-1),(0,c-3),(0,c-2),(0,c-1),(1,c-3),(1,c-2),(1,c-1)]),
            ];
            for (applies, positions) in corners {
                if applies && n < total {
                    p.shape(n, positions);
                    n += 1;
                }
            }
            // Sweep up and to the right, then down and to the left.
            loop {
                if n < total && row < r && col >= 0 && p.free(row, col) {
                    p.utah(n, row, col);
                    n += 1;
                }
                row -= 2;
                col += 2;
                if row < 0 || col >= c {
                    break;
                }
            }
            row += 1;
            col += 3;
            loop {
                if n < total && row >= 0 && col < c && p.free(row, col) {
                    p.utah(n, row, col);
                    n += 1;
                }
                row += 2;
                col -= 2;
                if row >= r || col < 0 {
                    break;
                }
            }
            row += 3;
            col += 1;
            if row >= r && col >= c {
                break;
            }
        }
        p.cells
    }
}

/// Read the interleaved codeword stream out of a correctly oriented symbol.
pub(crate) fn read_codewords(size: &Size, module: &dyn Fn(usize, usize) -> bool) -> Vec<u8> {
    let (rows, cols) = size.mapping();
    let cells = Placement::run(rows, cols);
    let mut codewords = vec![0u8; size.total_codewords()];
    for (index, &cell) in cells.iter().enumerate() {
        if cell == UNUSED {
            continue;
        }
        let (r, c) = (index / cols, index % cols);
        // Put the region frames back to get the position in the symbol.
        let row = r + 2 * (r / size.region_rows) + 1;
        let col = c + 2 * (c / size.region_cols) + 1;
        let (n, bit) = (usize::from(cell / 8), cell % 8);
        if module(row, col) {
            if let Some(codeword) = codewords.get_mut(n) {
                *codeword |= 0x80 >> bit;
            }
        }
    }
    codewords
}

/// De-interleave, correct every block, and return the data codewords in
/// message order with the number of codewords changed. `None` if any block is
/// beyond repair: there is no partial message.
pub(crate) fn correct(size: &Size, stream: &[u8]) -> Option<(Vec<u8>, u32)> {
    let field = Field::new(0x12D);
    let blocks = size.blocks;
    let mut data = vec![0u8; size.data];
    let mut errors = 0u32;
    for block in 0..blocks {
        let mut word: Vec<u8> = stream[..size.data]
            .iter()
            .skip(block)
            .step_by(blocks)
            .copied()
            .collect();
        let data_len = word.len();
        // 144x144 is the one irregular size: its check area starts at block 8.
        let slot = if blocks == 10 {
            (block + 10 - 8) % 10
        } else {
            block
        };
        word.extend((0..size.check).map(|i| stream[size.data + i * blocks + slot]));
        let changed = correct_in_field(&mut word, size.check, 1, &field).ok()?;
        errors += changed as u32;
        for (i, &value) in word[..data_len].iter().enumerate() {
            data[block + i * blocks] = value;
        }
    }
    Some((data, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_is_consistent() {
        for size in &SIZES {
            let (rows, cols) = size.mapping();
            assert_eq!(rows * cols / 8, size.total_codewords(), "{size:?}");
            assert_eq!(size.rows % (size.region_rows + 2), 0);
            assert_eq!(size.cols % (size.region_cols + 2), 0);
            assert!(size.data.div_ceil(size.blocks) + size.check <= 255);
        }
    }

    #[test]
    fn placement_uses_every_bit_of_every_codeword_exactly_once() {
        for size in &SIZES {
            let (rows, cols) = size.mapping();
            let mut used: Vec<u16> = Placement::run(rows, cols)
                .into_iter()
                .filter(|&c| c != UNUSED)
                .collect();
            used.sort_unstable();
            let expected: Vec<u16> = (0..size.total_codewords() * 8).map(|i| i as u16).collect();
            assert_eq!(used, expected, "{size:?}");
        }
    }
}
