//! # data-matrix-decode
//!
//! Read Data Matrix ECC200 symbols, from a module grid or from grayscale
//! pixels. The counterpart of this repository's `data-matrix` encoder, and
//! specified in `code/specs/data-matrix-decode-v1.md`.
//!
//! ```
//! use data_matrix_decode::{decode_image, GrayImage, Options};
//!
//! // A blank page: nothing to find, and that is not an error.
//! let pixels = vec![255u8; 320 * 200];
//! let image = GrayImage { data: &pixels, width: 320, height: 200, stride: 320 };
//! assert!(decode_image(image, &Options::default()).unwrap().is_empty());
//! ```
//!
//! ## The pipeline
//!
//! ```text
//!   picture -> blobs -> outlines -> fitted grid -> codewords -> correction -> bytes
//!              (image.rs)          (locate.rs)     (symbol.rs)              (data.rs)
//! ```
//!
//! ## A wrong read is worse than no read
//!
//! A camera delivers another frame in a few milliseconds; a wrong lot number
//! goes into the records. So every doubtful case is refused: frames that do not
//! match, missing quiet zones, blocks beyond repair, padding that is not the
//! standard's sequence, and codewords the standard does not define.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod capabilities;
mod data;
mod image;
mod locate;
mod symbol;

pub use image::{GrayImage, Point};

use alloc::vec::Vec;
use image::{Quad, Threshold};
use locate::{Budget, Fit};

/// Largest width or height accepted.
pub const MAX_DIMENSION: usize = 8_192;
/// Largest `width * height` accepted.
pub const MAX_PIXELS: usize = 16_777_216;
/// Largest row stride accepted.
pub const MAX_STRIDE: usize = 65_536;
/// Most symbols returned by one call.
pub const MAX_RESULTS: usize = 16;
/// Dark runs one binarisation pass may produce before it is abandoned.
pub const MAX_RUNS: usize = 1_000_000;
/// Blobs examined per pass, largest first.
pub const MAX_CANDIDATES: usize = 24;
/// Module samples one call may take.
pub const MAX_SAMPLES: u64 = 40_000_000;
/// Sampled frames one call may try to decode. A square frame is decoded as it
/// stands and, when mirrors are allowed, mirrored too.
pub const MAX_ATTEMPTS: u32 = 96;

/// An Extended Channel Interpretation: from `offset` on, `bytes` are to be
/// read in the character set or format numbered `designator`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eci {
    pub offset: usize,
    pub designator: u32,
}

/// This symbol is one part of a message split over several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructuredAppend {
    /// 1-based position of this part.
    pub index: u8,
    /// Number of parts, `2..=16`.
    pub total: u8,
    /// Identifies which set the part belongs to.
    pub file_id: [u8; 2],
}

/// One decoded symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    /// The message, byte for byte.
    pub bytes: Vec<u8>,
    pub rows: usize,
    pub cols: usize,
    /// Codewords repaired by Reed-Solomon.
    pub errors_corrected: u32,
    /// FNC1 first: a GS1 DataMatrix. Separators appear as byte 29.
    pub gs1: bool,
    pub eci: Vec<Eci>,
    /// `Some` means `bytes` is only a part of a message.
    pub structured_append: Option<StructuredAppend>,
    /// The symbol was read as a mirror image.
    pub mirrored: bool,
    /// Image positions of the module grid's corners, starting at the top left
    /// of the upright symbol: top left, top right, bottom right, bottom left.
    /// All zero for [`decode_grid`].
    pub corners: [Point; 4],
}

/// How to decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Stop after this many symbols, `1..=MAX_RESULTS`.
    pub max_symbols: u8,
    /// Also try mirror images.
    pub mirrored: bool,
    /// Require light paper around a symbol found in an image.
    pub require_quiet_zone: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_symbols: MAX_RESULTS as u8,
            mirrored: true,
            require_quiet_zone: true,
        }
    }
}

