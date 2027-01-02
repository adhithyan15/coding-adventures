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

/// One component's sampling factors, each 1 to 4: how many of its blocks an
/// MCU holds across and down.
///
/// | luma, with 1x1 chroma | name  |
/// |-----------------------|-------|
/// | 1 x 1                 | 4:4:4 |
/// | 2 x 1                 | 4:2:2 |
/// | 1 x 2                 | 4:4:0 |
/// | 2 x 2                 | 4:2:0 |
/// | 4 x 1                 | 4:1:1 |
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sampling {
    pub(crate) h: usize,
    pub(crate) v: usize,
}

impl Sampling {
    /// Read a sampling byte `H << 4 | V`.
    pub(crate) fn from_byte(byte: u8) -> Option<Self> {
        let (h, v) = (usize::from(byte >> 4), usize::from(byte & 0x0F));
        let supported = (1..=4).contains(&h) && (1..=4).contains(&v);
        supported.then_some(Self { h, v })
    }
}

/// The largest factor in each direction: the size of an MCU in blocks of
/// pixels. Every component's factor must divide it (libjpeg has no upsampler
/// for fractions), and an MCU may hold at most ten blocks (T.81 B.2.3).
pub(crate) fn mcu_shape(components: &[Sampling]) -> Option<Sampling> {
    let max = Sampling {
        h: components.iter().map(|c| c.h).max()?,
        v: components.iter().map(|c| c.v).max()?,
    };
    let whole = components
        .iter()
        .all(|c| max.h.checked_rem(c.h) == Some(0) && max.v.checked_rem(c.v) == Some(0));
    let blocks = components
        .iter()
        .fold(0usize, |sum, c| sum.saturating_add(c.h.saturating_mul(c.v)));
    (whole && blocks <= 10).then_some(max)
}

/// The sizes of everything the decoder allocates for one frame.
///
/// An MCU (minimum coded unit) covers `8 max.h x 8 max.v` pixels. Each
/// component's plane is padded to whole MCUs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) max: Sampling,
    pub(crate) mcus_wide: usize,
    pub(crate) mcus_tall: usize,
    /// Bytes of RGBA output: `width * height * 4`.
    pub(crate) rgba_len: usize,
}

impl FrameLayout {
    /// Samples in the plane of a component with these factors.
    pub(crate) fn plane_len(&self, component: Sampling) -> usize {
        self.mcus_wide
            .saturating_mul(component.h)
            .saturating_mul(self.mcus_tall)
            .saturating_mul(component.v)
            .saturating_mul(64)
    }

    /// Check a frame's claimed size and compute its buffer sizes.
    ///
    /// The dimensions are the 16-bit fields of SOF0, neither zero.
    pub(crate) fn plan(
        width: u16,
        height: u16,
        max: Sampling,
        limits: &DecodeLimits,
    ) -> Result<Self, JpegError> {
        let largest = u64::try_from(isize::MAX).unwrap_or(u64::MAX);
        Self::plan_in(width, height, max, limits, largest)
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
        max: Sampling,
        limits: &DecodeLimits,
        max_alloc: u64,
    ) -> Result<Self, JpegError> {
        let (w, h) = (u64::from(width), u64::from(height));
        let too_many = JpegError::TooManyPixels {
            width: width.into(),
            height: height.into(),
            limit: limits.max_pixels,
        };
        let pixels = w.saturating_mul(h);
        if pixels > u64::try_from(limits.max_pixels).unwrap_or(u64::MAX) {
            return Err(too_many);
        }
        let rgba_len = pixels.saturating_mul(4);
        if rgba_len > max_alloc {
            return Err(JpegError::SizeOverflow);
        }

        // An MCU is 8 to 32 pixels across, so these cannot fail.
        let mcus = |length: u64, factor: usize| {
            let side = u64::try_from(factor).unwrap_or(1).saturating_mul(8);
            usize::try_from(length.div_ceil(side.max(1))).map_err(|_| JpegError::SizeOverflow)
        };
        Ok(Self {
            width: width.into(),
            height: height.into(),
            max,
            mcus_wide: mcus(w, max.h)?,
            mcus_tall: mcus(h, max.v)?,
            rgba_len: usize::try_from(rgba_len).map_err(|_| JpegError::SizeOverflow)?,
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]
mod proofs;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division_remainder_used
)]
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
    fn sampling_factors_are_1_to_4() {
        let accepted = (0..=u8::MAX).filter_map(Sampling::from_byte).count();
        assert_eq!(accepted, 16);
        assert_eq!(Sampling::from_byte(0x41), Some(Sampling { h: 4, v: 1 }));
    }

    #[test]
    fn an_mcu_needs_whole_ratios_and_at_most_ten_blocks() {
        let shape = |bytes: &[u8]| {
            let components: Vec<Sampling> = bytes
                .iter()
                .filter_map(|&b| Sampling::from_byte(b))
                .collect();
            mcu_shape(&components).map(|s| (s.h, s.v))
        };
        assert_eq!(shape(&[0x22, 0x11, 0x11]), Some((2, 2)));
        assert_eq!(shape(&[0x42, 0x11, 0x11]), Some((4, 2)));
        assert_eq!(shape(&[0x11, 0x22, 0x22]), Some((2, 2)));
        assert_eq!(shape(&[0x31, 0x21, 0x11]), None); // 3/2
        assert_eq!(shape(&[0x44, 0x11, 0x11]), None); // 18 blocks
        assert_eq!(shape(&[0x22, 0x22, 0x22]), None); // 12 blocks
        assert_eq!(shape(&[]), None);
    }

    #[test]
    fn a_small_frame_is_padded_to_whole_mcus() {
        let frame = FrameLayout::plan(10, 3, S444, &capped(64)).unwrap();
        assert_eq!((frame.mcus_wide, frame.mcus_tall), (2, 1));
        assert_eq!((frame.plane_len(S444), frame.rgba_len), (128, 120));

        let frame = FrameLayout::plan(17, 16, S420, &capped(1024)).unwrap();
        assert_eq!((frame.mcus_wide, frame.mcus_tall), (2, 1));
        assert_eq!((frame.plane_len(S420), frame.plane_len(S444)), (512, 128));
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
        assert!(fits.plane_len(S420) as u64 <= max && fits.rgba_len as u64 <= max);
    }

    /// Exhaustive check of the size bounds under the default cap.
    ///
    /// For a fixed width every size grows with the height, so checking the
    /// tallest accepted height for each of the 65535 widths covers every
    /// frame a SOF0 segment can state.
    #[test]
    fn default_cap_bounds_every_frame_sof0_can_state() {
        let limits = DecodeLimits::default();
        let largest = Sampling { h: 4, v: 4 };
        for width in 1..=u16::MAX {
            let tallest =
                (limits.max_pixels / usize::from(width)).min(usize::from(u16::MAX)) as u16;
            let frame = FrameLayout::plan(width, tallest, largest, &limits).unwrap();
            assert!(frame.rgba_len <= 4 * limits.max_pixels, "{width}");
            assert!(
                frame.plane_len(largest) <= limits.max_pixels + 31 * 65536 + 1024,
                "{width}"
            );
            if tallest < u16::MAX {
                let over = FrameLayout::plan(width, tallest + 1, largest, &limits);
                assert!(over.is_err(), "{width}");
            }
        }
    }
}
