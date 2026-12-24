//! Test scaffolding: a software "printer and camera", and a second writer of
//! symbols for the modes the repository encoder does not produce.
//!
//! A print is described as ideal dark modules placed on the picture by a
//! projective transform. Each pixel samples that ideal picture at nine points,
//! so rotation, scale, tilt and dot growth come out as grey levels. Camera
//! faults are applied afterwards. Everything is seeded.
#![allow(dead_code)]

use coding_adventures_test_bootstrap::prng::SplitMix64;
use data_matrix::{DataMatrixOptions, SymbolShape};
use data_matrix_decode::{decode_image, Decoded, GrayImage, Options};

/// A module grid without quiet zone.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub rows: usize,
    pub cols: usize,
    pub modules: Vec<bool>,
}

impl Grid {
    pub fn at(&self, r: usize, c: usize) -> bool {
        self.modules[r * self.cols + c]
    }

    pub fn flip(&mut self, r: usize, c: usize) {
        self.modules[r * self.cols + c] ^= true;
    }

    /// The same symbol turned a quarter circle clockwise.
    pub fn turned(&self) -> Self {
        let mut modules = vec![false; self.modules.len()];
        for r in 0..self.rows {
            for c in 0..self.cols {
                modules[c * self.rows + (self.rows - 1 - r)] = self.at(r, c);
            }
        }
        Self {
            rows: self.cols,
            cols: self.rows,
            modules,
        }
    }

    pub fn mirrored(&self) -> Self {
        let mut out = self.clone();
        for r in 0..self.rows {
            for c in 0..self.cols {
                out.modules[r * self.cols + c] = self.at(r, self.cols - 1 - c);
            }
        }
        out
    }
}

/// The repository encoder.
pub fn encode(data: &[u8], shape: SymbolShape) -> Grid {
    let g = data_matrix::encode(data, DataMatrixOptions { shape }).expect("fits");
    Grid {
        rows: g.rows as usize,
        cols: g.cols as usize,
        modules: g.modules.concat(),
    }
}

/// ECC200 Table 7: rows, cols, data codewords, check per block, blocks,
/// data region height and width.
#[rustfmt::skip]
pub const TABLE: [(usize, usize, usize, usize, usize, usize, usize); 30] = [
    (10,10,3,5,1,8,8), (12,12,5,7,1,10,10), (14,14,8,10,1,12,12), (16,16,12,12,1,14,14),
    (18,18,18,14,1,16,16), (20,20,22,18,1,18,18), (22,22,30,20,1,20,20), (24,24,36,24,1,22,22),
    (26,26,44,28,1,24,24), (32,32,62,36,1,14,14), (36,36,86,42,1,16,16), (40,40,114,48,1,18,18),
    (44,44,144,56,1,20,20), (48,48,174,68,1,22,22), (52,52,204,42,2,24,24), (64,64,280,56,2,14,14),
    (72,72,368,36,4,16,16), (80,80,456,48,4,18,18), (88,88,576,56,4,20,20), (96,96,696,68,4,22,22),
    (104,104,816,56,6,24,24), (120,120,1050,68,6,18,18), (132,132,1304,62,8,20,20),
    (144,144,1558,62,10,22,22),
    (8,18,5,7,1,6,16), (8,32,10,11,1,6,14), (12,26,16,14,1,10,24), (12,36,22,18,1,10,16),
    (16,36,32,24,1,14,16), (16,48,49,28,1,14,22),
];

pub fn shape_of(rows: usize, cols: usize) -> SymbolShape {
    if rows == cols {
        SymbolShape::Square
    } else {
        SymbolShape::Rectangular
    }
}

/// Printable non-digits, one codeword each, filling `len` codewords.
pub fn text_of(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = SplitMix64::new(seed);
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz -./:#";
    (0..len)
        .map(|_| alphabet[rng.bounded(alphabet.len() as u64) as usize])
        .collect()
}

// ── A second symbol writer, from the standard ───────────────────────────────

/// Multiply in GF(256)/0x12D, bit by bit.
fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        let high = a & 0x80 != 0;
        a <<= 1;
        if high {
            a ^= 0x2D;
        }
        b >>= 1;
    }
    out
}

