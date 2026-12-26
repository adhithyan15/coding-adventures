//! Every rejection is a typed error, and every limit is exact.

// Test code may panic; the library may not (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::integer_division_remainder_used
)]

mod support;

use image_codec_gif::{
    decode_gif, encode_gif, try_decode_gif, try_encode_gif, GifCodec, GifDecodeError, GifEncodeError, LzwError, 
};
use pixel_container::{ImageCodec, PixelContainer};
use support::{codes, file, image, screen, Rng};

fn solid(width: u32, height: u32) -> PixelContainer {
    let mut pixels = PixelContainer::new(width, height);
    pixels.fill(1, 2, 3, 255);
    pixels
}

// ── Encoder ──────────────────────────────────────────────────────────────────

/// The older functions and the trait have no way to report an encoder
/// refusal: they yield no file. The decoder's reason survives as text.
#[test]
fn untyped_functions_delegate_to_the_typed_ones() {
    let pixels = solid(2, 1);
    let bytes = try_encode_gif(&pixels).unwrap();
    assert_eq!(encode_gif(&pixels), bytes);
    assert_eq!(GifCodec.encode(&pixels), bytes);
    assert_eq!(decode_gif(&bytes).unwrap().data, pixels.data);
    let refused = PixelContainer::new(0, 0);
    assert!(encode_gif(&refused).is_empty());
    assert!(GifCodec.encode(&refused).is_empty());
    let message = GifDecodeError::TooShort.to_string();
    assert_eq!(decode_gif(&[]).unwrap_err(), message);
    assert_eq!(GifCodec.decode(&[]).unwrap_err(), message);
}

/// A quantized image with transparency used to match dark opaque pixels to the
/// transparent slot, which is stored as black, so they vanished.
#[test]
fn quantization_never_turns_an_opaque_pixel_transparent() {
    let mut rng = Rng::new(11);
    let mut pixels = PixelContainer::new(200, 100);
    for y in 0..100 {
        for x in 0..200 {
            let [r, g, b] = [0; 3].map(|_| rng.below(256) as u8);
            pixels.set_pixel(x, y, r, g, b, 255);
        }
    }
    for x in 0..8u8 {
        pixels.set_pixel(x.into(), 0, x & 1, x >> 1 & 1, x >> 2, 255);
    }
    pixels.set_pixel(199, 99, 9, 9, 9, 0);
    let decoded = try_decode_gif(&try_encode_gif(&pixels).unwrap()).unwrap();
    let lost: Vec<_> = (0..19_999)
        .filter(|i| decoded.pixel_at(i % 200, i / 200).3 == 0)
        .collect();
    assert_eq!(lost, Vec::<u32>::new());
    assert_eq!(decoded.pixel_at(199, 99).3, 0);
}

// ── Decoder ──────────────────────────────────────────────────────────────────

/// The frame sits on the logical screen; the rest of the screen is
/// transparent, and a frame reaching past it grows the canvas.
#[test]
fn frame_is_composed_onto_the_canvas() {
    let clear = (0, 0, 0, 0);
    let ink = (1, 1, 1, 255);
    for (screen_size, at, canvas) in [
        ((3, 3), (1, 1), (3, 3)),
        ((1, 1), (2, 2), (3, 3)),
        ((0, 0), (0, 0), (1, 1)),
        ((4, 1), (0, 2), (4, 3)),
    ] {
        let got = try_decode_gif(&file(screen_size, at, (1, 1), &[4, 1, 5])).unwrap();
        assert_eq!((got.width, got.height), canvas);
        for y in 0..canvas.1 {
            for x in 0..canvas.0 {
                let inside = (x, y) == (at.0.into(), at.1.into());
                assert_eq!(got.pixel_at(x, y), if inside { ink } else { clear });
            }
        }
    }
}

/// Each remaining variant, with the message `ImageCodec` callers see.
#[test]
fn every_rejection_has_its_variant_and_message() {
    use GifDecodeError as E;
    let one = image(1, 1, 0, 2, &codes(&[4, 1, 5]));
    let with = |tail: &[u8]| [&screen(1, 1, 0)[..], tail].concat();
    let cases: Vec<(Vec<u8>, E, &str)> = vec![
        (b"GIF".to_vec(), E::TooShort, "too short"),
        (b"PNG123".to_vec(), E::NotGif, "not a GIF"),
        (b"GIF90a".to_vec(), E::UnknownVersion(*b"90a"), "unknown version '90a'"),
        (b"GIF89a\x01".to_vec(), E::TruncatedHeader, "truncated header"),
        (with(&[]), E::UnexpectedEnd, "past end of data"),
        (with(&[&one[..], &one[..]].concat()), E::Animated, "animated"),
        (
            with(&[0x99]),
            E::UnknownBlock { introducer: 0x99, offset: 19 },
            "introducer 0x99 at offset 19",
        ),
        (with(&[0x3B]), E::NoImage, "no image"),
        (
            with(&image(1, 1, 0, 9, &[0])),
            E::Lzw(LzwError::MinimumCodeSize(9)),
            "LZW error: GIF LZW: invalid lzw_minimum_code_size 9",
        ),
        (
            with(&image(1, 1, 0, 2, &[])),
            E::Lzw(LzwError::Truncated),
            "truncated before first code",
        ),
        (
            with(&image(1, 1, 0, 2, &codes(&[1]))),
            E::Lzw(LzwError::FirstNotClear { clear: 4, got: 1 }),
            "expected CLEAR_CODE (4) as first code, got 1",
        ),
        (
            with(&image(1, 1, 0, 2, &codes(&[4, 6]))),
            E::Lzw(LzwError::NotLiteral { code: 6, clear: 4 }),
            "invalid first code 6",
        ),
        (
            with(&image(2, 1, 0, 2, &codes(&[4, 1, 7]))),
            E::Lzw(LzwError::InvalidCode { code: 7, next_code: 6 }),
            "invalid code 7 (next_code = 6)",
        ),
        (
            with(&image(1, 1, 0, 2, &codes(&[4, 1, 1]))),
            E::Lzw(LzwError::OutputTooLarge),
            "exceeds declared image size",
        ),
    ];
    for (bytes, error, message) in cases {
        assert_eq!(try_decode_gif(&bytes).unwrap_err(), error);
        assert!(error.to_string().contains(message), "{error}");
    }
    for (error, message) in [
        (
            E::GraphicControl,
            "Graphic Control Extension must be one 4-byte block",
        ),
        (
            E::ZeroDimension { width: 0, height: 2 },
            "0x2 hold no pixels",
        ),
        (
            E::TooManyPixels { width: 9, height: 8, limit: 16_777_216 },
            "9x8 exceed the 16777216 pixel safety limit",
        ),
        (
            E::ShortImage { decoded: 1, expected: 2 },
            "decoded 1 indices but image needs 2",
        ),
    ] {
        assert!(error.to_string().contains(message), "{error}");
    }
    for (error, message) in [
        (
            GifEncodeError::ZeroDimension { width: 0, height: 1 },
            "0x1 image with no pixels",
        ),
        (
            GifEncodeError::DimensionTooLarge { width: 65536, height: 1 },
            "a side over 65535",
        ),
        (
            GifEncodeError::DataLength { expected: 4, actual: 3 },
            "holds 3 bytes, the dimensions need 4",
        ),
    ] {
        assert!(error.to_string().contains(message), "{error}");
    }
}
