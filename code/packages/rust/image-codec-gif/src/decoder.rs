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
use crate::{lzw, MAX_PIXELS};

// ─── Public entry point ────────────────────────────────────────────────────────

/// Decode a GIF byte stream into an RGBA8 `PixelContainer`.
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
/// GIF, animated GIFs, images with no pixels or more than [`MAX_PIXELS`], and
/// malformed or truncated data.
pub fn decode_gif(bytes: &[u8]) -> Result<PixelContainer, Error> {
    Parser::new(bytes).parse()
}

// ─── Internal parser ──────────────────────────────────────────────────────────

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(data: &'a [u8]) -> Self {
        Parser { data, pos: 0 }
    }

    // ── Byte-level helpers ────────────────────────────────────────────────────

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn read_byte(&mut self) -> Result<u8, Error> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16_le(&mut self) -> Result<u16, Error> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.remaining() {
            return Err(Error::UnexpectedEnd);
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    /// Hand every sub-block at the current position to `each`, stopping after
    /// the zero-length terminator.
    fn sub_blocks(&mut self, mut each: impl FnMut(&[u8])) -> Result<(), Error> {
        loop {
            let len = self.read_byte()? as usize;
            if len == 0 {
                return Ok(());
            }
            each(self.read_bytes(len)?);
        }
    }

    /// Read `3 * count` bytes as an RGB palette.
    /// Returns a Vec of (R, G, B) triples.
    fn read_color_table(&mut self, count: usize) -> Result<Vec<(u8, u8, u8)>, Error> {
        let bytes = self.read_bytes(3 * count)?;
        Ok(bytes.chunks(3).map(|c| (c[0], c[1], c[2])).collect())
    }

    // ── Main parse loop ───────────────────────────────────────────────────────

    fn parse(&mut self) -> Result<PixelContainer, Error> {
        // ── Header ──
        if self.remaining() < 6 {
            return Err(Error::TooShort);
        }
        if self.read_bytes(3)? != b"GIF" {
            return Err(Error::NotGif);
        }
        let ver = self.read_bytes(3)?;
        if ver != b"87a" && ver != b"89a" {
            return Err(Error::UnknownVersion([ver[0], ver[1], ver[2]]));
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
            self.read_color_table(2 << (packed & 0x07))?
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
                        let block = self.read_bytes(6)?;
                        if block[0] != 4 || block[5] != 0 {
                            return Err(Error::GraphicControl);
                        }
                        transparent = (block[1] & 0x01 != 0).then_some(block[4]);
                    } else {
                        // Application, Comment, Plain Text and unknown
                        // extensions: skip.
                        self.sub_blocks(|_| ())?;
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
                        offset: self.pos - 1,
                    });
                }
            }
        }

        result.ok_or(Error::NoImage)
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
        check_pixels(width, height)?;
        // At most 2 * 65535 per side, so the sums cannot overflow.
        let canvas_w = screen_w.max(left + width);
        let canvas_h = screen_h.max(top + height);
        check_pixels(canvas_w, canvas_h)?;
        let pixel_count = width as usize * height as usize;

        let img_packed = self.read_byte()?;
        let local_ct = if img_packed & 0x80 != 0 {
            self.read_color_table(2 << (img_packed & 0x07))?
        } else {
            Vec::new()
        };
        // A local table overrides the global one.
        let color_table = if local_ct.is_empty() {
            global_ct
        } else {
            &local_ct
        };
        if color_table.is_empty() {
            return Err(Error::NoColorTable);
        }

        // Image data: lzw_minimum_code_size, then sub-blocks.
        let min_code_size = self.read_byte()?;
        let mut compressed = Vec::new();
        self.sub_blocks(|block| compressed.extend_from_slice(block))?;

        // Output is capped at pixel_count (decompression bombs, CWE-409).
        let mut indices =
            lzw::decode(min_code_size, &compressed, pixel_count).map_err(Error::Lzw)?;
        if indices.len() < pixel_count {
            return Err(Error::ShortImage {
                decoded: indices.len(),
                expected: pixel_count,
            });
        }
        if img_packed & 0x40 != 0 {
            indices = de_interlace(&indices, width as usize, height as usize);
        }

        // Convert palette indices to RGBA on a transparent canvas.
        let mut canvas = PixelContainer::new(canvas_w, canvas_h);
        for (i, &index) in indices.iter().enumerate() {
            let is_transparent = transparent == Some(index);
            let (r, g, b) = match color_table.get(usize::from(index)) {
                Some(&color) => color,
                // Real files mark transparency with an index past the table;
                // its color is never seen.
                None if is_transparent => (0, 0, 0),
                None => {
                    return Err(Error::ColorIndex {
                        index,
                        entries: color_table.len(),
                    })
                }
            };
            let x = left + (i % width as usize) as u32;
            let y = top + (i / width as usize) as u32;
            canvas.set_pixel(x, y, r, g, b, if is_transparent { 0 } else { 255 });
        }
        Ok(canvas)
    }
}