fn check_symbols(data: &[u8], n: usize) -> Vec<u8> {
    let mut generator = vec![1u8];
    let mut root = 1u8;
    for _ in 0..n {
        root = mul(root, 2);
        let mut next = generator.clone();
        next.push(0);
        for (j, &c) in generator.iter().enumerate() {
            next[j + 1] ^= mul(c, root);
        }
        generator = next;
    }
    let mut rem = vec![0u8; n];
    for &byte in data {
        let feedback = byte ^ rem[0];
        rem.rotate_left(1);
        rem[n - 1] = 0;
        for (r, &c) in rem.iter_mut().zip(&generator[1..]) {
            *r ^= mul(c, feedback);
        }
    }
    rem
}

/// Pad data codewords the way the standard says.
pub fn pad(words: &[u8], capacity: usize) -> Vec<u8> {
    let mut out = words.to_vec();
    if out.len() < capacity {
        out.push(129);
    }
    while out.len() < capacity {
        let p = out.len() + 1;
        let v = 129 + (149 * p) % 253 + 1;
        out.push(if v > 254 { v - 254 } else { v } as u8);
    }
    out
}

/// The Annex F program as printed in the standard: cell -> 10*chr + bit.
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

    #[rustfmt::skip]
    fn place(nrow: i32, ncol: i32) -> Vec<usize> {
        let mut p = AnnexF { nrow, ncol, array: vec![0; (nrow * ncol) as usize] };
        let (mut chr, mut row, mut col) = (1usize, 4i32, 0i32);
        let (r, c) = (nrow, ncol);
        let utah = |p: &mut AnnexF, row: i32, col: i32, chr: usize| p.shape(
            [(row-2,col-2),(row-2,col-1),(row-1,col-2),(row-1,col-1),(row-1,col),(row,col-2),(row,col-1),(row,col)], chr);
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
                    utah(&mut p, row, col, chr);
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
                    utah(&mut p, row, col, chr);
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
        if p.array[(r * c - 1) as usize] == 0 {
            p.array[(r * c - 1) as usize] = 1;
            p.array[((r - 1) * c - 2) as usize] = 1;
        }
        p.array
    }
}

/// Module `(r, c)` of the mapping matrix holds `10 * codeword + bit`, both
/// from 1; 0 or 1 is a fixed module.
pub fn placement(rows: usize, cols: usize) -> Vec<usize> {
    AnnexF::place(rows as i32, cols as i32)
}

/// A symbol carrying exactly these data codewords (padded to the size).
pub fn symbol_from_words(rows: usize, cols: usize, words: &[u8]) -> Grid {
    let &(.., data, check, blocks, rh, rw) = TABLE
        .iter()
        .find(|t| t.0 == rows && t.1 == cols)
        .expect("a real size");
    assert!(words.len() <= data, "too many codewords for {rows}x{cols}");
    let words = pad(words, data);
    let mut stream = words.clone();
    stream.resize(data + blocks * check, 0);
    for b in 0..blocks {
        let block: Vec<u8> = words.iter().skip(b).step_by(blocks).copied().collect();
        let slot = if blocks == 10 { (b + 2) % 10 } else { b };
        for (i, v) in check_symbols(&block, check).into_iter().enumerate() {
            stream[data + i * blocks + slot] = v;
        }
    }
    let (mr, mc) = (rows / (rh + 2) * rh, cols / (rw + 2) * rw);
    let array = AnnexF::place(mr as i32, mc as i32);
    let mut grid = Grid {
        rows,
        cols,
        modules: vec![false; rows * cols],
    };
    for r in 0..rows {
        for c in 0..cols {
            let (y, x) = (r % (rh + 2), c % (rw + 2));
            grid.modules[r * cols + c] = if x == 0 || y == rh + 1 {
                true
            } else if y == 0 {
                c % 2 == 0
            } else if x == rw + 1 {
                r % 2 == 1
            } else {
                let cell = array[(r / (rh + 2) * rh + y - 1) * mc + c / (rw + 2) * rw + x - 1];
                if cell < 10 {
                    cell == 1
                } else {
                    stream[cell / 10 - 1] & (0x80 >> (cell % 10 - 1)) != 0
                }
            };
        }
    }
    grid
}

// ── Printer ─────────────────────────────────────────────────────────────────

