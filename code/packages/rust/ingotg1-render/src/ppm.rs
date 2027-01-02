//! # PPM (P6): the picture file, written and read by hand
//!
//! A PPM file is a text header followed by raw bytes, which makes it the simplest picture
//! format there is (no compression, no library):
//!
//! ```text
//!   P6            magic: "binary RGB"
//!   640 480       width and height, in decimal, separated by whitespace
//!   255           the largest channel value (8 bits)
//!   <640 * 480 * 3 bytes>   R G B for pixel 0, then pixel 1, row by row from the top
//! ```
//!
//! The header is exactly `"P6\n640 480\n255\n"`, and the raster follows at once. [`encode`]
//! turns a [`Frame`] into that file, using [`crate::colour::rgb`] for each pixel, so a pixel of
//! colour `C` is written as `(c * 85)` per channel (spec 8). [`decode`] reads the same format
//! back, so a test can check the round trip and a reader can check the file.
//!
//! ```
//! use ingotg1_render::ppm::{decode, encode};
//! use ingotg1_render::recover::{Frame, HEIGHT, WIDTH};
//!
//! let frame = Frame { colours: vec![48; WIDTH * HEIGHT] };
//! let bytes = encode(&frame);
//! assert!(bytes.starts_with(b"P6\n640 480\n255\n"));
//! let image = decode(&bytes)?;
//! assert_eq!(&image.rgb[..3], &[255, 0, 0], "colour 48 is pure red");
//! # Ok::<(), ingotg1_render::ppm::PpmError>(())
//! ```

use crate::colour::rgb;
use crate::recover::{Frame, HEIGHT, WIDTH};

/// The largest width or height [`decode`] accepts. A 65,535 x 65,535 picture is already 12 GB of
/// raster, far beyond anything this crate writes (640 x 480).
pub const MAX_SIDE: usize = 65_535;

/// A decoded P6 image: its size and its raw `RGB` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// `width * height * 3` bytes, `R G B` per pixel, row-major.
    pub rgb: Vec<u8>,
}

/// Why a byte string is not a P6 image this module can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PpmError {
    /// The first token is not `P6`.
    Magic,
    /// A header field is missing or is not a decimal number.
    Header,
    /// The maximum channel value is not 255.
    Maxval,
    /// The raster is not `width * height * 3` bytes long.
    Length {
        /// The length the header promises.
        want: usize,
        /// The length present.
        have: usize,
    },
}

impl std::fmt::Display for PpmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PpmError::Magic => write!(f, "not a P6 file"),
            PpmError::Header => write!(f, "bad P6 header"),
            PpmError::Maxval => write!(f, "P6 maxval must be 255"),
            PpmError::Length { want, have } => write!(f, "raster is {have} bytes, expected {want}"),
        }
    }
}

impl std::error::Error for PpmError {}

/// The P6 file of a frame: the header `P6`, the size, `255`, then the 640 x 480 x 3 bytes.
pub fn encode(frame: &Frame) -> Vec<u8> {
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    out.reserve(WIDTH * HEIGHT * 3);
    for &c in &frame.colours {
        out.extend_from_slice(&rgb(c));
    }
    out
}

/// Read a P6 file. Tokens are separated by ASCII whitespace; the single byte after `255` is the
/// separator before the raster.
pub fn decode(bytes: &[u8]) -> Result<Image, PpmError> {
    let mut pos = 0;
    let mut token = || -> Option<&[u8]> {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        (pos > start).then(|| &bytes[start..pos])
    };
    if token().ok_or(PpmError::Header)? != b"P6" {
        return Err(PpmError::Magic);
    }
    let mut number = || -> Result<usize, PpmError> {
        let t = token().ok_or(PpmError::Header)?;
        std::str::from_utf8(t)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(PpmError::Header)
    };
    let width = number()?;
    let height = number()?;
    if number()? != 255 {
        return Err(PpmError::Maxval);
    }
    // `pos` is now just after the maxval token; exactly one whitespace byte separates it from
    // the raster.
    let raster = bytes.get(pos + 1..).ok_or(PpmError::Header)?;
    // The header is untrusted: the product of two huge numbers must not wrap around (a debug
    // build would panic, a release build would read `4294967296 x 4294967296` as an empty
    // image). Both sides are also capped, so a lying header cannot name an absurd picture.
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(PpmError::Header);
    }
    let want = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(3))
        .ok_or(PpmError::Header)?;
    if raster.len() != want {
        return Err(PpmError::Length {
            want,
            have: raster.len(),
        });
    }
    Ok(Image {
        width,
        height,
        rgb: raster.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The header is the exact bytes of the spec, and the raster is 921,600 bytes.
    #[test]
    fn the_header_is_exact_and_the_raster_is_full_size() {
        let bytes = encode(&Frame {
            colours: vec![0; WIDTH * HEIGHT],
        });
        assert_eq!(&bytes[..15], b"P6\n640 480\n255\n");
        assert_eq!(bytes.len(), 15 + 640 * 480 * 3);
    }

    /// Encode then decode gives the same colours, channel by channel (channel = level x 85).
    #[test]
    fn a_frame_round_trips_through_the_file() {
        let colours: Vec<u8> = (0..WIDTH * HEIGHT).map(|i| (i % 64) as u8).collect();
        let image = decode(&encode(&Frame {
            colours: colours.clone(),
        }))
        .unwrap();
        assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
        for (i, &c) in colours.iter().enumerate() {
            assert_eq!(&image.rgb[3 * i..3 * i + 3], &rgb(c));
        }
    }

    /// Each kind of bad file is named by its error, not read as a picture.
    #[test]
    fn bad_files_are_refused_with_the_reason() {
        assert_eq!(decode(b"P3\n1 1\n255\n\0\0\0"), Err(PpmError::Magic));
        assert_eq!(decode(b""), Err(PpmError::Header));
        assert_eq!(decode(b"P6\n1 x\n255\n\0\0\0"), Err(PpmError::Header));
        assert_eq!(decode(b"P6\n1 1\n"), Err(PpmError::Header));
        assert_eq!(decode(b"P6\n1 1\n15\n\0\0\0"), Err(PpmError::Maxval));
        assert_eq!(
            decode(b"P6\n1 1\n255\n\0\0"),
            Err(PpmError::Length { want: 3, have: 2 })
        );
        // A header whose size overflows is refused, not wrapped (and not a panic).
        assert_eq!(
            decode(b"P6 18446744073709551615 18446744073709551615 255\n"),
            Err(PpmError::Header)
        );
        assert_eq!(
            decode(b"P6 4294967296 4294967296 255\n"),
            Err(PpmError::Header)
        );
        assert_eq!(decode(b"P6 65536 1 255\n"), Err(PpmError::Header));
        // A tiny valid file reads back.
        let tiny = decode(b"P6 2 1 255\n\x01\x02\x03\x04\x05\x06").unwrap();
        assert_eq!(tiny.rgb, vec![1, 2, 3, 4, 5, 6]);
    }

    /// Each error message names its problem.
    #[test]
    fn the_error_messages_name_the_problem() {
        assert!(PpmError::Magic.to_string().contains("P6"));
        assert!(PpmError::Header.to_string().contains("header"));
        assert!(PpmError::Maxval.to_string().contains("255"));
        assert!(PpmError::Length { want: 3, have: 2 }
            .to_string()
            .contains("expected 3"));
    }
}
