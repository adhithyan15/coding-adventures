//! # print-raster
//!
//! The one pixel type between content and printer languages
//! (spec `code/specs/PRN01-print-raster-and-paint-vm-raster.md`, part A).
//!
//! A printer head is a row of tiny heaters. It is fed one row of dots at a
//! time, top to bottom, while the paper moves. So a page here comes in two
//! forms: a whole page in memory ([`Raster`]) and a page delivered row by row
//! ([`RowSource`]), which lets a small board print a label it could never hold.
//!
//! ## One bit per dot
//!
//! In the `Mono1` layout one bit is one dot, 1 meaning "mark the paper". The
//! leftmost dot is the *most* significant bit, so a row reads in the same order
//! on screen and in memory; bits past the width are always 0:
//!
//! ```text
//!   width 11:   x = 0 1 2 3 4 5 6 7 | 8 9 10
//!   byte 0 = b7 b6 b5 b4 b3 b2 b1 b0 | byte 1 = b7 b6 b5  0 0 0 0 0
//! ```
//!
//! ## What is built
//!
//! `Mono1` only. The other layouts can be *described* ([`RasterSpec`] computes
//! their row sizes) but making a raster of them is
//! [`RasterError::UnsupportedLayout`].
//!
//! ```
//! use print_raster::*;
//!
//! let spec = RasterSpec::mono(11, 2, 300);
//! let mut page = Raster::new(spec, RasterLimits::DEFAULT).unwrap();
//! page.fill_rect(9, 0, 100, 1, Pixel::Mono(true)).unwrap(); // clipped
//! assert_eq!(page.as_bytes(), [0x00, 0x60, 0x00, 0x00]);
//! assert_eq!(collect(&mut page.rows(), RasterLimits::DEFAULT).unwrap(), page);
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

#[cfg(feature = "testing")]
pub mod testing;

use alloc::vec::Vec;

/// How the bytes of one row are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelLayout {
    /// 1 bit per pixel, 1 = mark.
    Mono1,
    /// 0 = black, 255 = white.
    Gray8,
    /// r, g, b; 0,0,0 = black.
    Rgb8,
    /// c, m, y, k; 0 = no ink.
    Cmyk8,
    /// 1..=8 one-bit planes per row (black and red, say).
    Planes1 { count: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub x_dpi: u16,
    pub y_dpi: u16,
}

/// The shape of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterSpec {
    pub width: u32,
    pub height: u32,
    pub layout: PixelLayout,
    pub resolution: Resolution,
}

impl RasterSpec {
    /// A one-bit page with square dots.
    pub const fn mono(width: u32, height: u32, dpi: u16) -> Self {
        RasterSpec {
            width,
            height,
            layout: PixelLayout::Mono1,
            resolution: Resolution {
                x_dpi: dpi,
                y_dpi: dpi,
            },
        }
    }

    /// Bytes in one row.
    pub fn row_bytes(&self) -> Result<usize, RasterError> {
        let width = u64::from(self.width);
        let bytes = match self.layout {
            PixelLayout::Mono1 => width.div_ceil(8),
            PixelLayout::Gray8 => width,
            PixelLayout::Rgb8 => 3 * width,
            PixelLayout::Cmyk8 => 4 * width,
            PixelLayout::Planes1 { count } => {
                if !(1..=8).contains(&count) {
                    return Err(RasterError::BadPlaneCount);
                }
                u64::from(count) * width.div_ceil(8)
            }
        };
        usize::try_from(bytes).map_err(|_| RasterError::AllocationFailed)
    }
}

/// How large a raster may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterLimits {
    pub max_width: u32,
    pub max_height: u32,
    pub max_bytes: usize,
}

impl RasterLimits {
    pub const DEFAULT: Self = RasterLimits {
        max_width: 16_384,
        max_height: 32_768,
        max_bytes: 8 * 1024 * 1024,
    };
}

/// One pixel of any layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixel {
    Mono(bool),
    Gray(u8),
    Rgb([u8; 3]),
    Cmyk([u8; 4]),
    /// Bit n = plane n.
    Planes(u8),
}

