//! Typed rejections.
//!
//! Every input this crate refuses maps to exactly one variant, so a caller can
//! tell "your image is too big" from "that file is damaged" without reading
//! message text. `Display` keeps the human-readable form; the
//! `ImageCodec` trait, whose error type is `String`, uses it.

use std::fmt;

use crate::MAX_DIMENSION;

/// Why [`crate::try_encode_gif`] refused an image.
///
/// The checks run in the order of the variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifEncodeError {
    /// GIF87a/89a readers reject an image with no pixels, so we never write one.
    ZeroDimension { width: u32, height: u32 },
    /// GIF stores each side in 16 bits (CWE-197 if cast instead).
    DimensionTooLarge { width: u32, height: u32 },
    /// `data` is not `width * height * 4` bytes long (the fields are public).
    DataLength { expected: u64, actual: usize },
    /// The allocator refused a working or output buffer of this many bytes.
    OutOfMemory { bytes: usize },
    /// A check this crate relies on did not hold: a bug here, not in the
    /// input. Reported so that it cannot pass as wrong pixels.
    Internal { invariant: &'static str },
}

impl fmt::Display for GifEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ZeroDimension { width, height } => {
                write!(f, "GIF: cannot encode a {width}x{height} image with no pixels")
            }
            Self::DimensionTooLarge { width, height } => write!(
                f,
                "GIF: {width}x{height} has a side over {MAX_DIMENSION}, which GIF cannot store"
            ),
            Self::DataLength { expected, actual } => write!(
                f,
                "GIF: pixel buffer holds {actual} bytes, the dimensions need {expected}"
            ),
            Self::OutOfMemory { bytes } => write!(f, "GIF: cannot allocate {bytes} bytes"),
            Self::Internal { invariant } => {
                write!(f, "GIF: internal invariant broken: {invariant}")
            }
        }
    }
}

impl std::error::Error for GifEncodeError {}

/// Why the LZW section of an image was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LzwError {
    /// `lzw_minimum_code_size` outside 2..=8.
    MinimumCodeSize(u8),
    /// The data ends before the first code.
    Truncated,
    /// The first code is not CLEAR.
    FirstNotClear { clear: u16, got: u16 },
    /// The first code after a CLEAR is not a literal.
    NotLiteral { code: u16, clear: u16 },
    /// A code beyond the next free table slot.
    InvalidCode { code: u16, next_code: u16 },
    /// More pixels than the Image Descriptor declares (CWE-409).
    OutputTooLarge,
    /// The allocator refused to hold this many decoded bytes.
    OutOfMemory { bytes: usize },
    /// A decoder invariant did not hold: a bug here, not in the input.
    Internal { invariant: &'static str },
}

impl fmt::Display for LzwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GIF LZW: ")?;
        match *self {
            Self::MinimumCodeSize(n) => {
                write!(f, "invalid lzw_minimum_code_size {n} (expected 2-8)")
            }
            Self::Truncated => f.write_str("truncated before first code"),
            Self::FirstNotClear { clear, got } => {
                write!(f, "expected CLEAR_CODE ({clear}) as first code, got {got}")
            }
            Self::NotLiteral { code, clear } => {
                write!(f, "invalid first code {code} (expected literal 0..{clear})")
            }
            Self::InvalidCode { code, next_code } => {
                write!(f, "invalid code {code} (next_code = {next_code})")
            }
            Self::OutputTooLarge => f.write_str("decompressed output exceeds declared image size"),
            Self::OutOfMemory { bytes } => write!(f, "cannot allocate {bytes} bytes"),
            Self::Internal { invariant } => write!(f, "internal invariant broken: {invariant}"),
        }
    }
}

impl std::error::Error for LzwError {}

/// Why [`crate::try_decode_gif`] refused a byte stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GifDecodeError {
    /// The file is longer than [`crate::DecodeLimits::max_input_bytes`].
    InputTooLarge { len: usize, limit: usize },
    /// The allocator refused a buffer of this many bytes.
    OutOfMemory { bytes: usize },
    /// A decoder invariant did not hold: a bug here, not in the input.
    Internal { invariant: &'static str },
    /// Fewer than 6 bytes.
    TooShort,
    /// The signature is not `GIF`.
    NotGif,
    /// The version is neither `87a` nor `89a`.
    UnknownVersion([u8; 3]),
    /// The Logical Screen Descriptor is cut off.
    TruncatedHeader,
    /// A table, block or sub-block runs past the end of the data.
    UnexpectedEnd,
    /// A Graphic Control Extension that is not one 4-byte block and a terminator.
    GraphicControl,
    /// A second Image Descriptor.
    Animated,
    /// An image with no pixels.
    ZeroDimension { width: u32, height: u32 },
    /// The frame, or the canvas that holds it, is over
    /// [`crate::DecodeLimits::max_pixels`].
    TooManyPixels { width: u32, height: u32, limit: usize },
    /// The LZW data stops before the image is full.
    ShortImage { decoded: usize, expected: usize },
    /// The LZW data itself is invalid.
    Lzw(LzwError),
    /// A block that is neither an extension, an image nor the trailer.
    UnknownBlock { introducer: u8, offset: usize },
    /// The trailer arrived before any image.
    NoImage,
}

impl fmt::Display for GifDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GIF: ")?;
        match *self {
            Self::InputTooLarge { len, limit } => {
                write!(f, "file of {len} bytes exceeds the {limit} byte input limit")
            }
            Self::OutOfMemory { bytes } => write!(f, "cannot allocate {bytes} bytes"),
            Self::Internal { invariant } => write!(f, "internal invariant broken: {invariant}"),
            Self::TooShort => f.write_str("file too short to be a GIF"),
            Self::NotGif => f.write_str("not a GIF file"),
            Self::UnknownVersion(v) => write!(
                f,
                "unknown version '{}' (expected 87a or 89a)",
                v.escape_ascii()
            ),
            Self::TruncatedHeader => f.write_str("truncated header (LSD missing)"),
            Self::UnexpectedEnd => f.write_str("unexpected end of data: a block runs past end of data"),
            Self::GraphicControl => f.write_str(
                "Graphic Control Extension must be one 4-byte block and a terminator",
            ),
            Self::Animated => {
                f.write_str("animated GIF not supported (multiple frames detected)")
            }
            Self::ZeroDimension { width, height } => {
                write!(f, "image dimensions {width}x{height} hold no pixels")
            }
            Self::TooManyPixels {
                width,
                height,
                limit,
            } => write!(
                f,
                "image dimensions {width}x{height} exceed the {limit} pixel safety limit"
            ),
            Self::ShortImage { decoded, expected } => {
                write!(f, "decoded {decoded} indices but image needs {expected}")
            }
            Self::Lzw(e) => write!(f, "LZW error: {e}"),
            Self::UnknownBlock { introducer, offset } => write!(
                f,
                "unknown block introducer 0x{introducer:02X} at offset {offset}"
            ),
            Self::NoImage => f.write_str("no image found"),
        }
    }
}

impl std::error::Error for GifDecodeError {}