/// Refuse more than [`MAX_PIXELS`].
fn check_pixels(width: u32, height: u32) -> Result<(), Error> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS as u64 {
        return Err(Error::TooManyPixels { width, height });
    }
    Ok(())
}

// ─── De-interlacing ───────────────────────────────────────────────────────────

/// Convert interlaced pixel order to progressive (top-to-bottom) order.
///
/// GIF interlacing uses 4 passes:
///   Pass 1: rows 0, 8, 16, 24, …
///   Pass 2: rows 4, 12, 20, 28, …
///   Pass 3: rows 2, 6, 10, 14, …
///   Pass 4: rows 1, 3, 5, 7, …
///
/// The LZW-decoded data streams rows in pass order; we rearrange to
/// top-to-bottom order. `data` holds exactly `width * height` indices.
fn de_interlace(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    // Each pass: (starting_row, row_step)
    let passes: [(usize, usize); 4] = [(0, 8), (4, 8), (2, 4), (1, 2)];

    let mut result = vec![0u8; width * height];
    let mut src = 0usize;

    for (start, step) in &passes {
        let mut row = *start;
        while row < height {
            let dst_start = row * width;
            result[dst_start..dst_start + width].copy_from_slice(&data[src..src + width]);
            src += width;
            row += step;
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_bad_magic() {
        let err = decode_gif(b"PNG\x89\x0D\x0A").unwrap_err().to_string();
        assert!(err.contains("not a GIF"), "got: {}", err);
    }

    #[test]
    fn decode_bad_version() {
        let mut data = b"GIF99a".to_vec();
        data.extend_from_slice(&[0; 100]); // pad
        let err = decode_gif(&data).unwrap_err().to_string();
        assert!(err.contains("unknown version"), "got: {}", err);
    }

    #[test]
    fn decode_too_short() {
        let err = decode_gif(b"GIF").unwrap_err().to_string();
        assert!(err.contains("too short") || err.contains("truncated") || err.contains("end of data"), "got: {}", err);
    }

    #[test]
    fn de_interlace_2x4() {
        // 2 wide, 4 tall.
        // Interlaced order: pass1=row0, pass2=row2(skipped for step=8, height=4 has no row 4),
        // actually: pass1 (start=0,step=8): rows 0; pass2 (start=4,step=8): none (4>=4);
        // pass3 (start=2,step=4): row 2; pass4 (start=1,step=2): rows 1,3.
        // So interlaced data = [row0, row2, row1, row3].
        let data: Vec<u8> = vec![
            10, 11, // row 0 (pass 1)
            20, 21, // row 2 (pass 3)
            30, 31, // row 1 (pass 4)
            40, 41, // row 3 (pass 4)
        ];
        let out = de_interlace(&data, 2, 4);
        // Expected: [row0, row1, row2, row3]
        assert_eq!(out, vec![10, 11, 30, 31, 20, 21, 40, 41]);
    }
}