/// How [`Raster::blit`] combines pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlitOp {
    Replace,
    /// Adds ink and never removes it.
    Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterError {
    ZeroResolution,
    BadPlaneCount,
    TooWide {
        width: u32,
        max: u32,
    },
    TooTall {
        height: u32,
        max: u32,
    },
    TooLarge {
        bytes: u64,
        max: usize,
    },
    DataLength {
        expected: u64,
        actual: usize,
    },
    PaddingBitsSet,
    RowBuffer {
        expected: usize,
        actual: usize,
    },
    WrongLayout {
        expected: PixelLayout,
        actual: PixelLayout,
    },
    UnsupportedLayout(PixelLayout),
    EndedEarly {
        rows: u32,
    },
    /// A row source had a row after the `rows` it declared.
    TooManyRows {
        rows: u32,
    },
    /// A row source failed to make a row.
    Producer(&'static str),
    AllocationFailed,
}

impl core::fmt::Display for RasterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "raster error: {self:?}")
    }
}

/// The bits from `start` up to but not including `end` of a byte, counting from
/// the most significant: `span_mask(0, 3) == 0b1110_0000`.
pub const fn span_mask(start: u8, end: u8) -> u8 {
    if start >= end || start >= 8 {
        return 0;
    }
    let from_start = 0xFFu8 >> start;
    if end >= 8 {
        from_start
    } else {
        from_start & !(0xFFu8 >> end)
    }
}

/// The mask of the bits a row of `width` dots uses in its last byte.
fn last_byte_mask(width: u32) -> u8 {
    match (width % 8) as u8 {
        0 => 0xFF,
        used => span_mask(0, used),
    }
}

/// Is any bit past `width` set in this row?
fn padding_set(row: &[u8], width: u32) -> bool {
    row.last()
        .is_some_and(|&last| last & !last_byte_mask(width) != 0)
}

/// Checks a spec against the limits and returns (bytes per row, total bytes).
/// All arithmetic is in `u64` and happens before any allocation.
fn measure(spec: &RasterSpec, limits: &RasterLimits) -> Result<(usize, usize), RasterError> {
    if spec.resolution.x_dpi == 0 || spec.resolution.y_dpi == 0 {
        return Err(RasterError::ZeroResolution);
    }
    let stride = spec.row_bytes()?;
    if spec.layout != PixelLayout::Mono1 {
        return Err(RasterError::UnsupportedLayout(spec.layout));
    }
    if spec.width > limits.max_width {
        return Err(RasterError::TooWide {
            width: spec.width,
            max: limits.max_width,
        });
    }
    if spec.height > limits.max_height {
        return Err(RasterError::TooTall {
            height: spec.height,
            max: limits.max_height,
        });
    }
    let bytes = (stride as u64).saturating_mul(u64::from(spec.height));
    match usize::try_from(bytes) {
        Ok(total) if total <= limits.max_bytes => Ok((stride, total)),
        _ => Err(RasterError::TooLarge {
            bytes,
            max: limits.max_bytes,
        }),
    }
}

/// A whole page. Its fields are private so that `data` always has exactly
/// `row bytes x height` bytes with clear padding bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    spec: RasterSpec,
    stride: usize,
    data: Vec<u8>,
}

impl Raster {
    /// A white page.
    pub fn new(spec: RasterSpec, limits: RasterLimits) -> Result<Self, RasterError> {
        let (stride, total) = measure(&spec, &limits)?;
        let mut data = Vec::new();
        data.try_reserve_exact(total)
            .map_err(|_| RasterError::AllocationFailed)?;
        data.resize(total, 0);
        Ok(Raster { spec, stride, data })
    }

