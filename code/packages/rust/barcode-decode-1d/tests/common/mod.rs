//! Test scaffolding: a software "printer and camera".
//!
//! A label is described as ideal bar positions. Each pixel is then computed by
//! sampling that ideal picture at nine points, so fractional edges, rotation
//! and bar growth come out as grey levels, the way a sensor would see them.
//! Sensor faults (blur, noise, contrast, lighting) are applied afterwards.
//! Everything is seeded: a failure reproduces exactly.
#![allow(dead_code)]

use barcode_decode_1d::{decode_image, DecodeOptions, Decoded, GrayImage, Symbology};
use barcode_layout_1d::Barcode1DRun;
use coding_adventures_test_bootstrap::prng::SplitMix64;

#[derive(Clone, Debug)]
pub struct Picture {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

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
        decode_image(self.image(), &DecodeOptions::default()).expect("valid picture")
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

    fn clamped(&self, x: isize, y: isize) -> u32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        u32::from(self.at(x, y))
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
                        sum += wx * wy * source.clamped(x as isize + dx, y as isize + dy);
                    }
                }
                ((sum + 8) / 16) as u8
            });
        }
        out
    }

    /// Approximately Gaussian additive noise with standard deviation `sigma`.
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

    /// Squeeze the grey range into `black..=white`.
    pub fn contrast(&self, black: u8, white: u8) -> Self {
        let span = f64::from(white) - f64::from(black);
        self.map(|x, y| (f64::from(black) + f64::from(self.at(x, y)) / 255.0 * span) as u8)
    }

    /// Light falling off linearly from full on the left to `dim` on the right.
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

    /// Turn a quarter circle clockwise.
    pub fn quarter_turn(&self) -> Self {
        let mut out = Self::blank(self.height, self.width, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                out.data[x * out.width + (self.height - 1 - y)] = self.at(x, y);
            }
        }
        out
    }

    /// Paint a rectangle (an occluding finger, sticker or glint).
    pub fn occlude(&self, x0: usize, y0: usize, w: usize, h: usize, level: u8) -> Self {
        self.map(|x, y| {
            if x >= x0 && x < x0 + w && y >= y0 && y < y0 + h {
                level
            } else {
                self.at(x, y)
            }
        })
    }

    pub fn crop(&self, x0: usize, width: usize) -> Self {
        let mut out = Self::blank(width, self.height, 0);
        for y in 0..self.height {
            for x in 0..width {
                out.data[y * width + x] = self.at(x0 + x, y);
            }
        }
        out
    }

    /// Put `other` below this picture on white paper.
    pub fn stack(&self, other: &Self) -> Self {
        let width = self.width.max(other.width);
        let mut out = Self::blank(width, self.height + other.height, 255);
        for (source, top) in [(self, 0), (other, self.height)] {
            for y in 0..source.height {
                for x in 0..source.width {
                    out.data[(top + y) * width + x] = source.at(x, y);
                }
            }
        }
        out
    }
}

/// How to print a label.
#[derive(Clone, Copy, Debug)]
pub struct Print {
    /// Pixels per module.
    pub module: f64,
    /// Blank modules either side.
    pub quiet: f64,
    /// Bar height in pixels.
    pub bar_height: usize,
    /// Rotation in degrees.
    pub angle: f64,
    /// Pixels added to each bar (split between its two edges).
    pub growth: f64,
}

impl Default for Print {
    fn default() -> Self {
        Self {
            module: 3.0,
            quiet: 10.0,
            bar_height: 100,
            angle: 0.0,
            growth: 0.0,
        }
    }
}

/// Render alternating bar/space module widths (starting with a bar).
pub fn print_modules(modules: &[u32], print: Print) -> Picture {
    let mut bars = Vec::new();
    let mut at = print.quiet * print.module;
    for (index, m) in modules.iter().enumerate() {
        let width = f64::from(*m) * print.module;
        if index % 2 == 0 {
            bars.push((at - print.growth / 2.0, at + width + print.growth / 2.0));
        }
        at += width;
    }
    let content = at + print.quiet * print.module;
    let (sin, cos) = print.angle.to_radians().sin_cos();
    let bar_height = print.bar_height as f64;
    let width = (content * cos + bar_height * sin.abs()).ceil() as usize + 4;
    let height = (content * sin.abs() + bar_height * cos).ceil() as usize + 40;

    let mut picture = Picture::blank(width, height, 255);
    for y in 0..height {
        for x in 0..width {
            let mut ink = 0u32;
            for sy in 0..3 {
                for sx in 0..3 {
                    let dx = x as f64 + (sx as f64 + 0.5) / 3.0 - width as f64 / 2.0;
                    let dy = y as f64 + (sy as f64 + 0.5) / 3.0 - height as f64 / 2.0;
                    let u = dx * cos + dy * sin + content / 2.0;
                    let v = -dx * sin + dy * cos;
                    if v.abs() <= bar_height / 2.0 {
                        let next = bars.partition_point(|bar| bar.1 <= u);
                        if bars.get(next).is_some_and(|bar| bar.0 <= u) {
                            ink += 1;
                        }
                    }
                }
            }
            picture.data[y * width + x] = (255 - ink * 255 / 9) as u8;
        }
    }
    picture
}

