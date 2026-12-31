//! # barcode-decode-1d
//!
//! Read 1D barcodes out of grayscale pixels: Code 128, EAN-13, UPC-A, EAN-8,
//! Code 39, ITF and Codabar. The counterpart of this repository's barcode
//! encoders, and specified in `code/specs/barcode-decode-1d-v1.md`.
//!
//! ```
//! use barcode_decode_1d::{decode_image, DecodeOptions, GrayImage};
//!
//! // A blank page: nothing to find, and that is not an error.
//! let pixels = vec![255u8; 320 * 200];
//! let image = GrayImage { data: &pixels, width: 320, height: 200, stride: 320 };
//! assert!(decode_image(image, &DecodeOptions::default()).unwrap().is_empty());
//! ```
//!
//! ## The pipeline
//!
//! ```text
//!   picture -> scanlines -> local threshold -> run widths -> symbology
//!              (image.rs)        (runs.rs)                   decoders
//!                                                              |
//!                  results <- agreement between scanlines <----+
//! ```
//!
//! ## Why demand agreement?
//!
//! A wrong read is much worse than no read: a camera delivers another frame in
//! a few milliseconds, but a wrong price goes on the receipt. So besides
//! checksums and quiet zones, a symbol is only reported when at least two
//! different scanlines read exactly the same thing in the same place.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod capabilities;
mod code128;
mod ean;
#[cfg(test)]
mod hostile;
mod image;
mod pattern;
mod runs;
mod symbol;
#[cfg(test)]
mod testing;
mod two_width;

pub use image::{GrayImage, Orientation};

use alloc::string::String;
use alloc::vec::Vec;
use runs::{extract, Filter, Runs, UNIT};
use symbol::{Budget, Hit};

/// Largest width or height accepted.
pub const MAX_DIMENSION: usize = 8_192;
/// Largest `width * height` accepted.
pub const MAX_PIXELS: usize = 16_777_216;
/// Largest row stride accepted.
pub const MAX_STRIDE: usize = 65_536;
/// Largest number of scanlines per direction.
pub const MAX_SCANLINES: u8 = 64;
/// Most symbols returned by one call.
pub const MAX_RESULTS: usize = 16;
/// Character-matching steps one call may spend, over all scanlines.
pub const MAX_STEPS: u32 = 600_000;

/// The barcode families this crate reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Symbology {
    Code128 = 0,
    Ean13 = 1,
    UpcA = 2,
    Ean8 = 3,
    Code39 = 4,
    Itf = 5,
    Codabar = 6,
}

impl Symbology {
    /// A stable lower-case name, suitable for logs and foreign callers.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Code128 => "code128",
            Self::Ean13 => "ean13",
            Self::UpcA => "upca",
            Self::Ean8 => "ean8",
            Self::Code39 => "code39",
            Self::Itf => "itf",
            Self::Codabar => "codabar",
        }
    }
}

/// A set of symbologies, as a bit mask (bit = `Symbology as u8`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SymbologySet(pub u32);

impl SymbologySet {
    /// Every symbology.
    pub const ALL: Self = Self(0x7f);
    /// None; combine with [`SymbologySet::with`].
    pub const NONE: Self = Self(0);

    /// This set plus one symbology.
    #[must_use]
    pub const fn with(self, symbology: Symbology) -> Self {
        Self(self.0 | 1 << symbology as u8)
    }

    /// Is `symbology` in the set?
    pub const fn contains(self, symbology: Symbology) -> bool {
        self.0 & (1 << symbology as u8) != 0
    }
}

/// Whether a check digit protected the read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CheckStatus {
    /// A mandatory checksum was correct (Code 128, EAN, UPC).
    Verified = 0,
    /// The last character happens to satisfy the symbology's *optional* check.
    /// Not proof that the label has one.
    ConsistentOptional = 1,
    /// Nothing checked.
    Unchecked = 2,
}

/// Where a symbol was seen, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

/// One decoded symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub symbology: Symbology,
    pub text: String,
    pub check: CheckStatus,
    pub orientation: Orientation,
    /// Read right-to-left or bottom-to-top.
    pub reversed: bool,
    /// Code 128 with FNC1 first, i.e. a GS1-128 symbol.
    pub gs1: bool,
    /// Covers the parts of the confirming scanlines that the symbol occupied.
    pub bounds: Rect,
    /// Scanlines that agreed, counting only those that share no pixels.
    pub confirmations: u32,
}

