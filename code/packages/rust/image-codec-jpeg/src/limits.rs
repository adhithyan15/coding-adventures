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
//                                   └──► Err: zero, over the cap, or overflow
// ```
//
// A `FrameLayout` can only be made by `plan`, so holding one is proof that
// the checks ran.

/// The default pixel cap: 4096 x 4096, the same limit the GIF decoder (IC07)
/// applies.
const DEFAULT_MAX_PIXELS: usize = 4096 * 4096;

/// Resource limits a caller places on decoding untrusted bytes.
///
/// ```
/// use image_codec_jpeg::{decode_jpeg_with_limits, encode_jpeg, DecodeLimits};
/// use pixel_container::PixelContainer;
///
/// let jpeg = encode_jpeg(&PixelContainer::new(16, 16));
/// let thumbnails_only = DecodeLimits { max_pixels: 64 };
/// assert!(decode_jpeg_with_limits(&jpeg, &thumbnails_only).is_err());
/// assert!(decode_jpeg_with_limits(&jpeg, &DecodeLimits::default()).is_ok());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    /// Largest `width * height` a frame may declare.
    pub max_pixels: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_pixels: DEFAULT_MAX_PIXELS,
        }
    }
}

/// A buffer's size in bytes, if it did not overflow and Rust can ask for it.
fn allocatable(bytes: Option<usize>) -> Option<usize> {
    bytes.filter(|&n| n <= isize::MAX as usize)
}

/// The sizes of everything the decoder allocates for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Frame width in 8x8 blocks, rounding up.
    pub(crate) blocks_wide: usize,
    /// Frame height in 8x8 blocks, rounding up.
    pub(crate) blocks_tall: usize,
    /// Samples per row of a plane: `blocks_wide * 8`.
    pub(crate) padded_width: usize,
    /// Samples in one plane, padded to whole blocks in both directions.
    pub(crate) plane_len: usize,
    /// Bytes of RGBA output: `width * height * 4`.
    pub(crate) rgba_len: usize,
}

impl FrameLayout {
    /// Check a frame's claimed size and compute its buffer sizes.
    ///
    /// The cap is on real pixels. Padding can make a plane larger than the
    /// cap, but never by more than 7 extra rows and 7 extra columns.
    pub(crate) fn plan(width: u32, height: u32, limits: &DecodeLimits) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("JPEG: zero dimensions in SOF0".to_string());
        }
        let (w, h) = (width as usize, height as usize);
        let pixels = match w.checked_mul(h) {
            Some(pixels) if pixels <= limits.max_pixels => pixels,
            _ => {
                return Err(format!(
                    "JPEG: image dimensions {width}x{height} exceed the {} pixel limit",
                    limits.max_pixels
                ))
            }
        };

        // A caller may raise the cap far enough for these to overflow, so
        // each size is checked rather than trusted to the cap. The limit is
        // in bytes and is `isize::MAX`, not `usize::MAX`: asking `vec!` for
        // more panics with "capacity overflow".
        let blocks_wide = w.div_ceil(8);
        let blocks_tall = h.div_ceil(8);
        let padded = blocks_wide.checked_mul(8).and_then(|padded_width| {
            let plane_len = padded_width.checked_mul(blocks_tall.checked_mul(8)?)?;
            // Each plane holds `f32` samples, four bytes apiece.
            allocatable(plane_len.checked_mul(std::mem::size_of::<f32>()))?;
            Some((padded_width, plane_len))
        });
        let (Some((padded_width, plane_len)), Some(rgba_len)) =
            (padded, allocatable(pixels.checked_mul(4)))
        else {
            return Err("JPEG: frame size overflows".to_string());
        };

        Ok(Self {
            width,
            height,
            blocks_wide,
            blocks_tall,
            padded_width,
            plane_len,
            rgba_len,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capped(max_pixels: usize) -> DecodeLimits {
        DecodeLimits { max_pixels }
    }

    #[test]
    fn default_cap_matches_the_gif_decoder() {
        assert_eq!(DecodeLimits::default().max_pixels, 4096 * 4096);
    }

    #[test]
    fn a_small_frame_is_padded_to_whole_blocks() {
        let frame = FrameLayout::plan(10, 3, &DecodeLimits::default()).unwrap();
        assert_eq!((frame.blocks_wide, frame.blocks_tall), (2, 1));
        assert_eq!((frame.padded_width, frame.plane_len), (16, 128));
        assert_eq!(frame.rgba_len, 120);
    }

    #[test]
    fn the_cap_is_inclusive() {
        assert!(FrameLayout::plan(8, 8, &capped(64)).is_ok());
        assert!(FrameLayout::plan(5, 13, &capped(64)).is_err());
        assert!(FrameLayout::plan(1, 1, &capped(0)).is_err());
    }

    #[test]
    fn a_raised_cap_still_cannot_overflow_the_arithmetic() {
        // u32::MAX squared fits a 64-bit usize but four times that does not;
        // on 32-bit the pixel count itself overflows. Both are errors.
        let huge = FrameLayout::plan(u32::MAX, u32::MAX, &capped(usize::MAX));
        assert!(huge.is_err(), "{huge:?}");
    }

    /// No buffer may exceed `isize::MAX` bytes: `vec!` panics on a larger
    /// request instead of failing. The shapes are built from the pointer
    /// width, so this exercises the same edges on 32-bit and 64-bit targets.
    #[test]
    fn buffers_larger_than_isize_max_bytes_are_refused() {
        let unlimited = capped(usize::MAX);
        // width = 2^(BITS/2 - 1), height near width / 2, so that
        // width * height sits just around isize::MAX / 4.
        let width = 1u32 << (usize::BITS / 2 - 1);
        let height = width / 2;

        // RGBA is exactly one byte past isize::MAX, without wrapping usize.
        assert!(FrameLayout::plan(width, height, &unlimited).is_err());
        // RGBA fits, but block padding rounds the height back up, so one
        // f32 plane does not.
        assert!(FrameLayout::plan(width, height - 1, &unlimited).is_err());
        // One whole block row fewer and every buffer fits.
        let frame = FrameLayout::plan(width, height - 8, &unlimited).unwrap();
        let largest = isize::MAX as usize;
        assert!(frame.rgba_len <= largest);
        assert!(frame.plane_len * std::mem::size_of::<f32>() <= largest);
    }

    /// Exhaustive proof of the size bounds under the default cap.
    ///
    /// For a fixed width every size grows with the height, so checking the
    /// tallest accepted height for each of the 65535 widths covers every
    /// `(width, height)` pair a SOF0 segment can express.
    #[test]
    fn default_cap_bounds_every_frame_sof0_can_state() {
        let limits = DecodeLimits::default();
        for width in 1..=u32::from(u16::MAX) {
            let tallest = (limits.max_pixels / width as usize).min(usize::from(u16::MAX)) as u32;
            let frame = FrameLayout::plan(width, tallest, &limits).unwrap();
            // Fits comfortably even where usize is 32 bits.
            assert!(frame.rgba_len <= 4 * limits.max_pixels, "{width}");
            assert!(
                frame.plane_len <= limits.max_pixels + 7 * 65536 + 64,
                "{width}"
            );
            if tallest < u32::from(u16::MAX) {
                assert!(
                    FrameLayout::plan(width, tallest + 1, &limits).is_err(),
                    "{width}"
                );
            }
        }
    }
}