pub fn modules_of(runs: &[Barcode1DRun]) -> Vec<u32> {
    runs.iter().map(|r| r.modules).collect()
}

/// EAN-8 has no encoder in the repository.
pub fn ean8_modules(digits: &str) -> Vec<u32> {
    const L: [&str; 10] = [
        "3211", "2221", "2122", "1411", "1132", "1231", "1114", "1312", "1213", "3112",
    ];
    let widths = |c: char| {
        L[c.to_digit(10).unwrap() as usize]
            .chars()
            .map(|w| w.to_digit(10).unwrap())
    };
    let mut modules = vec![1, 1, 1];
    digits[..4].chars().for_each(|c| modules.extend(widths(c)));
    modules.extend([1, 1, 1, 1, 1]);
    digits[4..].chars().for_each(|c| modules.extend(widths(c)));
    modules.extend([1, 1, 1]);
    modules
}

/// A symbology, what is encoded, and what a correct read returns.
#[derive(Clone, Debug)]
pub struct Label {
    pub symbology: Symbology,
    pub text: String,
    pub modules: Vec<u32>,
}

impl Label {
    pub fn matches(&self, found: &Decoded) -> bool {
        found.symbology == self.symbology && found.text == self.text
    }
}

fn pick(rng: &mut SplitMix64, alphabet: &str, low: u64, high: u64) -> String {
    let chars: Vec<char> = alphabet.chars().collect();
    (0..low + rng.bounded(high - low + 1))
        .map(|_| chars[rng.bounded(chars.len() as u64) as usize])
        .collect()
}

fn mod10(digits: &str) -> String {
    let sum: u32 = digits
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| c.to_digit(10).unwrap() * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    format!("{digits}{}", (10 - sum % 10) % 10)
}

pub const ALL: [Symbology; 7] = [
    Symbology::Code128,
    Symbology::Ean13,
    Symbology::UpcA,
    Symbology::Ean8,
    Symbology::Code39,
    Symbology::Itf,
    Symbology::Codabar,
];

/// A random valid payload, encoded by the repository encoder.
pub fn random_label(symbology: Symbology, rng: &mut SplitMix64) -> Label {
    let digits = "0123456789";
    let (text, modules) = match symbology {
        Symbology::Code128 => {
            let printable: String = (32u8..127).map(char::from).collect();
            let text = pick(rng, &printable, 1, 10);
            let runs = code128::expand_code128_runs(&text).unwrap();
            (text, modules_of(&runs))
        }
        Symbology::Ean13 => {
            let first = pick(rng, "123456789", 1, 1);
            let payload = first + &pick(rng, digits, 11, 11);
            let runs = ean_13::expand_ean13_runs(&payload).unwrap();
            (mod10(&payload), modules_of(&runs))
        }
        Symbology::UpcA => {
            let payload = pick(rng, digits, 11, 11);
            let runs = upc_a::expand_upc_a_runs(&payload).unwrap();
            (mod10(&payload), modules_of(&runs))
        }
        Symbology::Ean8 => {
            let text = mod10(&pick(rng, digits, 7, 7));
            let modules = ean8_modules(&text);
            (text, modules)
        }
        Symbology::Code39 => {
            let text = pick(rng, "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%", 1, 8);
            let runs = code39::expand_code39_runs(&text).unwrap();
            (text, modules_of(&runs))
        }
        Symbology::Itf => {
            let mut text = pick(rng, digits, 6, 12);
            if text.len() % 2 == 1 {
                text.push('7');
            }
            let runs = itf::expand_itf_runs(&text).unwrap();
            (text, modules_of(&runs))
        }
        Symbology::Codabar => {
            let start = pick(rng, "ABCD", 1, 1);
            let stop = pick(rng, "ABCD", 1, 1);
            let body = pick(rng, "0123456789-$:/.+", 1, 10);
            let runs = codabar::expand_codabar_runs(&body, Some(&start), Some(&stop)).unwrap();
            (format!("{start}{body}{stop}"), modules_of(&runs))
        }
    };
    Label {
        symbology,
        text,
        modules,
    }
}

/// A fixed label per symbology, for the fault matrix.
pub fn sample_label(symbology: Symbology) -> Label {
    random_label(symbology, &mut SplitMix64::new(0x5EED + symbology as u64))
}
