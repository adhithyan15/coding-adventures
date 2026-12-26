//! GIF file parser: reads GIF87a and GIF89a streams into a pixel buffer.
//!
//! The parser follows the block structure defined in the IC07 spec:
//!
//! ```text
//! Header (6 bytes) → LSD (7 bytes) → [GCT] → {Block}* → Trailer (0x3B)
//!
//! Block introducers:
//!   0x2C → Image Descriptor (+ optional LCT + image data)
//!   0x21 → Extension (followed by label byte)
//!   0x3B → Trailer (stop)
//! ```
//!
//! This module focuses on decoding the *first* image frame.  Subsequent
//! Image Descriptors (animation frames) are detected and trigger an error.

use pixel_container::PixelContainer;

use crate::error::GifDecodeError as Error;
use crate::{lzw, DecodeLimits, LzwError};

// ─── Public entry points ───────────────────────────────────────────────────────

/// Decode a GIF byte stream into an RGBA8 `PixelContainer`, within the
/// default [`DecodeLimits`].
///
/// Returns the first (only, for static GIFs) frame, placed on the logical
/// screen (canvas). The canvas grows if the frame reaches past it, as
/// browsers and Pillow do; canvas pixels the frame does not cover are
/// transparent.
/// Transparent pixels (via Graphic Control Extension) have alpha = 0;
/// all other frame pixels have alpha = 255.
///
/// # Errors
///
/// Returns [`GifDecodeError`](crate::GifDecodeError) for data that is not a
/// GIF, animated GIFs, images with no pixels, input or images over the limits,
/// refused allocations, and malformed or truncated data.
pub fn try_decode_gif(bytes: &[u8]) -> Result<PixelContainer, Error> {
    try_decode_gif_with_limits(bytes, &DecodeLimits::default())
}

/// [`try_decode_gif`] with the caller's limits.
///
/// Every value is allowed. Zero refuses everything; `usize::MAX` leaves only
/// what the format and the machine allow (a refused allocation is still a
/// typed error).
///
/// # Errors
///
/// As [`try_decode_gif`].
pub fn try_decode_gif_with_limits(
    bytes: &[u8],
    limits: &DecodeLimits,
) -> Result<PixelContainer, Error> {
    try_decode_gif_counting(bytes, limits).map(|(image, _)| image)
}

