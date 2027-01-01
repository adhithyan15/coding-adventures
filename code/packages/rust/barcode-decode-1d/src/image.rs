//! # Pixels in, one line of samples out
//!
//! A camera gives us a two-dimensional picture, but a 1D barcode carries all of
//! its information along one direction. So the decoder never looks at the whole
//! picture: it cuts it into a few dozen **scanlines** and reads each one, the
//! way a supermarket laser does.
//!
//! ```text
//!   ||| || ||||  |
//!   ||| || ||||  |   <- one scanline: 0 0 0 255 255 0 ...
//! --|||-||-||||--|--
//!   ||| || ||||  |
//! ```
//!
//! That is why the work per frame grows with `scanlines x line length` and not
//! with the number of pixels.

use alloc::vec::Vec;

/// A borrowed 8-bit grayscale picture: `0` is black, `255` is white.
///
/// `stride` is the distance in bytes from the start of one row to the start of
/// the next. Camera buffers often pad rows, so it may exceed `width`.
#[derive(Clone, Copy, Debug)]
pub struct GrayImage<'a> {
    /// At least `(height - 1) * stride + width` bytes.
    pub data: &'a [u8],
    /// Pixels per row.
    pub width: usize,
    /// Number of rows.
    pub height: usize,
    /// Bytes per row, `>= width`.
    pub stride: usize,
}

/// Which way a scanline runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// Along a row: reads a barcode whose bars are vertical.
    Horizontal,
    /// Along a column: reads a barcode that has been turned a quarter circle.
    Vertical,
}

/// Rows (or columns) averaged on each side of a scanline.
///
/// Averaging five parallel samples cuts random noise by more than half. The
/// bars are long compared with five pixels, so it does not blur them unless the
/// code is badly tilted.
pub(crate) const BAND_RADIUS: usize = 2;

impl GrayImage<'_> {
    /// Copy the scanline at row or column `position` into `out`.
    ///
    /// The image must already have been validated (see `validate` in the crate
    /// root); indices here are then always in range.
    pub(crate) fn sample_line(&self, orientation: Orientation, position: usize, out: &mut Vec<u8>) {
        let (length, across) = match orientation {
            Orientation::Horizontal => (self.width, self.height),
            Orientation::Vertical => (self.height, self.width),
        };
        let first = position.saturating_sub(BAND_RADIUS);
        let last = (position + BAND_RADIUS).min(across - 1);
        let count = (last - first + 1) as u32;

        out.clear();
        out.extend((0..length).map(|along| {
            let sum: u32 = (first..=last)
                .map(|cross| {
                    let index = match orientation {
                        Orientation::Horizontal => cross * self.stride + along,
                        Orientation::Vertical => along * self.stride + cross,
                    };
                    u32::from(self.data[index])
                })
                .sum();
            ((sum + count / 2) / count) as u8
        }));
    }
}