/// What to look for and how hard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeOptions {
    pub symbologies: SymbologySet,
    /// Rows (and columns) to sample, `1..=MAX_SCANLINES`.
    pub scanlines: u8,
    /// Distinct scanlines that must agree, `1..=scanlines`.
    pub min_confirmations: u8,
    /// Also sample columns, to read codes turned by 90 degrees.
    pub scan_vertical: bool,
    /// Shortest ITF payload to believe: even, `2..=80`.
    pub min_itf_digits: u8,
    /// Only report ITF whose last digit is a correct GS1 check digit (as on
    /// ITF-14). Turn this on if your labels carry one: it is the only defence
    /// against an ITF symbol partly covered by something white.
    pub require_itf_check_digit: bool,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            symbologies: SymbologySet::ALL,
            scanlines: 25,
            min_confirmations: 2,
            scan_vertical: true,
            min_itf_digits: 6,
            require_itf_check_digit: false,
        }
    }
}

/// Why a call could not be served. Carries no input data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// A width, height or scanline length of zero.
    EmptyImage,
    /// Larger than [`MAX_DIMENSION`], [`MAX_PIXELS`] or [`MAX_STRIDE`].
    DimensionTooLarge,
    /// `stride < width`.
    StrideTooSmall,
    /// The buffer is shorter than the dimensions require.
    BufferTooSmall,
    /// An option is outside its documented range.
    InvalidOptions,
    /// The step budget ran out before anything was found.
    WorkLimitExceeded,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::EmptyImage => "image is empty",
            Self::DimensionTooLarge => "image exceeds the size limits",
            Self::StrideTooSmall => "stride is smaller than width",
            Self::BufferTooSmall => "buffer is smaller than the image",
            Self::InvalidOptions => "option out of range",
            Self::WorkLimitExceeded => "work limit exceeded",
        })
    }
}

impl core::error::Error for DecodeError {}

fn validate_options(options: &DecodeOptions) -> Result<(), DecodeError> {
    let ok = (1..=MAX_SCANLINES).contains(&options.scanlines)
        && (1..=options.scanlines).contains(&options.min_confirmations)
        && (2..=80).contains(&options.min_itf_digits)
        && options.min_itf_digits.is_multiple_of(2);
    ok.then_some(()).ok_or(DecodeError::InvalidOptions)
}

/// Check every size before a single pixel is read. No arithmetic here can
/// overflow, because each factor is bounded before it is used.
fn validate_image(image: &GrayImage<'_>) -> Result<(), DecodeError> {
    if image.width == 0 || image.height == 0 {
        return Err(DecodeError::EmptyImage);
    }
    if image.width > MAX_DIMENSION
        || image.height > MAX_DIMENSION
        || image.width * image.height > MAX_PIXELS
        || image.stride > MAX_STRIDE
    {
        return Err(DecodeError::DimensionTooLarge);
    }
    if image.stride < image.width {
        return Err(DecodeError::StrideTooSmall);
    }
    if image.data.len() < (image.height - 1) * image.stride + image.width {
        return Err(DecodeError::BufferTooSmall);
    }
    Ok(())
}

/// Try every enabled decoder at every bar of one reading direction.
fn hits(runs: &Runs, options: &DecodeOptions, budget: &mut Budget, out: &mut Vec<Hit>) {
    let set = options.symbologies;
    let ean13 = set.contains(Symbology::Ean13);
    let upca = set.contains(Symbology::UpcA);
    let mut at = 1;
    while at < runs.widths.len() && budget.remaining > 0 {
        let found = None
            .or_else(|| {
                set.contains(Symbology::Code128)
                    .then(|| code128::decode(runs, at, budget))
                    .flatten()
            })
            .or_else(|| {
                (ean13 || upca)
                    .then(|| ean::decode_13(runs, at, ean13, upca, budget))
                    .flatten()
            })
            .or_else(|| {
                set.contains(Symbology::Ean8)
                    .then(|| ean::decode_8(runs, at, budget))
                    .flatten()
            })
            .or_else(|| {
                set.contains(Symbology::Code39)
                    .then(|| two_width::decode_code39(runs, at, budget))
                    .flatten()
            })
            .or_else(|| {
                set.contains(Symbology::Codabar)
                    .then(|| two_width::decode_codabar(runs, at, budget))
                    .flatten()
            })
            .or_else(|| {
                set.contains(Symbology::Itf)
                    .then(|| {
                        let min = usize::from(options.min_itf_digits);
                        two_width::decode_itf(runs, at, min, budget)
                    })
                    .flatten()
            });
        match found {
            Some(hit) => {
                // Bars are the odd indices; continue at the first bar after.
                at = hit.end_run + 1;
                out.push(hit);
            }
            None => at += 2,
        }
    }
}

