// # limits.rs — how big a frame the decoder is willing to believe
//
// A JPEG's SOF0 segment states the image size in two 16-bit numbers. Nothing
// ties those numbers to the amount of data that follows: a 107-byte file can
// claim 65535 x 65535 pixels, which is about 17 GiB of RGBA. Rust aborts the
// whole process when an allocation that large fails, so the decoder has to
// judge the claim *before* it sizes anything from it.
//
// This module is that judgement, kept as pure arithmetic with no I/O:
//
// ```text
//   SOF0 width, height ──► FrameLayout::plan(limits) ──► every buffer size
//                                   │
//                                   └──► Err: over the cap, or unaddressable
// ```
//
// A `FrameLayout` can only be made by `plan`, so holding one is proof that
// the checks ran.

use crate::error::JpegError;

/// The default pixel cap: 4096 x 4096, the same limit the GIF decoder (IC07)
/// applies.
const DEFAULT_MAX_PIXELS: usize = 4096 * 4096;

/// The default input cap, 64 MiB. A 4096 x 4096 photograph saved at the
/// highest quality is well under it.
const DEFAULT_MAX_INPUT_BYTES: usize = 64 << 20;

/// Resource limits a caller places on decoding untrusted bytes.
///
/// ```
/// use image_codec_jpeg::{decode_jpeg_with_limits, encode_jpeg, DecodeLimits};
/// use pixel_container::PixelContainer;
///
/// let jpeg = encode_jpeg(&PixelContainer::new(16, 16));
/// let thumbnails_only = DecodeLimits {
///     max_pixels: 64,
///     ..DecodeLimits::default()
/// };
/// assert!(decode_jpeg_with_limits(&jpeg, &thumbnails_only).is_err());
/// assert!(decode_jpeg_with_limits(&jpeg, &DecodeLimits::default()).is_ok());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    /// Largest `width * height` a frame may declare.
    pub max_pixels: usize,
    /// Largest file, in bytes, the decoder will look at.
    pub max_input_bytes: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_pixels: DEFAULT_MAX_PIXELS,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
        }
    }
}

/// How the luma plane is sampled relative to chroma. Each factor is 1 or 2;
/// the two chroma components are always 1x1.
///
/// | h x v | name  |
/// |-------|-------|
/// | 1 x 1 | 4:4:4 |
/// | 2 x 1 | 4:2:2 |
/// | 1 x 2 | 4:4:0 |
/// | 2 x 2 | 4:2:0 |
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sampling {
    pub(crate) h: usize,
    pub(crate) v: usize,
}

impl Sampling {
    /// Accept the two sampling bytes of the four supported layouts.
    pub(crate) fn from_bytes(luma: u8, cb: u8, cr: u8) -> Option<Self> {
        let (h, v) = (usize::from(luma >> 4), usize::from(luma & 0x0F));
        let supported = matches!(h, 1 | 2) && matches!(v, 1 | 2) && cb == 0x11 && cr == 0x11;
        supported.then_some(Self { h, v })
    }
}

/// The sizes of everything the decoder allocates for one frame.
///
/// An MCU (minimum coded unit) covers `8h x 8v` pixels and holds `h * v`
/// luma blocks and one block of each chroma component. The planes are padded
/// to whole MCUs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) sampling: Sampling,
    pub(crate) mcus_wide: usize,
    pub(crate) mcus_tall: usize,
    /// Samples in the luma plane.
    pub(crate) luma_len: usize,
    /// Samples in each chroma plane.
    pub(crate) chroma_len: usize,
    /// Bytes of RGBA output: `width * height * 4`.
    pub(crate) rgba_len: usize,
    /// The fewest scan bytes that could hold every block: one DC code and
    /// one AC code, a bit each at the least.
    pub(crate) min_scan_bytes: usize,
}

impl FrameLayout {
    /// Check a frame's claimed size and compute its buffer sizes.
    ///
    /// The dimensions are the 16-bit fields of SOF0, neither zero.
    pub(crate) fn plan(
        width: u16,
        height: u16,
        sampling: Sampling,
        limits: &DecodeLimits,
    ) -> Result<Self, JpegError> {
        Self::plan_in(width, height, sampling, limits, isize::MAX as u64)
    }

    /// [`plan`](Self::plan) for a target whose largest allocation is
    /// `max_alloc` bytes, so that the 32-bit rule can be tested anywhere.
    ///
    /// The sums are done in `u64`, where 16-bit dimensions cannot overflow.
    /// Only RGBA needs comparing with `max_alloc`: whenever it fits, so does
    /// every plane (proved with the bit-blaster in this module's tests).
    fn plan_in(
        width: u16,
        height: u16,
        sampling: Sampling,
        limits: &DecodeLimits,
        max_alloc: u64,
    ) -> Result<Self, JpegError> {
        let (w, h) = (u64::from(width), u64::from(height));
        let pixels = w * h;
        if pixels > limits.max_pixels as u64 {
            return Err(JpegError::TooManyPixels {
                width: width.into(),
                height: height.into(),
                limit: limits.max_pixels,
            });
        }
        let rgba_len = pixels * 4;
        if rgba_len > max_alloc {
            return Err(JpegError::SizeOverflow);
        }

        let mcus_wide = w.div_ceil(8 * sampling.h as u64);
        let mcus_tall = h.div_ceil(8 * sampling.v as u64);
        let mcus = mcus_wide * mcus_tall;
        let luma_blocks = (sampling.h * sampling.v) as u64;
        let min_scan_bytes = (mcus * (luma_blocks + 2) * 2).div_ceil(8);

        // Every value is at most `max_alloc`, so the casts are exact.
        Ok(Self {
            width: width.into(),
            height: height.into(),
            sampling,
            mcus_wide: mcus_wide as usize,
            mcus_tall: mcus_tall as usize,
            luma_len: (mcus * luma_blocks * 64) as usize,
            chroma_len: (mcus * 64) as usize,
            rgba_len: rgba_len as usize,
            min_scan_bytes: min_scan_bytes as usize,
        })
    }
}