    /// A page from bytes already laid out row after row.
    pub fn from_rows(
        spec: RasterSpec,
        data: Vec<u8>,
        limits: RasterLimits,
    ) -> Result<Self, RasterError> {
        let (stride, total) = measure(&spec, &limits)?;
        if data.len() != total {
            return Err(RasterError::DataLength {
                expected: total as u64,
                actual: data.len(),
            });
        }
        if stride > 0 && data.chunks(stride).any(|row| padding_set(row, spec.width)) {
            return Err(RasterError::PaddingBitsSet);
        }
        Ok(Raster { spec, stride, data })
    }

    pub fn spec(&self) -> RasterSpec {
        self.spec
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Row `y`, or `None` past the end.
    pub fn row(&self, y: u32) -> Option<&[u8]> {
        if y >= self.spec.height {
            return None;
        }
        let start = y as usize * self.stride;
        self.data.get(start..start + self.stride)
    }

    /// The byte index and bit of a dot that is on the page.
    fn locate(&self, x: i64, y: i64) -> Option<(usize, u8)> {
        let x = u32::try_from(x).ok().filter(|&x| x < self.spec.width)?;
        let y = u32::try_from(y).ok().filter(|&y| y < self.spec.height)?;
        Some((y as usize * self.stride + (x / 8) as usize, 0x80 >> (x % 8)))
    }

    pub fn get(&self, x: u32, y: u32) -> Option<Pixel> {
        let (i, bit) = self.locate(i64::from(x), i64::from(y))?;
        Some(Pixel::Mono(self.data[i] & bit != 0))
    }

    fn mono_value(&self, p: Pixel) -> Result<bool, RasterError> {
        match p {
            Pixel::Mono(on) => Ok(on),
            other => Err(RasterError::WrongLayout {
                expected: self.spec.layout,
                actual: match other {
                    Pixel::Gray(_) => PixelLayout::Gray8,
                    Pixel::Rgb(_) => PixelLayout::Rgb8,
                    Pixel::Cmyk(_) => PixelLayout::Cmyk8,
                    _ => PixelLayout::Planes1 { count: 1 },
                },
            }),
        }
    }

    fn paint(&mut self, index: usize, mask: u8, on: bool) {
        if on {
            self.data[index] |= mask;
        } else {
            self.data[index] &= !mask;
        }
    }

    /// Sets one dot. A dot off the page is silently clipped.
    pub fn set(&mut self, x: i64, y: i64, p: Pixel) -> Result<(), RasterError> {
        let on = self.mono_value(p)?;
        if let Some((i, bit)) = self.locate(x, y) {
            self.paint(i, bit, on);
        }
        Ok(())
    }

    /// Fills the part of the rectangle that is on the page. The work depends on
    /// that part only, so `w = u64::MAX` is as cheap as the page is small.
    pub fn fill_rect(
        &mut self,
        x: i64,
        y: i64,
        w: u64,
        h: u64,
        p: Pixel,
    ) -> Result<(), RasterError> {
        let on = self.mono_value(p)?;
        let (x0, x1) = clip(x, w, self.spec.width);
        let (y0, y1) = clip(y, h, self.spec.height);
        if x0 >= x1 {
            return Ok(());
        }
        let (first, last) = ((x0 / 8) as usize, ((x1 - 1) / 8) as usize);
        for row in y0..y1 {
            let base = row as usize * self.stride;
            for byte in first..=last {
                // The part of this byte between x0 and x1.
                let left = byte as u32 * 8;
                let start = x0.saturating_sub(left).min(8) as u8;
                let end = (x1 - left).min(8) as u8;
                self.paint(base + byte, span_mask(start, end), on);
            }
        }
        Ok(())
    }

    /// Copies `src` with its top-left corner at (`x`, `y`), clipped.
    pub fn blit(&mut self, src: &Raster, x: i64, y: i64, op: BlitOp) -> Result<(), RasterError> {
        if src.spec.layout != self.spec.layout {
            return Err(RasterError::WrongLayout {
                expected: self.spec.layout,
                actual: src.spec.layout,
            });
        }
        let (x0, x1) = clip(x, u64::from(src.spec.width), self.spec.width);
        let (y0, y1) = clip(y, u64::from(src.spec.height), self.spec.height);
        // A page 0 dots wide holds no bytes, so it may be billions of rows tall.
        // Walking its rows would be work for an area of nothing.
        if x0 >= x1 {
            return Ok(());
        }
        for dy in y0..y1 {
            for dx in x0..x1 {
                // `x0 >= x`, so the source position is not negative.
                let (sx, sy) = (
                    i64::from(dx).saturating_sub(x),
                    i64::from(dy).saturating_sub(y),
                );
                let Some((si, sbit)) = src.locate(sx, sy) else {
                    continue;
                };
                let on = src.data[si] & sbit != 0;
                if on || op == BlitOp::Replace {
                    if let Some((i, bit)) = self.locate(i64::from(dx), i64::from(dy)) {
                        self.paint(i, bit, on);
                    }
                }
            }
        }
        Ok(())
    }

    /// The page as a row source.
    pub fn rows(&self) -> RasterRows<'_> {
        RasterRows {
            raster: self,
            next: 0,
        }
    }
}

