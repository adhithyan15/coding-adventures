//! Module-for-module regression tests against an independent ECC200 reference.
//!
//! # Why this file exists
//!
//! Version 0.2.0 shipped symbols that no scanner could read, while every unit
//! test passed: the tests checked sizes, codewords and a border that was itself
//! wrong, but never the modules a scanner actually sees.  This file rebuilds
//! each symbol from scratch and compares all modules.
//!
//! The reference shares **no code or tables** with the crate:
//!
//! * GF(256) multiplication is done bit by bit, not with log tables;
//! * the size table is transcribed again from ISO/IEC 16022 Table 7;
//! * placement is a direct port of the program in ISO/IEC 16022 Annex F, which
//!   records *which codeword bit* lands on each module instead of painting it.
//!
//! An independent re-derivation can still share a misreading with the code it
//! checks, so the golden symbols at the bottom were also decoded by a real
//! scanner (Apple's Vision framework, `VNDetectBarcodesRequest`).

use data_matrix::{encode, DataMatrixOptions, SymbolShape};

/// `(rows, cols, region height, region width, data codewords, ECC per block, blocks)`
type Size = (usize, usize, usize, usize, usize, usize, usize);

#[rustfmt::skip]
const SQUARE: [Size; 24] = [
    (10, 10, 8, 8, 3, 5, 1),         (12, 12, 10, 10, 5, 7, 1),
    (14, 14, 12, 12, 8, 10, 1),      (16, 16, 14, 14, 12, 12, 1),
    (18, 18, 16, 16, 18, 14, 1),     (20, 20, 18, 18, 22, 18, 1),
    (22, 22, 20, 20, 30, 20, 1),     (24, 24, 22, 22, 36, 24, 1),
    (26, 26, 24, 24, 44, 28, 1),     (32, 32, 14, 14, 62, 36, 1),
    (36, 36, 16, 16, 86, 42, 1),     (40, 40, 18, 18, 114, 48, 1),
    (44, 44, 20, 20, 144, 56, 1),    (48, 48, 22, 22, 174, 68, 1),
    (52, 52, 24, 24, 204, 42, 2),    (64, 64, 14, 14, 280, 56, 2),
    (72, 72, 16, 16, 368, 36, 4),    (80, 80, 18, 18, 456, 48, 4),
    (88, 88, 20, 20, 576, 56, 4),    (96, 96, 22, 22, 696, 68, 4),
    (104, 104, 24, 24, 816, 56, 6),  (120, 120, 18, 18, 1050, 68, 6),
    (132, 132, 20, 20, 1304, 62, 8), (144, 144, 22, 22, 1558, 62, 10),
];

#[rustfmt::skip]
const RECTANGULAR: [Size; 6] = [
    (8, 18, 6, 16, 5, 7, 1),    (8, 32, 6, 14, 10, 11, 1),
    (12, 26, 10, 24, 16, 14, 1), (12, 36, 10, 16, 22, 18, 1),
    (16, 36, 14, 16, 32, 24, 1), (16, 48, 14, 22, 49, 28, 1),
];

/// Shift-and-add multiplication in GF(256) reduced by 0x12D.
fn multiply(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0;
    while b != 0 {
        if b & 1 == 1 {
            product ^= a;
        }
        let overflow = a & 0x80 != 0;
        a <<= 1;
        if overflow {
            a ^= 0x2D;
        }
        b >>= 1;
    }
    product
}

/// Remainder of `data(x) * x^n` divided by `(x + a^1)...(x + a^n)`.
fn check_symbols(data: &[u8], n: usize) -> Vec<u8> {
    // Generator polynomial, highest degree first.
    let mut generator = vec![1u8];
    let mut root = 1u8;
    for _ in 0..n {
        root = multiply(root, 2);
        generator.resize(generator.len() + 1, 0);
        for i in (1..generator.len()).rev() {
            generator[i] ^= multiply(generator[i - 1], root);
        }
    }
    // Schoolbook long division.
    let mut work = data.to_vec();
    work.resize(data.len() + n, 0);
    for i in 0..data.len() {
        let lead = work[i];
        for (j, &g) in generator.iter().enumerate() {
            work[i + j] ^= multiply(g, lead);
        }
    }
    work.split_off(data.len())
}

/// ASCII encodation for the inputs used here (no extended ASCII), with padding.
fn data_codewords(message: &[u8], capacity: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < message.len() {
        if i + 1 < message.len() && message[i].is_ascii_digit() && message[i + 1].is_ascii_digit() {
            out.push(130 + (message[i] - b'0') * 10 + (message[i + 1] - b'0'));
            i += 2;
        } else {
            out.push(message[i] + 1);
            i += 1;
        }
    }
    assert!(out.len() <= capacity);
    if out.len() < capacity {
        out.push(129);
    }
    while out.len() < capacity {
        let position = out.len() + 1;
        let pad = 129 + (149 * position) % 253 + 1;
        out.push(if pad > 254 { pad - 254 } else { pad } as u8);
    }
    out
}

