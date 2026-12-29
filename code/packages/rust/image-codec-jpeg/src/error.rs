// # error.rs — why the codec said no
//
// Every refusal is one of these variants. A caller can match on the variant
// (the contract); the display text is for people and may change.
//
// ```text
//   encoder:  EmptyImage  DimensionTooLarge  BufferLength
//   decoder:  InputTooLarge  TooManyPixels  SizeOverflow     (resources)
//             Truncated  Unsupported  Malformed              (the bytes)
// ```

use std::fmt;

/// Why the encoder or decoder refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JpegError {
    /// Encoder: a width or height of zero.
    EmptyImage { width: u32, height: u32 },
    /// Encoder: a width or height that SOF0's 16 bits cannot hold.
    DimensionTooLarge { width: u32, height: u32 },
    /// Encoder: the pixel buffer is not `width * height * 4` bytes.
    BufferLength { expected: u64, actual: usize },
    /// Decoder: the file is longer than `DecodeLimits::max_input_bytes`.
    InputTooLarge { len: usize, limit: usize },
    /// Decoder: the frame has more pixels than `DecodeLimits::max_pixels`.
    TooManyPixels {
        width: u32,
        height: u32,
        limit: usize,
    },
    /// Decoder: a buffer for this frame cannot be addressed on this target.
    SizeOverflow,
    /// The allocator refused a buffer of this many bytes. The frame is
    /// within the limits; the memory was not there.
    AllocationFailed { bytes: usize },
    /// Decoder: the data ends before the image does.
    Truncated(&'static str),
    /// Decoder: a JPEG feature this crate does not implement.
    Unsupported(String),
    /// Decoder: the bytes break the rules of ITU-T T.81.
    Malformed(String),
}

impl fmt::Display for JpegError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JPEG: ")?;
        match self {
            Self::EmptyImage { width, height } => {
                write!(f, "cannot encode an empty {width}x{height} image")
            }
            Self::DimensionTooLarge { width, height } => {
                write!(f, "{width}x{height} exceeds 65535 in a dimension")
            }
            Self::BufferLength { expected, actual } => {
                write!(
                    f,
                    "pixel buffer is {actual} bytes, the size needs {expected}"
                )
            }
            Self::InputTooLarge { len, limit } => {
                write!(f, "input of {len} bytes exceeds the {limit} byte limit")
            }
            Self::TooManyPixels {
                width,
                height,
                limit,
            } => write!(
                f,
                "image dimensions {width}x{height} exceed the {limit} pixel limit"
            ),
            Self::SizeOverflow => f.write_str("frame size overflows"),
            Self::AllocationFailed { bytes } => write!(f, "cannot allocate {bytes} bytes"),
            Self::Truncated(what) => write!(f, "truncated: {what}"),
            Self::Unsupported(what) => write!(f, "unsupported: {what}"),
            Self::Malformed(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for JpegError {}

/// Make room for `additional` more bytes, or say that there is none.
///
/// Every buffer whose size comes from the input goes through here: Rust's
/// ordinary allocation aborts the process when memory runs out, and an abort
/// cannot be handled. The buffer at least doubles when it grows, so pushing
/// stays linear, and a refusal reports the size that was asked for.
pub(crate) fn reserve(buffer: &mut Vec<u8>, additional: usize) -> Result<(), JpegError> {
    let needed = buffer.len().saturating_add(additional);
    if needed <= buffer.capacity() {
        return Ok(());
    }
    let bytes = needed.max(buffer.capacity().saturating_mul(2));
    buffer
        .try_reserve_exact(bytes.saturating_sub(buffer.len()))
        .map_err(|_| JpegError::AllocationFailed { bytes })
}

/// `len` copies of `value`, allocated fallibly.
pub(crate) fn filled(len: usize, value: u8) -> Result<Vec<u8>, JpegError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(len)
        .map_err(|_| JpegError::AllocationFailed { bytes: len })?;
    buffer.resize(len, value);
    Ok(buffer)
}

/// A [`JpegError::Malformed`] with this message.
pub(crate) fn malformed(what: impl Into<String>) -> JpegError {
    JpegError::Malformed(what.into())
}

/// A [`JpegError::Unsupported`] with this message.
pub(crate) fn unsupported(what: impl Into<String>) -> JpegError {
    JpegError::Unsupported(what.into())
}