#[cfg(test)]
mod proofs;

#[cfg(test)]
mod tests {
    use super::*;

    const S444: Sampling = Sampling { h: 1, v: 1 };
    const S420: Sampling = Sampling { h: 2, v: 2 };

    fn capped(max_pixels: usize) -> DecodeLimits {
        DecodeLimits {
            max_pixels,
            ..DecodeLimits::default()
        }
    }

    #[test]
    fn default_caps() {
        let limits = DecodeLimits::default();
        // The same pixel cap as the GIF decoder.
        assert_eq!(limits.max_pixels, 4096 * 4096);
        assert_eq!(limits.max_input_bytes, 64 * 1024 * 1024);
    }

    #[test]
    fn only_four_sampling_layouts_are_accepted() {
        let mut accepted = Vec::new();
        for luma in 0..=u8::MAX {
            if Sampling::from_bytes(luma, 0x11, 0x11).is_some() {
                accepted.push(luma);
            }
            // Chroma must be 1x1, in both components.
            if luma != 0x11 {
                assert_eq!(Sampling::from_bytes(0x22, luma, 0x11), None);
                assert_eq!(Sampling::from_bytes(0x22, 0x11, luma), None);
            }
        }
        assert_eq!(accepted, [0x11, 0x12, 0x21, 0x22]);
    }

    #[test]
    fn a_small_frame_is_padded_to_whole_mcus() {
        let frame = FrameLayout::plan(10, 3, S444, &capped(64)).unwrap();
        assert_eq!((frame.mcus_wide, frame.mcus_tall), (2, 1));
        assert_eq!((frame.luma_len, frame.chroma_len), (128, 128));
        assert_eq!((frame.rgba_len, frame.min_scan_bytes), (120, 2));

        let frame = FrameLayout::plan(17, 16, S420, &capped(1024)).unwrap();
        assert_eq!((frame.mcus_wide, frame.mcus_tall), (2, 1));
        assert_eq!((frame.luma_len, frame.chroma_len), (512, 128));
        assert_eq!((frame.rgba_len, frame.min_scan_bytes), (1088, 3));
    }

    #[test]
    fn the_pixel_cap_is_inclusive() {
        for (width, ok) in [(63, true), (64, true), (65, false)] {
            let plan = FrameLayout::plan(width, 1, S444, &capped(64));
            assert_eq!(plan.is_ok(), ok, "{width}");
        }
        assert_eq!(
            FrameLayout::plan(1, 1, S444, &capped(0)),
            Err(JpegError::TooManyPixels {
                width: 1,
                height: 1,
                limit: 0
            })
        );
    }

    /// A 32-bit target cannot allocate the RGBA of a frame this large even
    /// if the caller allows the pixels.
    #[test]
    fn a_frame_too_large_for_the_address_space_is_refused() {
        let unlimited = capped(usize::MAX);
        let max = i32::MAX as u64;
        // 4 * 32768 * 16384 is exactly one byte past i32::MAX.
        assert_eq!(
            FrameLayout::plan_in(32768, 16384, S420, &unlimited, max),
            Err(JpegError::SizeOverflow)
        );
        let fits = FrameLayout::plan_in(32768, 16383, S420, &unlimited, max).unwrap();
        assert!(fits.luma_len as u64 <= max && fits.rgba_len as u64 <= max);
    }

    /// Exhaustive check of the size bounds under the default cap.
    ///
    /// For a fixed width every size grows with the height, so checking the
    /// tallest accepted height for each of the 65535 widths covers every
    /// frame a SOF0 segment can state.
    #[test]
    fn default_cap_bounds_every_frame_sof0_can_state() {
        let limits = DecodeLimits::default();
        for width in 1..=u16::MAX {
            let tallest =
                (limits.max_pixels / usize::from(width)).min(usize::from(u16::MAX)) as u16;
            for sampling in [S444, S420] {
                let frame = FrameLayout::plan(width, tallest, sampling, &limits).unwrap();
                assert!(frame.rgba_len <= 4 * limits.max_pixels, "{width}");
                assert!(
                    frame.luma_len <= limits.max_pixels + 15 * 65536 + 256,
                    "{width}"
                );
                assert!(frame.chroma_len <= frame.luma_len, "{width}");
                if tallest < u16::MAX {
                    let over = FrameLayout::plan(width, tallest + 1, sampling, &limits);
                    assert!(over.is_err(), "{width}");
                }
            }
        }
    }
}