/// How to put a symbol on the page.
#[derive(Clone, Copy, Debug)]
pub struct Print {
    /// Pixels per module.
    pub module: f64,
    /// Blank modules around the symbol, before rotation.
    pub quiet: f64,
    /// Degrees clockwise.
    pub angle: f64,
    /// Horizontal shear: x gains `skew * y`.
    pub skew: f64,
    /// Keystone: the far (top) edge shrinks by this fraction.
    pub tilt: f64,
    /// Ink spread in modules; negative erodes.
    pub growth: f64,
}

impl Default for Print {
    fn default() -> Self {
        Self {
            module: 6.0,
            quiet: 3.0,
            angle: 0.0,
            skew: 0.0,
            tilt: 0.0,
            growth: 0.0,
        }
    }
}

/// A grey picture.
#[derive(Clone, Debug)]
pub struct Picture {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

type Matrix = [[f64; 3]; 3];

/// The projective map taking `from[i]` to `to[i]`, by solving the eight
/// linear equations.
fn solve(from: [(f64, f64); 4], to: [(f64, f64); 4]) -> Matrix {
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let ((x, y), (u, v)) = (from[i], to[i]);
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for col in 0..8 {
        let pivot = (col..8)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        a.swap(col, pivot);
        for row in 0..8 {
            if row != col {
                let f = a[row][col] / a[col][col];
                for k in col..9 {
                    a[row][k] -= f * a[col][k];
                }
            }
        }
    }
    let h: Vec<f64> = (0..8).map(|i| a[i][8] / a[i][i]).collect();
    [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]]
}

fn apply(m: &Matrix, x: f64, y: f64) -> (f64, f64) {
    let w = m[2][0] * x + m[2][1] * y + m[2][2];
    (
        (m[0][0] * x + m[0][1] * y + m[0][2]) / w,
        (m[1][0] * x + m[1][1] * y + m[1][2]) / w,
    )
}

/// Where the symbol's four module corners land, and the picture size.
pub fn layout(rows: usize, cols: usize, print: Print) -> ([(f64, f64); 4], usize, usize) {
    let (q, w, h) = (print.quiet, cols as f64, rows as f64);
    let (sin, cos) = print.angle.to_radians().sin_cos();
    let place = |u: f64, v: f64| {
        let (mut x, y) = ((u - w / 2.0) * print.module, (v - h / 2.0) * print.module);
        // The top edge is farther from the camera.
        x *= 1.0 - print.tilt * (1.0 - v / h).clamp(-1.0, 2.0);
        x += print.skew * y;
        (x * cos - y * sin, x * sin + y * cos)
    };
    let page = [
        place(-q, -q),
        place(w + q, -q),
        place(w + q, h + q),
        place(-q, h + q),
    ];
    let min = |f: fn(&(f64, f64)) -> f64| page.iter().map(f).fold(f64::MAX, f64::min);
    let max = |f: fn(&(f64, f64)) -> f64| page.iter().map(f).fold(f64::MIN, f64::max);
    let (x0, y0) = (min(|p| p.0) - 2.0, min(|p| p.1) - 2.0);
    let corners =
        [place(0.0, 0.0), place(w, 0.0), place(w, h), place(0.0, h)].map(|(x, y)| (x - x0, y - y0));
    (
        corners,
        (max(|p| p.0) - x0 + 2.0).ceil() as usize,
        (max(|p| p.1) - y0 + 2.0).ceil() as usize,
    )
}