/// Data codewords followed by the interleaved check symbols of every block.
fn codeword_stream(message: &[u8], size: Size) -> Vec<u8> {
    let (.., capacity, ecc, blocks) = size;
    let data = data_codewords(message, capacity);
    let mut stream = data.clone();
    stream.resize(capacity + ecc * blocks, 0);
    for block in 0..blocks {
        let own: Vec<u8> = data.iter().skip(block).step_by(blocks).copied().collect();
        // 144x144 is the one irregular size: its eight 156-codeword blocks and
        // two 155-codeword blocks leave the check symbols starting at block 8.
        let lane = if blocks == 10 {
            (block + 2) % 10
        } else {
            block
        };
        for (i, byte) in check_symbols(&own, ecc).into_iter().enumerate() {
            stream[capacity + lane + i * blocks] = byte;
        }
    }
    stream
}

/// ISO/IEC 16022 Annex F.  Each cell holds `codeword * 10 + bit` (bit 1 is the
/// most significant), or 0 / 1 for the unused light / dark fill.
struct AnnexF {
    nrow: i32,
    ncol: i32,
    array: Vec<usize>,
}

impl AnnexF {
    fn module(&mut self, mut row: i32, mut col: i32, chr: usize, bit: usize) {
        if row < 0 {
            row += self.nrow;
            col += 4 - ((self.nrow + 4) % 8);
        }
        if col < 0 {
            col += self.ncol;
            row += 4 - ((self.ncol + 4) % 8);
        }
        self.array[(row * self.ncol + col) as usize] = 10 * chr + bit;
    }

    fn shape(&mut self, cells: [(i32, i32); 8], chr: usize) {
        for (i, (row, col)) in cells.into_iter().enumerate() {
            self.module(row, col, chr, i + 1);
        }
    }

    fn free(&self, row: i32, col: i32) -> bool {
        self.array[(row * self.ncol + col) as usize] == 0
    }

    fn utah(&mut self, r: i32, c: i32, chr: usize) {
        self.shape(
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
            chr,
        );
    }

    #[rustfmt::skip]
    fn place(nrow: i32, ncol: i32) -> Vec<usize> {
        let mut p = AnnexF { nrow, ncol, array: vec![0; (nrow * ncol) as usize] };
        let (mut chr, mut row, mut col) = (1usize, 4i32, 0i32);
        let (r, c) = (nrow, ncol);
        loop {
            if row == r && col == 0 {
                p.shape([(r-1,0),(r-1,1),(r-1,2),(0,c-2),(0,c-1),(1,c-1),(2,c-1),(3,c-1)], chr);
                chr += 1;
            }
            if row == r - 2 && col == 0 && c % 4 != 0 {
                p.shape([(r-3,0),(r-2,0),(r-1,0),(0,c-4),(0,c-3),(0,c-2),(0,c-1),(1,c-1)], chr);
                chr += 1;
            }
            if row == r - 2 && col == 0 && c % 8 == 4 {
                p.shape([(r-3,0),(r-2,0),(r-1,0),(0,c-2),(0,c-1),(1,c-1),(2,c-1),(3,c-1)], chr);
                chr += 1;
            }
            if row == r + 4 && col == 2 && c % 8 == 0 {
                p.shape([(r-1,0),(r-1,c-1),(0,c-3),(0,c-2),(0,c-1),(1,c-3),(1,c-2),(1,c-1)], chr);
                chr += 1;
            }
            loop {
                if row < r && col >= 0 && p.free(row, col) {
                    p.utah(row, col, chr);
                    chr += 1;
                }
                row -= 2;
                col += 2;
                if !(row >= 0 && col < c) { break; }
            }
            row += 1;
            col += 3;
            loop {
                if row >= 0 && col < c && p.free(row, col) {
                    p.utah(row, col, chr);
                    chr += 1;
                }
                row += 2;
                col -= 2;
                if !(row < r && col >= 0) { break; }
            }
            row += 3;
            col += 1;
            if !(row < r || col < c) { break; }
        }
        if p.free(r - 1, c - 1) {
            let n = p.array.len();
            p.array[n - 1] = 1;
            p.array[n - c as usize - 2] = 1;
        }
        p.array
    }
}