/// A symbol as seen by one scanline.
struct Sighting {
    hit: Hit,
    reversed: bool,
    /// Extent along the scanline, in pixels.
    from: usize,
    to: usize,
}

/// Read one scanline with every filter, window size and direction.
fn read_line(line: &[u8], options: &DecodeOptions, budget: &mut Budget) -> Vec<Sighting> {
    // A small window follows fine detail and uneven light; a large one copes
    // with wide elements when the code fills the frame.
    let small = (line.len() / 40).clamp(12, 64);
    let large = (line.len() / 10).clamp(40, 400);
    let variants = [
        (Filter::Raw, small),
        (Filter::Raw, large),
        (Filter::Sharpen, small),
        (Filter::Smooth, small),
        (Filter::Smooth, large),
    ];

    let mut seen: Vec<Sighting> = Vec::new();
    for (filter, radius) in variants {
        let forward = extract(line, filter, radius);
        for reversed in [false, true] {
            let flipped;
            let runs = if reversed {
                flipped = forward.reversed();
                &flipped
            } else {
                &forward
            };
            let mut found = Vec::new();
            hits(runs, options, budget, &mut found);
            for hit in found {
                let (mut start, mut end) = (runs.edges[hit.first_run], runs.edges[hit.end_run]);
                if reversed {
                    (start, end) = (runs.length() - end, runs.length() - start);
                }
                let from = (start / UNIT) as usize;
                let to = (end.div_ceil(UNIT) as usize).max(from + 1);
                let repeat = seen.iter().any(|s| {
                    s.hit.symbology == hit.symbology
                        && s.hit.text == hit.text
                        && s.from < to
                        && from < s.to
                });
                if !repeat && seen.len() < MAX_RESULTS * 2 {
                    seen.push(Sighting {
                        hit,
                        reversed,
                        from,
                        to,
                    });
                }
            }
        }
    }
    seen
}

/// Sightings of one symbol collected over several scanlines.
struct Group {
    decoded: Decoded,
    /// Sightings that count towards agreement.
    confirmations: u32,
    /// Position of the last scanline that counted.
    counted_at: usize,
}

/// Two scanlines are independent evidence only if the bands of rows (or
/// columns) they average have nothing in common. In a picture a few rows high
/// every scanline averages the same rows, and would "agree" with itself:
///
/// ```text
///   position:   0 1 2 3 4 5 6 7
///   band of 0:  # # #
///   band of 1:  # # # #          shares rows with 0: the same measurement
///   band of 5:        # # # # #  disjoint from 0: a second opinion
/// ```
const INDEPENDENT: usize = 2 * image::BAND_RADIUS + 1;