pub fn print(grid: &Grid, how: Print) -> Picture {
    let (corners, width, height) = layout(grid.rows, grid.cols, how);
    let (w, h) = (grid.cols as f64, grid.rows as f64);
    let inverse = solve(corners, [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    let ideal =
        |u: f64, v: f64| u >= 0.0 && v >= 0.0 && u < w && v < h && grid.at(v as usize, u as usize);
    let g = how.growth;
    let inked = |u: f64, v: f64| {
        if g >= 0.0 {
            [(-g, -g), (g, -g), (-g, g), (g, g), (0.0, 0.0)]
                .iter()
                .any(|&(du, dv)| ideal(u + du, v + dv))
        } else {
            [(-g, -g), (g, -g), (-g, g), (g, g)]
                .iter()
                .all(|&(du, dv)| ideal(u + du, v + dv))
        }
    };
    let mut data = vec![255u8; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut ink = 0u32;
            for sy in 0..3 {
                for sx in 0..3 {
                    let (u, v) = apply(
                        &inverse,
                        x as f64 + (sx as f64 + 0.5) / 3.0,
                        y as f64 + (sy as f64 + 0.5) / 3.0,
                    );
                    ink += u32::from(inked(u, v));
                }
            }
            data[y * width + x] = (255 - ink * 255 / 9) as u8;
        }
    }
    Picture {
        data,
        width,
        height,
    }
}

// ── Camera ──────────────────────────────────────────────────────────────────

impl Picture {
    pub fn blank(width: usize, height: usize, level: u8) -> Self {
        Self {
            data: vec![level; width * height],
            width,
            height,
        }
    }

    pub fn image(&self) -> GrayImage<'_> {
        GrayImage {
            data: &self.data,
            width: self.width,
            height: self.height,
            stride: self.width,
        }
    }

    pub fn decode(&self) -> Vec<Decoded> {
        decode_image(self.image(), &Options::default()).expect("valid picture")
    }

    fn map(&self, f: impl Fn(usize, usize) -> u8) -> Self {
        let mut out = self.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                out.data[y * self.width + x] = f(x, y);
            }
        }
        out
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    /// `passes` of a 3x3 binomial filter, roughly a Gaussian blur.
    pub fn blur(&self, passes: usize) -> Self {
        let mut out = self.clone();
        for _ in 0..passes {
            let source = out.clone();
            out = source.map(|x, y| {
                let mut sum = 0;
                for (dy, wy) in [(-1isize, 1u32), (0, 2), (1, 1)] {
                    for (dx, wx) in [(-1isize, 1u32), (0, 2), (1, 1)] {
                        let px = (x as isize + dx).clamp(0, source.width as isize - 1);
                        let py = (y as isize + dy).clamp(0, source.height as isize - 1);
                        sum += wx * wy * u32::from(source.at(px as usize, py as usize));
                    }
                }
                ((sum + 8) / 16) as u8
            });
        }
        out
    }

    /// Approximately Gaussian additive noise.
    pub fn noise(&self, sigma: f64, seed: u64) -> Self {
        let mut rng = SplitMix64::new(seed);
        let mut out = self.clone();
        for pixel in &mut out.data {
            let sum: u64 = (0..12).map(|_| rng.bounded(1001)).sum();
            let normal = sum as f64 / 1000.0 - 6.0;
            *pixel = (f64::from(*pixel) + normal * sigma).clamp(0.0, 255.0) as u8;
        }
        out
    }

    pub fn contrast(&self, black: u8, white: u8) -> Self {
        let span = f64::from(white) - f64::from(black);
        self.map(|x, y| (f64::from(black) + f64::from(self.at(x, y)) / 255.0 * span) as u8)
    }

    /// Light falling off from full on the left to `dim` on the right.
    pub fn gradient(&self, dim: f64) -> Self {
        self.map(|x, y| {
            let factor = 1.0 - (1.0 - dim) * x as f64 / self.width as f64;
            (f64::from(self.at(x, y)) * factor) as u8
        })
    }

    pub fn mirrored(&self) -> Self {
        self.map(|x, y| self.at(self.width - 1 - x, y))
    }

    pub fn inverted(&self) -> Self {
        self.map(|x, y| 255 - self.at(x, y))
    }

    pub fn occlude(&self, x0: usize, y0: usize, w: usize, h: usize, level: u8) -> Self {
        self.map(|x, y| {
            if x >= x0 && x < x0 + w && y >= y0 && y < y0 + h {
                level
            } else {
                self.at(x, y)
            }
        })
    }

    /// Side by side on white paper.
    pub fn beside(&self, other: &Self) -> Self {
        let mut out = Self::blank(self.width + other.width, self.height.max(other.height), 255);
        for (source, left) in [(self, 0), (other, self.width)] {
            for y in 0..source.height {
                for x in 0..source.width {
                    out.data[y * out.width + left + x] = source.at(x, y);
                }
            }
        }
        out
    }
}

/// Every result is the expected message; returns whether there was one.
pub fn no_misread(picture: &Picture, expected: &[u8]) -> bool {
    let found = picture.decode();
    assert!(
        found.iter().all(|d| d.bytes == expected),
        "WRONG READ: {:?} for {:?}",
        found
            .iter()
            .map(|d| String::from_utf8_lossy(&d.bytes))
            .collect::<Vec<_>>(),
        String::from_utf8_lossy(expected)
    );
    assert!(found.len() <= 1, "one symbol, one result");
    !found.is_empty()
}