/// Why a call could not be served. Carries no input data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// A width, height or grid side of zero.
    EmptyImage,
    /// Larger than [`MAX_DIMENSION`], [`MAX_PIXELS`] or [`MAX_STRIDE`].
    DimensionTooLarge,
    /// `stride < width`.
    StrideTooSmall,
    /// The buffer does not hold the stated dimensions.
    BufferTooSmall,
    /// An option is outside its documented range.
    InvalidOptions,
    /// The work budget ran out before anything was found.
    WorkLimitExceeded,
    /// The grid is not one of the 30 ECC200 sizes.
    UnsupportedSize,
    /// No orientation has a Data Matrix frame.
    NotDataMatrix,
    /// More damage than Reed-Solomon can repair.
    Uncorrectable,
    /// Two orientations decode to different messages. From [`decode_image`]:
    /// the only symbols decoded were such, so there is nothing to report.
    Ambiguous,
    /// The data codewords break the encodation rules.
    Malformed,
    /// Valid, but not supported: reader programming, or FNC1 as an
    /// application indicator.
    UnsupportedFeature,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::EmptyImage => "image is empty",
            Self::DimensionTooLarge => "image exceeds the size limits",
            Self::StrideTooSmall => "stride is smaller than width",
            Self::BufferTooSmall => "buffer does not match the dimensions",
            Self::InvalidOptions => "option out of range",
            Self::WorkLimitExceeded => "work limit exceeded",
            Self::UnsupportedSize => "not an ECC200 symbol size",
            Self::NotDataMatrix => "no Data Matrix frame",
            Self::Uncorrectable => "too damaged to correct",
            Self::Ambiguous => "two readings disagree",
            Self::Malformed => "invalid data codewords",
            Self::UnsupportedFeature => "unsupported symbol feature",
        })
    }
}

impl core::error::Error for DecodeError {}

fn validate_options(options: &Options) -> Result<(), DecodeError> {
    (1..=MAX_RESULTS)
        .contains(&usize::from(options.max_symbols))
        .then_some(())
        .ok_or(DecodeError::InvalidOptions)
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

/// Decode a correctly oriented grid: codewords, correction, then data.
fn decode_oriented(
    size: &symbol::Size,
    module: &dyn Fn(usize, usize) -> bool,
) -> Result<Decoded, DecodeError> {
    let stream = symbol::read_codewords(size, module);
    let (words, errors_corrected) =
        symbol::correct(size, &stream).ok_or(DecodeError::Uncorrectable)?;
    let message = data::decode(&words)?;
    Ok(Decoded {
        bytes: message.bytes,
        rows: size.rows,
        cols: size.cols,
        errors_corrected,
        gs1: message.gs1,
        eci: message.eci,
        structured_append: message.structured_append,
        mirrored: false,
        corners: [Point::default(); 4],
    })
}

/// Do two readings say the same thing?
fn same_message(a: &Decoded, b: &Decoded) -> bool {
    a.bytes == b.bytes
        && a.gs1 == b.gs1
        && a.eci == b.eci
        && a.structured_append == b.structured_append
}

/// Decode a module grid: `modules[row * cols + col]`, `true` meaning dark,
/// with no quiet zone. The grid may be rotated or mirrored.
///
/// # Errors
///
/// See [`DecodeError`]. There is no partial result.
pub fn decode_grid(
    modules: &[bool],
    rows: usize,
    cols: usize,
    options: &Options,
) -> Result<Decoded, DecodeError> {
    validate_options(options)?;
    if rows == 0 || cols == 0 {
        return Err(DecodeError::EmptyImage);
    }
    // The largest symbol is 144 modules, so the product below cannot overflow.
    if rows > 144 || cols > 144 {
        return Err(DecodeError::UnsupportedSize);
    }
    if modules.len() != rows * cols {
        return Err(DecodeError::BufferTooSmall);
    }
    let mut accepted: Option<Decoded> = None;
    let mut failure = DecodeError::NotDataMatrix;
    let mut any_size = false;
    // Bit 0 transposes, bit 1 flips rows, bit 2 flips columns.
    for o in 0..8u8 {
        let (transpose, flip_rows, flip_cols) = (o & 1 != 0, o & 2 != 0, o & 4 != 0);
        let mirrored = transpose ^ flip_rows ^ flip_cols;
        if mirrored && !options.mirrored {
            continue;
        }
        let (r, c) = if transpose {
            (cols, rows)
        } else {
            (rows, cols)
        };
        let Some(size) = symbol::find_size(r, c) else {
            continue;
        };
        any_size = true;
        let module = |row: usize, col: usize| {
            let row = if flip_rows { r - 1 - row } else { row };
            let col = if flip_cols { c - 1 - col } else { col };
            let (row, col) = if transpose { (col, row) } else { (row, col) };
            modules[row * cols + col]
        };
        let frame = size.frame_modules();
        let good = frame
            .iter()
            .filter(|&&(row, col, dark)| module(row, col) == dark)
            .count();
        if good * 100 < frame.len() * 85 {
            continue;
        }
        match decode_oriented(size, &module) {
            Ok(mut decoded) => {
                decoded.mirrored = mirrored;
                match &accepted {
                    Some(first) if !same_message(first, &decoded) => {
                        return Err(DecodeError::Ambiguous);
                    }
                    Some(first) if first.errors_corrected <= decoded.errors_corrected => {}
                    _ => accepted = Some(decoded),
                }
            }
            // Keep the most informative failure.
            Err(error) => {
                if matches!(
                    failure,
                    DecodeError::NotDataMatrix | DecodeError::Uncorrectable
                ) {
                    failure = error;
                }
            }
        }
    }
    if !any_size {
        return Err(DecodeError::UnsupportedSize);
    }
    accepted.ok_or(failure)
}

/// The mean of the corners.
fn centre(quad: &Quad) -> Point {
    let sum = |f: fn(&Point) -> f64| quad.iter().map(f).sum::<f64>() / 4.0;
    Point {
        x: sum(|p| p.x),
        y: sum(|p| p.y),
    }
}

/// Is `p` inside the clockwise convex quad?
fn inside(quad: &Quad, p: Point) -> bool {
    (0..4).all(|i| {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) > 0.0
    })
}