/// The half-open range of `start .. start + len` that lies on `0 .. size`.
fn clip(start: i64, len: u64, size: u32) -> (u32, u32) {
    let size = i64::from(size);
    let end = start.saturating_add_unsigned(len);
    (start.clamp(0, size) as u32, end.clamp(0, size) as u32)
}

/// A page delivered one row at a time. Single pass: a consumer that needs the
/// page again asks for a new source.
pub trait RowSource {
    fn spec(&self) -> RasterSpec;
    /// Writes the next row into `out`, which must be exactly
    /// `spec().row_bytes()` long. `Ok(true)` exactly `height` times, then
    /// `Ok(false)` for ever.
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError>;
}

/// [`Raster::rows`].
pub struct RasterRows<'a> {
    raster: &'a Raster,
    next: u32,
}

impl RowSource for RasterRows<'_> {
    fn spec(&self) -> RasterSpec {
        self.raster.spec
    }

    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        if out.len() != self.raster.stride {
            return Err(RasterError::RowBuffer {
                expected: self.raster.stride,
                actual: out.len(),
            });
        }
        let Some(row) = self.raster.row(self.next) else {
            return Ok(false);
        };
        out.copy_from_slice(row);
        self.next += 1;
        Ok(true)
    }
}

/// Reads a whole source into memory. It fails closed:
///
/// * a source that stops early is an error, never a short page;
/// * a source with a row past its declared height is an error, never a cut
///   page (found by exactly one extra call, into a scratch row);
/// * a row with padding bits set is refused. Rows carry no width, so this is
///   the only sign of a source wider than it claims when both widths take the
///   same number of bytes, and a source *narrower* than it claims cannot be
///   told from one with white dots on the right.
///
/// A page 0 dots wide holds no bytes, so its source is not asked for any rows.
pub fn collect(source: &mut dyn RowSource, limits: RasterLimits) -> Result<Raster, RasterError> {
    let mut page = Raster::new(source.spec(), limits)?;
    let (stride, width) = (page.stride, page.spec.width);
    if stride == 0 {
        return Ok(page);
    }
    for y in 0..page.spec.height {
        let start = y as usize * stride;
        let row = &mut page.data[start..start + stride];
        if !source.next_row(row)? {
            return Err(RasterError::EndedEarly { rows: y });
        }
        if padding_set(row, width) {
            return Err(RasterError::PaddingBitsSet);
        }
    }
    // With no rows the page is empty whatever its width, so `max_bytes` has
    // not yet been applied to a row.
    if stride > limits.max_bytes {
        return Err(RasterError::TooLarge {
            bytes: stride as u64,
            max: limits.max_bytes,
        });
    }
    let mut scratch = Vec::new();
    scratch
        .try_reserve_exact(stride)
        .map_err(|_| RasterError::AllocationFailed)?;
    scratch.resize(stride, 0);
    if source.next_row(&mut scratch)? {
        return Err(RasterError::TooManyRows {
            rows: page.spec.height,
        });
    }
    Ok(page)
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