fn rect(orientation: Orientation, from: usize, to: usize, position: usize) -> Rect {
    match orientation {
        Orientation::Horizontal => Rect {
            x: from,
            y: position,
            width: to - from,
            height: 1,
        },
        Orientation::Vertical => Rect {
            x: position,
            y: from,
            width: 1,
            height: to - from,
        },
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

fn record(groups: &mut Vec<Group>, sighting: Sighting, orientation: Orientation, position: usize) {
    let bounds = rect(orientation, sighting.from, sighting.to, position);
    let Sighting { hit, reversed, .. } = sighting;
    // Same symbol: same content, and overlapping along the scan direction.
    let same = |g: &&mut Group| {
        let d = &g.decoded;
        d.symbology == hit.symbology
            && d.orientation == orientation
            && d.text == hit.text
            && match orientation {
                Orientation::Horizontal => {
                    d.bounds.x < bounds.x + bounds.width && bounds.x < d.bounds.x + d.bounds.width
                }
                Orientation::Vertical => {
                    d.bounds.y < bounds.y + bounds.height && bounds.y < d.bounds.y + d.bounds.height
                }
            }
    };
    if let Some(group) = groups.iter_mut().find(same) {
        // Scanlines of one direction arrive in increasing position.
        if position >= group.counted_at + INDEPENDENT {
            group.confirmations += 1;
            group.counted_at = position;
        }
        group.decoded.bounds = union(group.decoded.bounds, bounds);
    } else if groups.len() < MAX_RESULTS * 8 {
        groups.push(Group {
            confirmations: 1,
            counted_at: position,
            decoded: Decoded {
                symbology: hit.symbology,
                text: hit.text,
                check: hit.check,
                orientation,
                reversed,
                gs1: hit.gs1,
                bounds,
                confirmations: 0,
            },
        });
    }
}

/// Do two symbols overlap along the direction they were scanned in?
fn overlap_along(a: &Decoded, b: &Decoded) -> bool {
    a.orientation == b.orientation
        && match a.orientation {
            Orientation::Horizontal => {
                a.bounds.x < b.bounds.x + b.bounds.width && b.bounds.x < a.bounds.x + a.bounds.width
            }
            Orientation::Vertical => {
                a.bounds.y < b.bounds.y + b.bounds.height
                    && b.bounds.y < a.bounds.y + a.bounds.height
            }
        }
}

/// Is this ITF read a piece of a longer one seen at the same place?
///
/// ITF has no mandatory checksum and no character framing, so a symbol partly
/// covered by glare can read as a shorter number on some lines. If *any* line
/// saw more digits there, the shorter reading is not trusted.
fn truncated_itf(candidate: &Decoded, all: &[Decoded]) -> bool {
    candidate.symbology == Symbology::Itf
        && all.iter().any(|other| {
            other.symbology == Symbology::Itf
                && other.text.len() > candidate.text.len()
                && other.text.contains(candidate.text.as_str())
                && overlap_along(candidate, other)
        })
}

/// Apply the agreement rule and resolve overlapping claims.
fn conclude(groups: Vec<Group>, options: &DecodeOptions, min_confirmations: u8) -> Vec<Decoded> {
    let all: Vec<Decoded> = groups
        .into_iter()
        .map(|g| Decoded {
            confirmations: g.confirmations,
            ..g.decoded
        })
        .collect();
    let mut candidates: Vec<Decoded> = all
        .iter()
        .filter(|d| d.confirmations >= u32::from(min_confirmations))
        .filter(|d| {
            !(options.require_itf_check_digit
                && d.symbology == Symbology::Itf
                && d.check != CheckStatus::ConsistentOptional)
        })
        .filter(|d| !truncated_itf(d, &all))
        .cloned()
        .collect();
    // Stable sort: ties keep scan order.
    candidates.sort_by_key(|d| core::cmp::Reverse(d.confirmations));
    let mut accepted: Vec<Decoded> = Vec::new();
    for candidate in candidates {
        // Two symbols cannot occupy the same paper.
        if accepted.len() < MAX_RESULTS
            && !accepted
                .iter()
                .any(|a| a.bounds.overlaps(&candidate.bounds))
        {
            accepted.push(candidate);
        }
    }
    accepted
}

fn finish(results: Vec<Decoded>, budget: &Budget) -> Result<Vec<Decoded>, DecodeError> {
    if results.is_empty() && budget.remaining == 0 {
        Err(DecodeError::WorkLimitExceeded)
    } else {
        Ok(results)
    }
}

/// Find the barcodes in a grayscale picture.
///
/// # Errors
///
/// See [`DecodeError`]. Finding nothing is `Ok` with an empty list.
pub fn decode_image(
    image: GrayImage<'_>,
    options: &DecodeOptions,
) -> Result<Vec<Decoded>, DecodeError> {
    decode_image_within(image, options, MAX_STEPS)
}

/// [`decode_image`] with the step budget as a parameter. Private: it exists so
/// that running out of budget can be tested through the whole pipeline, which
/// no picture of an accepted size is known to do at [`MAX_STEPS`].
fn decode_image_within(
    image: GrayImage<'_>,
    options: &DecodeOptions,
    steps: u32,
) -> Result<Vec<Decoded>, DecodeError> {
    validate_options(options)?;
    validate_image(&image)?;

    let mut budget = Budget { remaining: steps };
    let mut groups = Vec::new();
    let mut line = Vec::new();
    let orientations: &[Orientation] = if options.scan_vertical {
        &[Orientation::Horizontal, Orientation::Vertical]
    } else {
        &[Orientation::Horizontal]
    };
    for &orientation in orientations {
        let across = match orientation {
            Orientation::Horizontal => image.height,
            Orientation::Vertical => image.width,
        };
        let count = usize::from(options.scanlines).min(across);
        for index in 0..count {
            // Evenly spaced, centred in `count` equal strips.
            let position = (2 * index + 1) * across / (2 * count);
            image.sample_line(orientation, position, &mut line);
            for sighting in read_line(&line, options, &mut budget) {
                record(&mut groups, sighting, orientation, position);
            }
        }
    }
    finish(
        conclude(groups, options, options.min_confirmations),
        &budget,
    )
}

/// Decode a single row of grey samples.
///
/// With only one line there is nothing to agree with, so
/// `options.min_confirmations`, `scanlines` and `scan_vertical` are ignored and
/// every result has `confirmations == 1`. Prefer [`decode_image`].
///
/// # Errors
///
/// See [`DecodeError`].
pub fn decode_scanline(line: &[u8], options: &DecodeOptions) -> Result<Vec<Decoded>, DecodeError> {
    validate_options(options)?;
    if line.is_empty() {
        return Err(DecodeError::EmptyImage);
    }
    if line.len() > MAX_DIMENSION {
        return Err(DecodeError::DimensionTooLarge);
    }
    let mut budget = Budget {
        remaining: MAX_STEPS,
    };
    let mut groups = Vec::new();
    for sighting in read_line(line, options, &mut budget) {
        record(&mut groups, sighting, Orientation::Horizontal, 0);
    }
    finish(conclude(groups, options, 1), &budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbology_sets_and_names() {
        let only = SymbologySet::NONE.with(Symbology::Itf);
        assert!(only.contains(Symbology::Itf) && !only.contains(Symbology::Code39));
        assert_eq!(Symbology::UpcA.name(), "upca");
        assert!(SymbologySet::ALL.contains(Symbology::Codabar));
    }

    #[test]
    fn spent_budget_is_reported_only_when_empty_handed() {
        let spent = Budget { remaining: 0 };
        assert_eq!(
            finish(Vec::new(), &spent),
            Err(DecodeError::WorkLimitExceeded)
        );
    }

    #[test]
    fn a_frame_that_spends_its_budget_says_so_and_the_next_one_reads() {
        use alloc::vec;
        // An EAN-13 drawn at 3 px a module, ten rows high.
        let runs = ean_13::expand_ean13_runs("4006381333931").unwrap();
        let mut row = vec![255u8; 30];
        for run in &runs {
            let dark = run.color == barcode_layout_1d::Barcode1DRunColor::Bar;
            let value = if dark { 0 } else { 255 };
            row.resize(row.len() + 3 * run.modules as usize, value);
        }
        row.resize(row.len() + 30, 255);
        let data = row.repeat(10);
        let image = GrayImage {
            data: &data,
            width: row.len(),
            height: 10,
            stride: row.len(),
        };
        let options = DecodeOptions::default();
        assert_eq!(
            decode_image_within(image, &options, 1),
            Err(DecodeError::WorkLimitExceeded)
        );
        let found = decode_image(image, &options).unwrap();
        assert_eq!(found[0].text, "4006381333931");
    }

    #[test]
    fn step_budget_stops_decoders() {
        let runs = testing::values_to_runs(&[104, 33, 34], 3);
        let mut budget = Budget { remaining: 1 };
        assert!(code128::decode(&runs, 1, &mut budget).is_none());
        assert_eq!(budget.remaining, 0);
    }
}