/// [`try_decode_gif_with_limits`], also returning the number of LZW codes
/// read: the decoder's unit of work, for budgets and complexity tests.
///
/// # Errors
///
/// As [`try_decode_gif`].
pub fn try_decode_gif_counting(
    bytes: &[u8],
    limits: &DecodeLimits,
) -> Result<(PixelContainer, u64), Error> {
    if bytes.len() > limits.max_input_bytes {
        return Err(Error::InputTooLarge {
            len: bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    Parser {
        data: bytes,
        pos: 0,
        max_pixels: limits.max_pixels,
        codes: 0,
    }
    .parse()
}

// ─── Internal parser ──────────────────────────────────────────────────────────

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    max_pixels: usize,
    /// LZW codes read so far.
    codes: u64,
}

impl<'a> Parser<'a> {
    // ── Byte-level helpers ────────────────────────────────────────────────────

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_byte(&mut self) -> Result<u8, Error> {
        let &[byte] = self.read_array()?;
        Ok(byte)
    }

    fn read_u16_le(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(*self.read_array()?))
    }

    fn read_array<const N: usize>(&mut self) -> Result<&'a [u8; N], Error> {
        let (array, _) = self
            .data
            .get(self.pos..)
            .and_then(<[u8]>::split_first_chunk)
            .ok_or(Error::UnexpectedEnd)?;
        self.pos = self.pos.saturating_add(N);
        Ok(array)
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let slice = self
            .data
            .get(self.pos..)
            .and_then(|rest| rest.get(..n))
            .ok_or(Error::UnexpectedEnd)?;
        self.pos = self.pos.saturating_add(n);
        Ok(slice)
    }

    /// Hand every sub-block at the current position to `each`, stopping after
    /// the zero-length terminator.
    fn sub_blocks(
        &mut self,
        mut each: impl FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        loop {
            let len = usize::from(self.read_byte()?);
            if len == 0 {
                return Ok(());
            }
            each(self.read_bytes(len)?)?;
        }
    }

    /// Read `2^(field + 1)` RGB triples, `field` being the low three bits.
    fn read_color_table(&mut self, packed: u8) -> Result<Vec<(u8, u8, u8)>, Error> {
        let count = 2usize.wrapping_shl(u32::from(packed & 0x07));
        let bytes = self.read_bytes(count.saturating_mul(3))?;
        let (triples, _) = bytes.as_chunks::<3>();
        Ok(triples.iter().map(|&[r, g, b]| (r, g, b)).collect())
    }

    // ── Main parse loop ───────────────────────────────────────────────────────

    fn parse(mut self) -> Result<(PixelContainer, u64), Error> {
        // ── Header ──
        if self.remaining() < 6 {
            return Err(Error::TooShort);
        }
        if self.read_bytes(3)? != b"GIF" {
            return Err(Error::NotGif);
        }
        let version = *self.read_array::<3>()?;
        if &version != b"87a" && &version != b"89a" {
            return Err(Error::UnknownVersion(version));
        }

        // ── Logical Screen Descriptor ──
        if self.remaining() < 7 {
            return Err(Error::TruncatedHeader);
        }
        let screen_w = u32::from(self.read_u16_le()?);
        let screen_h = u32::from(self.read_u16_le()?);
        let packed = self.read_byte()?;
        let _bg_color_index = self.read_byte()?;
        let _pixel_aspect = self.read_byte()?;

        // ── Global Color Table ──
        let global_ct = if packed & 0x80 != 0 {
            self.read_color_table(packed)?
        } else {
            Vec::new()
        };

        // ── Pending Graphic Control Extension ──
        let mut transparent: Option<u8> = None;

        // ── Block scanning loop ──
        let mut result: Option<PixelContainer> = None;

        loop {
            let introducer = self.read_byte()?;
            match introducer {
                // Trailer — end of file.
                0x3B => break,
                0x21 => {
                    // Extension block: a label, then sub-blocks.
                    if self.read_byte()? == 0xF9 {
                        // Graphic Control Extension: GIF89a fixes its shape.
                        let &[size, flags, _, _, index, end] = self.read_array()?;
                        if size != 4 || end != 0 {
                            return Err(Error::GraphicControl);
                        }
                        transparent = (flags & 0x01 != 0).then_some(index);
                    } else {
                        // Application, Comment, Plain Text and unknown
                        // extensions: skip.
                        self.sub_blocks(|_| Ok(()))?;
                    }
                }
                0x2C => {
                    if result.is_some() {
                        return Err(Error::Animated);
                    }
                    let screen = (screen_w, screen_h);
                    result = Some(self.parse_image(screen, &global_ct, transparent)?);
                    transparent = None;
                }
                other => {
                    return Err(Error::UnknownBlock {
                        introducer: other,
                        offset: self.pos.saturating_sub(1),
                    });
                }
            }
        }

        let image = result.ok_or(Error::NoImage)?;
        Ok((image, self.codes))
    }

    /// The pixel count of a `width` x `height` area, if within the limit.
    fn pixels(&self, width: u32, height: u32) -> Result<usize, Error> {
        u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|count| usize::try_from(count).ok())
            .filter(|&count| count <= self.max_pixels)
            .ok_or(Error::TooManyPixels {
                width,
                height,
                limit: self.max_pixels,
            })
    }

    /// Everything after an Image Separator: descriptor, table and pixels.
    fn parse_image(
        &mut self,
        (screen_w, screen_h): (u32, u32),
        global_ct: &[(u8, u8, u8)],
        transparent: Option<u8>,
    ) -> Result<PixelContainer, Error> {
        let left = u32::from(self.read_u16_le()?);
        let top = u32::from(self.read_u16_le()?);
        let width = u32::from(self.read_u16_le()?);
        let height = u32::from(self.read_u16_le()?);

        // Both sizes are checked before anything is allocated. Pillow and
        // giflib refuse an image with no pixels; so do we.
        if width == 0 || height == 0 {
            return Err(Error::ZeroDimension { width, height });
        }
        let pixel_count = self.pixels(width, height)?;
        // At most 2 * 65535 per side.
        let canvas_w = screen_w.max(left.saturating_add(width));
        let canvas_h = screen_h.max(top.saturating_add(height));
        let canvas_count = self.pixels(canvas_w, canvas_h)?;

        let img_packed = self.read_byte()?;
        let local_ct = if img_packed & 0x80 != 0 {
            self.read_color_table(img_packed)?
        } else {
            Vec::new()
        };
        // A local table overrides the global one.
        let color_table = if local_ct.is_empty() {
            global_ct
        } else {
            &local_ct
        };

        // Image data: lzw_minimum_code_size, then sub-blocks.
        let min_code_size = self.read_byte()?;
        let mut compressed = Vec::new();
        self.sub_blocks(|block| {
            reserve(&mut compressed, block.len())?;
            compressed.extend_from_slice(block);
            Ok(())
        })?;

        // Output is capped at pixel_count (decompression bombs, CWE-409) and
        // grows with the data, never with the declared size alone.
        let (indices, codes) =
            lzw::decode(min_code_size, &compressed, pixel_count).map_err(|error| match error {
                LzwError::OutOfMemory { bytes } => Error::OutOfMemory { bytes },
                LzwError::Internal { invariant } => Error::Internal { invariant },
                other => Error::Lzw(other),
            })?;
        self.codes = codes;
        if indices.len() < pixel_count {
            return Err(Error::ShortImage {
                decoded: indices.len(),
                expected: pixel_count,
            });
        }

        // Convert palette indices to RGBA on a transparent canvas.
        let bytes = canvas_count.saturating_mul(4);
        let mut canvas = Vec::new();
        reserve(&mut canvas, bytes)?;
        canvas.resize(bytes, 0);

        // `width` is at least 1 and both fit a `usize`, as their product does.
        let row_len = usize::try_from(width).unwrap_or(usize::MAX);
        let stride = usize::try_from(canvas_w).unwrap_or(usize::MAX);
        let interlaced = img_packed & 0x40 != 0;
        let destinations = row_order(height, interlaced);
        for (row, y) in indices.chunks(row_len.max(1)).zip(destinations) {
            let start = usize::try_from(top.saturating_add(y))
                .unwrap_or(usize::MAX)
                .saturating_mul(stride)
                .saturating_add(usize::try_from(left).unwrap_or(usize::MAX))
                .saturating_mul(4);
            // The canvas holds the whole frame, so every row has its place.
            let target = canvas
                .get_mut(start..start.saturating_add(row.len().saturating_mul(4)))
                .ok_or(Error::Internal {
                    invariant: "a frame row lies inside the canvas",
                })?;
            let (target, _) = target.as_chunks_mut::<4>();
            for (pixel, &index) in target.iter_mut().zip(row) {
                // An index the table does not have (including every index
                // when there is no table) is opaque black, as Chromium's GIF
                // decoder (Wuffs) fills the unused palette entries. The
                // transparent index stays transparent wherever it points.
                let (r, g, b) = color_table
                    .get(usize::from(index))
                    .copied()
                    .unwrap_or((0, 0, 0));
                let alpha = if transparent == Some(index) { 0 } else { 255 };
                *pixel = [r, g, b, alpha];
            }
        }
        Ok(PixelContainer {
            width: canvas_w,
            height: canvas_h,
            data: canvas,
        })
    }
}