/// The quad of a fit, clockwise whether or not the symbol is mirrored.
fn clockwise(fit: &Fit) -> Quad {
    let [a, b, c, d] = fit.quad;
    if fit.mirrored {
        [a, d, c, b]
    } else {
        fit.quad
    }
}

/// What one candidate blob turned out to hold, and where.
enum Reading {
    /// Exactly one message.
    Symbol(Decoded, Quad),
    /// A symbol and its mirror image both decode, and they disagree.
    Ambiguous(Quad),
}

/// The finder and clock of a square symbol are unchanged by reflection in the
/// diagonal that runs from the L's corner (bottom left) to the top right:
///
/// ```text
///   # . # .        module (r, c)  <->  module (n-1-c, n-1-r)
///   # ? ? #        top clock      <->  right clock
///   # ? ? .        left side      <->  bottom side
///   # # # #
/// ```
///
/// So the frame fit cannot tell a symbol from its mirror image; only the
/// codewords can. This reads the mirror image out of the same samples. A
/// rectangle has no such twin: reflected, its sides swap to a size that does
/// not exist.
fn mirror_reading(size: &symbol::Size, modules: &[bool]) -> Option<Result<Decoded, DecodeError>> {
    let n = size.rows;
    (size.cols == n).then(|| decode_oriented(size, &|r, c| modules[(n - 1 - c) * n + (n - 1 - r)]))
}

/// Fit, sample and decode the best symbol in a set of outlines.
fn read_outlines(
    bitmap: &image::Bitmap,
    outlines: &[Quad],
    options: &Options,
    budget: &mut Budget,
) -> Option<Reading> {
    let mut fits: Vec<Fit> = Vec::new();
    for quad in outlines {
        locate::candidates(bitmap, quad, options.mirrored, budget, &mut fits);
    }
    fits.sort_by_key(|f| core::cmp::Reverse(f.score));
    // Refinement is the expensive step; only the most promising get it.
    for fit in fits.iter_mut().take(8) {
        if budget.exhausted() {
            return None;
        }
        locate::refine(bitmap, fit, budget);
        // A frame that still disagrees this much is not one.
        if fit.score < 830 {
            continue;
        }
        if options.require_quiet_zone && !locate::quiet_zone(bitmap, fit, budget) {
            continue;
        }
        let modules = locate::sample(bitmap, fit, budget)?;
        budget.decodes = budget.decodes.checked_sub(1)?;
        let cols = fit.size.cols;
        let straight = decode_oriented(fit.size, &|r, c| modules[r * cols + c]);
        let reflected = options
            .mirrored
            .then(|| mirror_reading(fit.size, &modules))
            .flatten();
        // The same rule as `decode_grid`: disagreement is refused, and of two
        // agreeing readings the one needing less repair is reported.
        let (mut decoded, use_reflection) = match (straight, reflected) {
            (Ok(a), Some(Ok(b))) if !same_message(&a, &b) => {
                return Some(Reading::Ambiguous(clockwise(fit)));
            }
            (Ok(a), Some(Ok(b))) if b.errors_corrected < a.errors_corrected => (b, true),
            (Ok(a), _) => (a, false),
            (Err(_), Some(Ok(b))) => (b, true),
            (Err(_), _) => continue,
        };
        decoded.mirrored = fit.mirrored ^ use_reflection;
        let [q0, q1, q2, q3] = fit.quad;
        // Under the reflection, the module grid's corners are permuted too.
        decoded.corners = if use_reflection {
            [q2, q1, q0, q3]
        } else {
            fit.quad
        };
        return Some(Reading::Symbol(decoded, clockwise(fit)));
    }
    None
}

