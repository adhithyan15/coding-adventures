//! Every rejection is a typed error, and every limit is exact.

mod support;

use image_codec_gif::{
    decode_gif, encode_gif, GifCodec, GifDecodeError, GifEncodeError, LzwError, MAX_DIMENSION,
    MAX_PIXELS,
};
use pixel_container::{ImageCodec, PixelContainer};
use support::{image, pack, screen, Rng};

fn codes(list: &[u16]) -> Vec<u8> {
    let list: Vec<(u16, u8)> = list.iter().map(|&c| (c, 3)).collect();
    pack(&list)
}

/// Screen, one frame at (`left`, `top`) and the trailer. The table has two
/// entries: black (0, 0, 0) and (1, 1, 1).
fn file(screen_size: (u16, u16), at: (u16, u16), size: (u16, u16), list: &[u16]) -> Vec<u8> {
    let mut out = screen(screen_size.0, screen_size.1, 0);
    let mut frame = image(size.0, size.1, 0, 2, &codes(list));
    frame[1..3].copy_from_slice(&at.0.to_le_bytes());
    frame[3..5].copy_from_slice(&at.1.to_le_bytes());
    out.extend(frame);
    out.push(0x3B);
    out
}

fn solid(width: u32, height: u32) -> PixelContainer {
    let mut pixels = PixelContainer::new(width, height);
    pixels.fill(1, 2, 3, 255);
    pixels
}

// ── Encoder ──────────────────────────────────────────────────────────────────

/// #23287, CWE-197: a side over 65535 used to be written modulo 65536.
#[test]
fn encoder_dimension_limit_is_exact() {
    assert_eq!(MAX_DIMENSION, 65535);
    for side in [MAX_DIMENSION - 1, MAX_DIMENSION] {
        for (w, h) in [(side, 1), (1, side)] {
            let bytes = encode_gif(&solid(w, h)).unwrap();
            let decoded = decode_gif(&bytes).unwrap();
            assert_eq!((decoded.width, decoded.height), (w, h));
        }
    }
    for side in [MAX_DIMENSION + 1, 70_000] {
        for (width, height) in [(side, 1), (1, side)] {
            let error = GifEncodeError::DimensionTooLarge { width, height };
            assert_eq!(encode_gif(&solid(width, height)), Err(error));
        }
    }
}

#[test]
fn encoder_refuses_images_without_pixels() {
    for (width, height) in [(0, 0), (0, 3), (3, 0)] {
        let error = GifEncodeError::ZeroDimension { width, height };
        assert_eq!(encode_gif(&PixelContainer::new(width, height)), Err(error));
    }
}

/// The container's fields are public, so its length invariant is not given.
#[test]
fn encoder_refuses_a_buffer_of_the_wrong_length() {
    for actual in [0, 15, 17] {
        let pixels = PixelContainer {
            width: 2,
            height: 2,
            data: vec![0; actual],
        };
        let error = GifEncodeError::DataLength {
            expected: 16,
            actual,
        };
        assert_eq!(encode_gif(&pixels), Err(error));
    }
}

/// 4095 x 4097 is one under the limit, 4096 x 4096 is on it and
/// 65281 x 257 is one over.
#[test]
fn pixel_limit_is_exact_in_both_directions() {
    assert_eq!(MAX_PIXELS, 16_777_216);
    for (width, height) in [(4095, 4097), (4096, 4096)] {
        let bytes = encode_gif(&solid(width, height)).unwrap();
        let decoded = decode_gif(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (width, height));
    }
    let (width, height) = (65281, 257);
    assert_eq!(width as usize * height as usize, MAX_PIXELS + 1);
    // The size is refused before the (here empty) buffer is looked at.
    let pixels = PixelContainer {
        width,
        height,
        data: Vec::new(),
    };
    let error = GifEncodeError::TooManyPixels { width, height };
    assert_eq!(encode_gif(&pixels), Err(error));
    let got = decode_gif(&file((1, 1), (0, 0), (65281, 257), &[4, 5]));
    assert_eq!(got.unwrap_err(), GifDecodeError::TooManyPixels { width, height });
}

#[test]
fn trait_encode_yields_no_file_for_a_refused_image() {
    assert!(GifCodec.encode(&PixelContainer::new(0, 0)).is_empty());
    assert!(GifCodec.decode(&[]).unwrap_err().contains("too short"));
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
    let decoded = decode_gif(&encode_gif(&pixels).unwrap()).unwrap();
    let lost: Vec<_> = (0..19_999)
        .filter(|i| decoded.pixel_at(i % 200, i / 200).3 == 0)
        .collect();
    assert_eq!(lost, Vec::<u32>::new());
    assert_eq!(decoded.pixel_at(199, 99).3, 0);
}

// ── Decoder ──────────────────────────────────────────────────────────────────

/// Pillow 13.0.0 and giflib 5.2.2 both refuse these; so do we (#23231).
#[test]
fn decoder_refuses_images_without_pixels() {
    for (width, height) in [(0u16, 0u16), (0, 1), (1, 0)] {
        let got = decode_gif(&file((1, 1), (0, 0), (width, height), &[4, 5]));
        let error = GifDecodeError::ZeroDimension {
            width: width.into(),
            height: height.into(),
        };
        assert_eq!(got.unwrap_err(), error);
    }
}