/// Make room for `additional` more bytes, or say that the machine refused
/// (CWE-789): an infallible allocation would abort the process.
fn reserve(buffer: &mut Vec<u8>, additional: usize) -> Result<(), Error> {
    buffer
        .try_reserve(additional)
        .map_err(|_| Error::OutOfMemory {
            bytes: buffer.len().saturating_add(additional),
        })
}

// ─── Interlacing ──────────────────────────────────────────────────────────────

/// The canvas row each decoded row belongs on.
///
/// GIF interlacing sends rows in 4 passes:
///   Pass 1: rows 0, 8, 16, 24, …
///   Pass 2: rows 4, 12, 20, 28, …
///   Pass 3: rows 2, 6, 10, 14, …
///   Pass 4: rows 1, 3, 5, 7, …
///
/// A progressive image is one pass over every row.
fn row_order(height: u32, interlaced: bool) -> impl Iterator<Item = u32> {
    // Each pass: (starting_row, row_step)
    let passes: &[(u32, usize)] = if interlaced {
        &[(0, 8), (4, 8), (2, 4), (1, 2)]
    } else {
        &[(0, 1)]
    };
    passes
        .iter()
        .flat_map(move |&(start, step)| (start..height).step_by(step))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_order_visits_every_row_once() {
        assert_eq!(row_order(4, false).collect::<Vec<_>>(), [0, 1, 2, 3]);
        // Height 4 has no row for pass 2.
        assert_eq!(row_order(4, true).collect::<Vec<_>>(), [0, 2, 1, 3]);
        for height in 1..40 {
            let mut rows: Vec<_> = row_order(height, true).collect();
            rows.sort_unstable();
            assert_eq!(rows, (0..height).collect::<Vec<_>>());
        }
    }
}