/// Find the Data Matrix symbols in a grayscale picture.
///
/// # Errors
///
/// See [`DecodeError`]. Finding nothing is `Ok` with an empty list; a symbol
/// that is found but cannot be decoded completely is not listed. A square
/// symbol whose mirror image decodes to a different message is not listed
/// either, and if that leaves nothing the result is
/// [`DecodeError::Ambiguous`].
pub fn decode_image(image: GrayImage<'_>, options: &Options) -> Result<Vec<Decoded>, DecodeError> {
    validate_options(options)?;
    validate_image(&image)?;
    let limit = usize::from(options.max_symbols);
    let mut budget = Budget {
        samples: MAX_SAMPLES,
        decodes: MAX_ATTEMPTS,
    };
    let mut results: Vec<Decoded> = Vec::new();
    let mut taken: Vec<Quad> = Vec::new();
    let mut overflowed = false;
    let mut ambiguous = false;
    let passes = [Threshold::Global, Threshold::Local(4), Threshold::Local(16)];
    for pass in passes {
        if results.len() >= limit || budget.exhausted() {
            break;
        }
        let bitmap = image::binarize(&image, pass);
        let Some(found) = image::blobs(&bitmap, MAX_RUNS) else {
            overflowed = true;
            continue;
        };
        // Big enough to be at least an 8-module side at two pixels each.
        let mut order: Vec<usize> = (0..found.blobs.len())
            .filter(|&i| found.blobs[i].width().min(found.blobs[i].height()) >= 12)
            .collect();
        order.sort_by_key(|&i| {
            let b = &found.blobs[i];
            core::cmp::Reverse(u64::from(b.width()) * u64::from(b.height()))
        });
        let mut tried = 0;
        for &i in &order {
            if tried >= MAX_CANDIDATES || results.len() >= limit || budget.exhausted() {
                break;
            }
            let blob = &found.blobs[i];
            let middle = Point {
                x: f64::from(blob.left + blob.right) / 2.0,
                y: f64::from(blob.top + blob.bottom) / 2.0,
            };
            if taken.iter().any(|quad| inside(quad, middle)) {
                continue;
            }
            tried += 1;
            let mut outlines = image::outlines(&found.hull(&[i], bitmap.height));
            // Modules that do not touch the L (isolated clock dots) still mark
            // the outline: try the blob together with what lies within it.
            let within: Vec<usize> = (0..found.blobs.len())
                .filter(|&j| blob.contains(&found.blobs[j]))
                .collect();
            if within.len() > 1 {
                outlines.extend(image::outlines(&found.hull(&within, bitmap.height)));
            }
            match read_outlines(&bitmap, &outlines, options, &mut budget) {
                Some(Reading::Symbol(decoded, quad))
                    if !taken.iter().any(|q| inside(q, centre(&quad))) =>
                {
                    taken.push(quad);
                    results.push(decoded);
                }
                // Claim the place, so no later pass reports one of the two.
                Some(Reading::Ambiguous(quad)) => {
                    taken.push(quad);
                    ambiguous = true;
                }
                Some(Reading::Symbol(..)) | None => {}
            }
        }
    }
    if results.is_empty() && ambiguous {
        return Err(DecodeError::Ambiguous);
    }
    if results.is_empty() && (budget.exhausted() || overflowed) {
        return Err(DecodeError::WorkLimitExceeded);
    }
    Ok(results)
}