/// #23286, CWE-20: half a code used to be padded with zeros into a pixel.
#[test]
fn a_stream_cut_inside_a_code_invents_no_pixel() {
    let mut cut = screen(2, 1, 0);
    cut.extend(image(2, 1, 0, 2, &[0x0C]));
    cut.push(0x3B);
    let error = GifDecodeError::ShortImage {
        decoded: 1,
        expected: 2,
    };
    assert_eq!(decode_gif(&cut).unwrap_err(), error);
}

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
        let got = decode_gif(&file(screen_size, at, (1, 1), &[4, 1, 5])).unwrap();
        assert_eq!((got.width, got.height), canvas);
        for y in 0..canvas.1 {
            for x in 0..canvas.0 {
                let inside = (x, y) == (at.0.into(), at.1.into());
                assert_eq!(got.pixel_at(x, y), if inside { ink } else { clear });
            }
        }
    }
}

#[test]
fn canvas_limit_is_exact() {
    // A 1x1 frame on a screen at, and one past, the pixel limit.
    let got = decode_gif(&file((4096, 4096), (0, 0), (1, 1), &[4, 1, 5])).unwrap();
    assert_eq!((got.width, got.height), (4096, 4096));
    for (screen_size, at, width, height) in [
        ((65281, 257), (0, 0), 65281, 257),
        // Offsets alone push the canvas past the limit.
        ((1, 1), (65535, 65535), 65536, 65536),
    ] {
        let got = decode_gif(&file(screen_size, at, (1, 1), &[4, 1, 5]));
        let error = GifDecodeError::TooManyPixels { width, height };
        assert_eq!(got.unwrap_err(), error);
    }
}

#[test]
fn index_past_the_color_table_is_refused_unless_transparent() {
    let got = decode_gif(&file((1, 1), (0, 0), (1, 1), &[4, 3, 5]));
    let error = GifDecodeError::ColorIndex {
        index: 3,
        entries: 2,
    };
    assert_eq!(got.unwrap_err(), error);

    let mut marked = screen(1, 1, 0);
    marked.extend([0x21, 0xF9, 4, 1, 0, 0, 3, 0]);
    marked.extend(image(1, 1, 0, 2, &codes(&[4, 3, 5])));
    marked.push(0x3B);
    assert_eq!(decode_gif(&marked).unwrap().pixel_at(0, 0), (0, 0, 0, 0));
}

/// GIF89a fixes the Graphic Control Extension at one 4-byte block.
#[test]
fn graphic_control_extension_has_one_shape() {
    for extension in [
        &[3, 0, 0, 0, 0, 0][..],       // short block
        &[5, 0, 0, 0, 0, 0, 0],        // long block
        &[4, 0, 0, 0, 0, 1, 9, 0],     // no terminator
    ] {
        let mut bytes = screen(1, 1, 0);
        bytes.extend([0x21, 0xF9]);
        bytes.extend(extension);
        bytes.extend(image(1, 1, 0, 2, &codes(&[4, 1, 5])));
        bytes.push(0x3B);
        assert_eq!(decode_gif(&bytes).unwrap_err(), GifDecodeError::GraphicControl);
    }
}

/// Each remaining variant, with the message `ImageCodec` callers see.
#[test]
fn every_rejection_has_its_variant_and_message() {
    use GifDecodeError as E;
    let one = image(1, 1, 0, 2, &codes(&[4, 1, 5]));
    let with = |tail: &[u8]| [&screen(1, 1, 0)[..], tail].concat();
    let mut bare = b"GIF87a\x01\0\x01\0\0\0\0".to_vec();
    bare.extend(&one);
    let cases: Vec<(Vec<u8>, E, &str)> = vec![
        (b"GIF".to_vec(), E::TooShort, "too short"),
        (b"PNG123".to_vec(), E::NotGif, "not a GIF"),
        (b"GIF90a".to_vec(), E::UnknownVersion(*b"90a"), "unknown version '90a'"),
        (b"GIF89a\x01".to_vec(), E::TruncatedHeader, "truncated header"),
        (with(&[]), E::UnexpectedEnd, "past end of data"),
        (with(&[&one[..], &one[..]].concat()), E::Animated, "animated"),
        (bare, E::NoColorTable, "no color table"),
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
        assert_eq!(decode_gif(&bytes).unwrap_err(), error);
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
            E::TooManyPixels { width: 9, height: 8 },
            "9x8 exceed the 16777216 pixel safety limit",
        ),
        (
            E::ColorIndex { index: 3, entries: 2 },
            "index 3 is outside the 2-entry",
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
            GifEncodeError::TooManyPixels { width: 9, height: 8 },
            "9x8 exceeds the 16777216 pixel",
        ),
        (
            GifEncodeError::DataLength { expected: 4, actual: 3 },
            "holds 3 bytes, the dimensions need 4",
        ),
    ] {
        assert!(error.to_string().contains(message), "{error}");
    }
}