/// The whole symbol: a finder/clock frame around every data region.
fn reference_symbol(message: &[u8], size: Size) -> Vec<String> {
    let (rows, cols, height, width, ..) = size;
    let stream = codeword_stream(message, size);
    let (nrow, ncol) = (rows / (height + 2) * height, cols / (width + 2) * width);
    let cells = AnnexF::place(nrow as i32, ncol as i32);
    (0..rows)
        .map(|r| {
            (0..cols)
                .map(|c| {
                    let (y, x) = (r % (height + 2), c % (width + 2));
                    let dark = if x == 0 || y == height + 1 {
                        true // solid left and bottom edges
                    } else if y == 0 {
                        x % 2 == 0 // clock along the top
                    } else if x == width + 1 {
                        y % 2 == 1 // clock down the right
                    } else {
                        let row = r / (height + 2) * height + y - 1;
                        let col = c / (width + 2) * width + x - 1;
                        match cells[row * ncol + col] {
                            0 => false,
                            1 => true,
                            v => (stream[v / 10 - 1] >> (8 - v % 10)) & 1 == 1,
                        }
                    };
                    if dark {
                        '#'
                    } else {
                        '.'
                    }
                })
                .collect()
        })
        .collect()
}

fn crate_symbol(message: &[u8], shape: SymbolShape) -> Vec<String> {
    let grid = encode(message, DataMatrixOptions { shape }).unwrap();
    grid.modules
        .iter()
        .map(|row| row.iter().map(|&m| if m { '#' } else { '.' }).collect())
        .collect()
}

/// Check every size of one shape, filled to capacity and (to exercise padding)
/// one codeword above the previous size's capacity.
fn assert_all_sizes(sizes: &[Size], shape: SymbolShape) {
    let mut previous = 0;
    let mut failed = Vec::new();
    for &size in sizes {
        let capacity = size.4;
        for length in [previous + 1, capacity] {
            let message: Vec<u8> = (0..length).map(|i| b'A' + ((i * 7) % 26) as u8).collect();
            if crate_symbol(&message, shape) != reference_symbol(&message, size) {
                failed.push(format!("{}x{} ({length} codewords)", size.0, size.1));
            }
        }
        previous = capacity;
    }
    assert!(
        failed.is_empty(),
        "symbols differ from the reference: {failed:?}"
    );
}

#[test]
fn reference_check_symbols_match_the_iso_worked_example() {
    // ISO/IEC 16022 worked example: "123456" in a 10x10 symbol.  This anchors
    // the reference itself before it is used to judge the crate.
    assert_eq!(data_codewords(b"123456", 3), [142, 164, 186]);
    assert_eq!(check_symbols(&[142, 164, 186], 5), [114, 25, 5, 88, 102]);
}

#[test]
fn every_square_size_matches_the_reference() {
    assert_all_sizes(&SQUARE, SymbolShape::Square);
}

#[test]
fn every_rectangular_size_matches_the_reference() {
    assert_all_sizes(&RECTANGULAR, SymbolShape::Rectangular);
}

// Golden symbols.  Each of these exact module patterns was read back as the
// quoted payload by Apple's Vision barcode detector, so they pin the output to
// something a real scanner accepted, not only to our reading of the standard.

#[test]
fn golden_iso_123456() {
    let expected = [
        "#.#.#.#.#.",
        "##..#.##.#",
        "##.....#..",
        "##...###.#",
        "##....#...",
        "#.....####",
        "###.##....",
        "####.##..#",
        "#..###.#..",
        "##########",
    ];
    assert_eq!(crate_symbol(b"123456", SymbolShape::Square), expected);
}

#[test]
fn golden_hello_world() {
    let expected = [
        "#.#.#.#.#.#.#.#.",
        "#.##.##.#.##...#",
        "##...##.##......",
        "###.##.#..##...#",
        "##........#####.",
        "###...#..#....##",
        "##..##.....#....",
        "###.##.#..#....#",
        "#..#.#######....",
        "#.##.#..###.##.#",
        "###.#..#...###..",
        "#.##.###....##.#",
        "#..#.###.#.###..",
        "####..#.#....#.#",
        "######.#.###..#.",
        "################",
    ];
    assert_eq!(crate_symbol(b"Hello World", SymbolShape::Square), expected);
}

#[test]
fn golden_rectangle_abcde() {
    let expected = [
        "#.#.#.#.#.#.#.#.#.",
        "#.##..#..#..#.##.#",
        "##...##.#..#.##...",
        "#.###..#..##.##.##",
        "#..###.#########..",
        "#.##..#..####...##",
        "##.###...#####.##.",
        "##################",
    ];
    assert_eq!(crate_symbol(b"abcde", SymbolShape::Rectangular), expected);
}
