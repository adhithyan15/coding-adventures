//! The codec adapters: what each passes to its decoder and what it keeps of
//! the answer.
//!
//! The dangerous loss is the damage flag. A hardened decoder returns a picture
//! for a truncated file, as a browser does, and says that it did; an adapter
//! that forgets to repeat it has turned that into a silent accept (CWE-252).
//! The two JPEG flags are tested one at a time, so neither can be dropped.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use image_codec_jpeg::{decode_jpeg_detailed, encode_jpeg, DecodeLimits};
use image_oracle::{CodecUnderTest, Refusal};
use support::{gif, picture, At, Shelf};
use toy_gallery::app::{ingest, GalleryLimits, IngestError, Upload};
use toy_gallery::codecs::{Gif, Jpeg, Png, MAX_ADAPTER_PIXELS};

const JPEG: Jpeg = Jpeg {
    max_pixels: 1 << 26,
};

/// An intact 16 x 16 file.
fn intact() -> Vec<u8> {
    encode_jpeg(&picture(16, 16))
}

/// Ends early: only the end-of-image marker is missing.
fn truncated() -> Vec<u8> {
    let mut file = intact();
    file.truncate(file.len() - 2);
    file
}

/// Whole, with two stray bytes before the first marker after SOI.
fn corrupt() -> Vec<u8> {
    let mut file = intact();
    file.splice(2..2, [0x00, 0x12]);
    file
}

#[test]
fn cwe_252_the_jpeg_adapter_repeats_each_damage_warning() {
    // (file, truncated, corrupt), checked against the decoder itself so that
    // each file really isolates one flag.
    for (file, short, bad) in [
        (intact(), false, false),
        (truncated(), true, false),
        (corrupt(), false, true),
    ] {
        let warnings = decode_jpeg_detailed(&file, &DecodeLimits::default())
            .unwrap()
            .warnings;
        assert_eq!((warnings.truncated, warnings.corrupt), (short, bad));
        assert_eq!(JPEG.decode(&file).unwrap().damaged, short || bad);
    }
}

#[test]
fn cwe_252_a_truncated_jpeg_is_never_posted() {
    let upload = Upload {
        name: "a.jpg",
        caption: "",
        bytes: &truncated(),
    };
    let result = ingest(
        &mut Shelf::default(),
        &At(0),
        &[&JPEG],
        &GalleryLimits::default(),
        &upload,
    );
    assert_eq!(result.unwrap_err(), IngestError::Damaged);
}

/// Both decoders stop at 4096 x 4096 unless told otherwise. A caller may allow
/// more, for camera photographs, and a refusal there would read as a decoder
/// bug.
#[test]
fn the_adapter_limit_reaches_the_jpeg_and_gif_decoders() {
    // A JPEG that declares one column over the default. It has data for a few
    // blocks only, so it decodes as truncated.
    let mut file = intact();
    let sof = file.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    file[sof + 5..sof + 9].copy_from_slice(&[0x10, 0x00, 0x10, 0x01]);
    assert!(image_codec_jpeg::decode_jpeg(&file).is_err());
    let decoded = JPEG.decode(&file).unwrap();
    assert_eq!((decoded.image.width, decoded.image.height), (4097, 4096));
    assert!(decoded.damaged);

    // A GIF whose screen, not its picture, is over the default.
    let mut file = gif(1, 1, 7);
    file[6..10].copy_from_slice(&[0x01, 0x10, 0x00, 0x10]);
    assert!(image_codec_gif::decode_gif(&file).is_err());
    let adapter = Gif {
        max_pixels: 1 << 26,
    };
    assert_eq!(adapter.decode(&file).unwrap().image.width, 4097);
}

/// A caller cannot ask an adapter for more than its ceiling.
#[test]
fn cwe_789_an_unbounded_pixel_limit_is_clamped() {
    let jpeg = Jpeg {
        max_pixels: u64::MAX,
    };
    let any_gif = Gif {
        max_pixels: u64::MAX,
    };
    let png = Png {
        max_pixels: u64::MAX,
    };
    assert_eq!(MAX_ADAPTER_PIXELS, 1 << 26);
    // Each file declares `width` x `height` and holds almost no data. The first
    // size is one column over the ceiling: small enough that an adapter without
    // the clamp decodes it and fails this test, instead of being killed by the
    // second.
    for (width, height) in [(8193u16, 8192u16), (u16::MAX, u16::MAX)] {
        let mut jpeg_file = intact();
        let sof = jpeg_file
            .windows(2)
            .position(|w| w == [0xFF, 0xC0])
            .unwrap();
        jpeg_file[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
        jpeg_file[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
        let mut gif_file = gif(1, 1, 7);
        gif_file[6..8].copy_from_slice(&width.to_le_bytes());
        gif_file[8..10].copy_from_slice(&height.to_le_bytes());
        // A PNG signature and `IHDR`, with no pixel data at all.
        let mut png_file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png_file.extend_from_slice(&u32::from(width).to_be_bytes());
        png_file.extend_from_slice(&u32::from(height).to_be_bytes());
        png_file.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        for (codec, file) in [
            (&jpeg as &dyn CodecUnderTest, jpeg_file),
            (&any_gif, gif_file),
            (&png, png_file),
        ] {
            let refusal = codec.decode(&file).err();
            assert_eq!(
                refusal,
                Some(Refusal::new("declared size over the gallery limit")),
                "{:?} {width}x{height}",
                codec.format()
            );
        }
    }
}
