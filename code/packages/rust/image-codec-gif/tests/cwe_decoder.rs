//! Exploit tests, one class each (BR10 §2). The classes this crate declares
//! are in `code/specs/image-codec-gif.hardening.json`.
//!
//! Each test attacks through the public API and asserts a specific typed
//! refusal or a bounded result. Where a control is possible it shows that the
//! attack has teeth.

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
    try_decode_gif, try_decode_gif_counting, try_decode_gif_with_limits, try_encode_gif,
    try_encode_gif_counting, DecodeLimits, GifDecodeError, GifEncodeError, LzwError,
    MAX_DIMENSION, MAX_INPUT_BYTES, MAX_PIXELS,
};
use pixel_container::PixelContainer;
use support::{codes, featureful, file, gif, image, pack, screen, sub_blocks, Rng};

fn error(bytes: &[u8]) -> GifDecodeError {
    try_decode_gif(bytes).expect_err("the attack was accepted")
}

fn solid(width: u32, height: u32) -> PixelContainer {
    let mut pixels = PixelContainer::new(width, height);
    pixels.fill(1, 2, 3, 255);
    pixels
}

fn too_many(width: u32, height: u32) -> GifDecodeError {
    GifDecodeError::TooManyPixels {
        width,
        height,
        limit: MAX_PIXELS,
    }
}

fn short(decoded: usize, expected: usize) -> GifDecodeError {
    GifDecodeError::ShortImage { decoded, expected }
}

/// The smallest complete files worth mutating everywhere.
fn small_fixtures() -> [Vec<u8>; 3] {
    [
        featureful(),
        file((1, 1), (0, 0), (1, 1), &[4, 1, 5]),
        gif(2, 1, 8, &pack(&[(256, 9), (7, 9), (7, 9), (257, 9)])),
    ]
}

/// What every accepted image must satisfy.
fn bounded(bytes: &[u8]) {
    let first = try_decode_gif(bytes);
    if let Ok(image) = &first {
        let pixels = image.width as usize * image.height as usize;
        assert!(pixels <= MAX_PIXELS);
        assert_eq!(image.data.len(), pixels * 4);
    }
    // A pure function of its input.
    let second = try_decode_gif(bytes);
    assert_eq!(first.as_ref().err(), second.as_ref().err());
    assert_eq!(first.map(|i| i.data).ok(), second.map(|i| i.data).ok());
}

// ── CWE-248: nothing panics ──────────────────────────────────────────────────

/// Every value at every offset of the small fixtures, and every prefix.
#[test]
fn cwe_248_every_prefix_and_mutation_returns() {
    for fixture in small_fixtures() {
        assert!(try_decode_gif(&fixture).is_ok());
        for len in 0..fixture.len() {
            bounded(&fixture[..len]);
        }
        for at in 0..fixture.len() {
            let mut mutated = fixture.clone();
            for value in 0..=u8::MAX {
                mutated[at] = value;
                bounded(&mutated);
            }
        }
    }
}

/// Seeded multi-byte mutation of larger files, and arbitrary code streams at
/// every minimum code size.
#[test]
fn cwe_248_seeded_mutations_and_code_streams_return() {
    let mut rng = Rng::new(7);
    let mut source = PixelContainer::new(40, 40);
    for y in 0..40 {
        for x in 0..40 {
            let v = rng.below(8) as u8 * 30;
            source.set_pixel(x, y, v, v, v, 255);
        }
    }
    let seeds = [
        try_encode_gif(&source).unwrap(),
        featureful(),
        gif(2, 1, 2, &codes(&[4, 1, 6, 5])),
    ];
    for seed in &seeds {
        for _ in 0..1500 {
            let mut bytes = seed.clone();
            for _ in 0..=rng.below(4) {
                // Keep the header so mutations reach the deeper parsers.
                let at = 13 + rng.below(bytes.len() as u32 - 13) as usize;
                bytes[at] = rng.below(256) as u8;
            }
            bytes.truncate(14 + rng.below(bytes.len() as u32) as usize);
            bounded(&bytes);
        }
    }
    for _ in 0..3000 {
        let min_code_size = 2 + rng.below(7) as u8;
        let mut lzw = pack(&[(1u16 << min_code_size, min_code_size + 1)]);
        lzw.extend((0..rng.below(300)).map(|_| rng.below(256) as u8));
        bounded(&gif(1 + rng.below(30) as u16, 8, min_code_size, &lzw));
    }
}

// ── CWE-190, 197, 1335, 369: arithmetic ──────────────────────────────────────

/// Sizes and offsets at the top of their fields. The products pass 2^32.
#[test]
fn cwe_190_largest_sides_do_not_overflow() {
    let far = file((1, 1), (65535, 65535), (1, 1), &[4, 1, 5]);
    // Control: the decoder's canvas arithmetic done in u32 without its checks
    // wraps to no pixels at all and lets this file through.
    let unguarded_fits = |left: u32, top: u32, width: u32, height: u32| {
        let canvas = left.wrapping_add(width).wrapping_mul(top.wrapping_add(height));
        canvas as usize <= MAX_PIXELS
    };
    assert!(unguarded_fits(65535, 65535, 1, 1));
    assert_eq!(error(&far), too_many(65536, 65536));
    let widest = file((65535, 65535), (65535, 65535), (65535, 65535), &[4, 5]);
    assert_eq!(error(&widest), too_many(65535, 65535));

    let pixels = PixelContainer {
        width: MAX_DIMENSION,
        height: MAX_DIMENSION,
        data: Vec::new(),
    };
    let refused = GifEncodeError::DataLength {
        expected: 17_179_344_900,
        actual: 0,
    };
    assert_eq!(try_encode_gif(&pixels), Err(refused));
}

/// A side over 65535 used to be written modulo 65536 (#23287).
#[test]
fn cwe_197_encoder_refuses_a_side_over_65535() {
    assert_eq!(MAX_DIMENSION, 65535);
    // Control: the unguarded cast turns the first refused side into nothing.
    assert_eq!((MAX_DIMENSION + 1) as u16, 0);
    for side in [MAX_DIMENSION - 1, MAX_DIMENSION] {
        for (w, h) in [(side, 1), (1, side)] {
            let bytes = try_encode_gif(&solid(w, h)).unwrap();
            let decoded = try_decode_gif(&bytes).unwrap();
            assert_eq!((decoded.width, decoded.height), (w, h));
        }
    }
    for side in [MAX_DIMENSION + 1, 70_000] {
        for (width, height) in [(side, 1), (1, side)] {
            let refused = GifEncodeError::DimensionTooLarge { width, height };
            assert_eq!(try_encode_gif(&solid(width, height)), Err(refused));
        }
    }
}

/// The two shift counts a file controls: the minimum code size and the color
/// table size field.
#[test]
fn cwe_1335_shift_counts_from_the_file_are_bounded() {
    // Without the range check, a size of 18 shifts to the same clear code as
    // 2 and makes codes 19 bits wide. This stream is written that way, so an
    // unguarded decoder reads it as an honest one-pixel image.
    let stream = pack(&[(4, 19), (1, 19), (5, 19)]);
    // Control: the library's clear code with the guard removed, and the first
    // 19 bits of the stream, which are exactly it.
    let unguarded_clear = |min_code_size: u8| 1u16.wrapping_shl(u32::from(min_code_size));
    let head = u32::from_le_bytes([stream[0], stream[1], stream[2], stream[3]]);
    assert_eq!(head & ((1 << 19) - 1), u32::from(unguarded_clear(18)));
    assert_eq!(unguarded_clear(18), 4);
    let refused = GifDecodeError::Lzw(LzwError::MinimumCodeSize(18));
    assert_eq!(error(&gif(1, 1, 18, &stream)), refused);

    for min_code_size in 0..=u8::MAX {
        let got = try_decode_gif(&gif(1, 1, min_code_size, &[0]));
        if (2..=8).contains(&min_code_size) {
            assert!(matches!(got, Err(GifDecodeError::Lzw(_) | GifDecodeError::ShortImage { .. })));
        } else {
            let refused = LzwError::MinimumCodeSize(min_code_size);
            assert_eq!(got.unwrap_err(), GifDecodeError::Lzw(refused));
        }
    }
    for packed in 0..=u8::MAX {
        let mut bytes = file((1, 1), (0, 0), (1, 1), &[4, 1, 5]);
        bytes[10] = packed; // the screen's table flag and size
        bounded(&bytes);
    }
}

/// Zero widths and heights never reach the row arithmetic that divides by them.
#[test]
fn cwe_369_zero_dimensions_never_reach_a_divisor() {
    for (width, height) in [(0u16, 0u16), (0, 1), (1, 0)] {
        for packed in [0, 0x40] {
            let mut bytes = screen(1, 1, 0);
            bytes.extend(image(width, height, packed, 2, &codes(&[4, 5])));
            bytes.push(0x3B);
            let refused = GifDecodeError::ZeroDimension {
                width: width.into(),
                height: height.into(),
            };
            assert_eq!(error(&bytes), refused);
        }
        let empty = PixelContainer::new(width.into(), height.into());
        assert!(matches!(
            try_encode_gif(&empty),
            Err(GifEncodeError::ZeroDimension { .. })
        ));
    }
    // Control: one pixel is accepted both ways.
    assert!(try_encode_gif(&solid(1, 1)).is_ok());
}

// ── CWE-129, 131: indices and buffers ────────────────────────────────────────

/// Codes that name a table slot that does not exist yet, or a non-literal
/// where only a literal is possible.
#[test]
fn cwe_129_codes_outside_the_table_are_rejected() {
    let two = |list: &[u16]| gif(2, 1, 2, &codes(list));
    // Control: the same stream with a code the table has.
    assert!(try_decode_gif(&two(&[4, 1, 1, 5])).is_ok());
    for (list, refused) in [
        (&[1, 5][..], LzwError::FirstNotClear { clear: 4, got: 1 }),
        (&[4, 7], LzwError::NotLiteral { code: 7, clear: 4 }),
        (&[4, 1, 7], LzwError::InvalidCode { code: 7, next_code: 6 }),
        (&[4, 1, 4, 6], LzwError::NotLiteral { code: 6, clear: 4 }),
        (&[4, 4, 6, 5], LzwError::NotLiteral { code: 6, clear: 4 }),
    ] {
        assert_eq!(error(&two(list)), GifDecodeError::Lzw(refused), "{list:?}");
    }
}

/// Chromium decodes GIF with Wuffs, which fills every palette slot the file
/// does not define with opaque black (std/gif/decode_gif.wuffs). Pillow
/// 13.0.0 does the same. Index 1 is the last entry of the table, 2 the first
/// past it and 3 the largest the code size can name.
#[test]
fn cwe_129_a_palette_index_past_the_table_is_opaque_black() {
    let mut bytes = screen(4, 1, 0);
    // Entries 0 and 1 become red and green so that black is unambiguous.
    bytes[13..19].copy_from_slice(&[255, 0, 0, 0, 255, 0]);
    let lzw = pack(&[(4, 3), (0, 3), (1, 3), (2, 3), (3, 4), (5, 4)]);
    bytes.extend(image(4, 1, 0, 2, &lzw));
    bytes.push(0x3B);
    let got = try_decode_gif(&bytes).unwrap();
    let row: Vec<_> = (0..4).map(|x| got.pixel_at(x, 0)).collect();
    let black = (0, 0, 0, 255);
    assert_eq!(row, [(255, 0, 0, 255), (0, 255, 0, 255), black, black]);
}

/// The transparent index stays transparent on either side of the boundary.
#[test]
fn cwe_129_the_transparent_index_may_point_past_the_table() {
    for index in [1u8, 2, 3] {
        let mut bytes = screen(1, 1, 0);
        bytes.extend([0x21, 0xF9, 4, 1, 0, 0, index, 0]);
        bytes.extend(image(1, 1, 0, 2, &codes(&[4, index.into(), 5])));
        bytes.push(0x3B);
        assert_eq!(try_decode_gif(&bytes).unwrap().pixel_at(0, 0).3, 0);
    }
}

/// A file with no color table at all is the zero-entry case of the same rule:
/// Chromium, Pillow and giflib all accept it.
#[test]
fn cwe_129_an_image_without_any_color_table_is_opaque_black() {
    let mut bytes = b"GIF87a\x01\0\x01\0\0\0\0".to_vec();
    bytes.extend(image(1, 1, 0, 2, &codes(&[4, 1, 5])));
    bytes.push(0x3B);
    assert_eq!(try_decode_gif(&bytes).unwrap().pixel_at(0, 0), (0, 0, 0, 255));
}

/// Row arithmetic for interlaced frames at an offset, at every small size:
/// each frame pixel lands on its own canvas pixel and nowhere else.
#[test]
fn cwe_131_interlaced_and_offset_rows_land_in_the_buffer() {
    for height in 1..=17u16 {
        for width in [1u16, 2, 3] {
            // Row r of the frame is all index r % 2, sent in pass order.
            let order = [(0, 8), (4, 8), (2, 4), (1, 2)]
                .into_iter()
                .flat_map(|(start, step)| (start..height).step_by(step));
            let mut list = Vec::new();
            for row in order {
                for _ in 0..width {
                    list.extend([4, row % 2]);
                }
            }
            list.push(5);
            let mut bytes = file((0, 0), (2, 1), (width, height), &list);
            bytes[19 + 9] = 0x40; // interlace
            let got = try_decode_gif(&bytes).unwrap();
            assert_eq!((got.width, got.height), (u32::from(width) + 2, u32::from(height) + 1));
            for y in 0..got.height {
                for x in 0..got.width {
                    let level = ((y.max(1) - 1) % 2) as u8;
                    let expected = if x >= 2 && y >= 1 {
                        (level, level, level, 255)
                    } else {
                        (0, 0, 0, 0)
                    };
                    assert_eq!(got.pixel_at(x, y), expected, "{width}x{height} at {x},{y}");
                }
            }
        }
    }
}

// ── CWE-20, 1287: validation ─────────────────────────────────────────────────

/// The container's fields are public, so its length invariant is not given.
#[test]
fn cwe_20_encoder_refuses_a_buffer_of_the_wrong_length() {
    for actual in [0, 15, 17] {
        let pixels = PixelContainer {
            width: 2,
            height: 2,
            data: vec![0; actual],
        };
        let refused = GifEncodeError::DataLength {
            expected: 16,
            actual,
        };
        assert_eq!(try_encode_gif(&pixels), Err(refused));
    }
}

/// Chromium (Wuffs `decode_gc`) refuses a Graphic Control Extension whose
/// block is not 4 bytes or has no terminator, and so do we. Firefox, Pillow
/// and giflib are looser for some of these.
#[test]
fn cwe_20_graphic_control_extension_has_one_shape() {
    let with = |extension: &[u8]| {
        let mut bytes = screen(1, 1, 0);
        bytes.extend([0x21, 0xF9]);
        bytes.extend(extension);
        bytes.extend(image(1, 1, 0, 2, &codes(&[4, 1, 5])));
        bytes.push(0x3B);
        try_decode_gif(&bytes)
    };
    // Control: the one legal shape.
    assert!(with(&[4, 0, 0, 0, 0, 0]).is_ok());
    for extension in [
        &[0][..],                  // empty
        &[3, 0, 0, 0, 0],          // one short
        &[5, 0, 0, 0, 0, 0, 0],    // one long
        &[4, 0, 0, 0, 0, 1, 9, 0], // no terminator
    ] {
        assert_eq!(with(extension).unwrap_err(), GifDecodeError::GraphicControl);
    }
}

/// The header and the block list.
#[test]
fn cwe_20_structural_errors_are_reported() {
    let with = |tail: &[u8]| error(&[&screen(2, 1, 1)[..], tail].concat());
    let unknown = GifDecodeError::UnknownBlock {
        introducer: 0x99,
        offset: 25,
    };
    assert_eq!(with(&[0x99]), unknown);
    assert_eq!(with(&[0x3B]), GifDecodeError::NoImage);
    assert_eq!(with(&[0x21, 0xF9, 3]), GifDecodeError::UnexpectedEnd);
    let one = image(2, 1, 0, 2, &pack(&[(4, 3), (1, 3), (1, 3), (5, 3)]));
    assert_eq!(with(&[&one[..], &one[..], &[0x3B]].concat()), GifDecodeError::Animated);
    assert_eq!(error(b"GIF87a\x02\0"), GifDecodeError::TruncatedHeader);
}

/// The tag decides how the bytes after it are read. A Graphic Control payload
/// under another label must not set transparency, and image data without its
/// separator must not be taken for an image.
#[test]
fn cwe_1287_a_block_is_read_only_as_its_tag_says() {
    let frame = image(1, 1, 0, 2, &codes(&[4, 1, 5]));
    let with = |label: u8| {
        let mut bytes = screen(1, 1, 0);
        bytes.extend([0x21, label, 4, 1, 0, 0, 1, 0]);
        bytes.extend(&frame);
        bytes.push(0x3B);
        try_decode_gif(&bytes).unwrap().pixel_at(0, 0).3
    };
    // Control: under its own label it takes effect.
    assert_eq!(with(0xF9), 0);
    for label in [0x01, 0xFE, 0xFF, 0x00] {
        assert_eq!(with(label), 255, "label {label:#x}");
    }
    let headless = [&screen(1, 1, 0)[..], &frame[1..], &[0x3B]].concat();
    assert!(matches!(
        error(&headless),
        GifDecodeError::UnknownBlock { introducer: 0, .. }
    ));
}

// ── CWE-400, 770, 789, 409: resources ────────────────────────────────────────

/// One byte under, on and over the input limit; 0 and `usize::MAX` are legal.
#[test]
fn cwe_400_the_input_byte_limit_is_exact() {
    assert_eq!(DecodeLimits::default().max_input_bytes, MAX_INPUT_BYTES);
    let bytes = featureful();
    let with = |max_input_bytes| {
        let limits = DecodeLimits {
            max_input_bytes,
            ..DecodeLimits::default()
        };
        try_decode_gif_with_limits(&bytes, &limits).map(|i| i.width)
    };
    for limit in [bytes.len(), bytes.len() + 1, usize::MAX] {
        assert_eq!(with(limit), Ok(2));
    }
    for limit in [bytes.len() - 1, 0] {
        let refused = GifDecodeError::InputTooLarge {
            len: bytes.len(),
            limit,
        };
        assert_eq!(with(limit), Err(refused));
    }
    // The default limit itself: refused by length, before anything is read.
    let huge = vec![0; MAX_INPUT_BYTES + 1];
    assert!(matches!(error(&huge), GifDecodeError::InputTooLarge { .. }));
    assert_eq!(error(&huge[..MAX_INPUT_BYTES]), GifDecodeError::NotGif);
}

/// The frame and the canvas are each held to the pixel budget, and the
/// caller may move it.
#[test]
fn cwe_770_the_pixel_limit_is_exact() {
    let with = |max_pixels, bytes: &[u8]| {
        let limits = DecodeLimits {
            max_pixels,
            ..DecodeLimits::default()
        };
        try_decode_gif_with_limits(bytes, &limits).map(|i| (i.width, i.height))
    };
    // A 1x1 frame at (1, 1): a 2x2 canvas of 4 pixels.
    let bytes = file((1, 1), (1, 1), (1, 1), &[4, 1, 5]);
    for limit in [4, 5, usize::MAX] {
        assert_eq!(with(limit, &bytes), Ok((2, 2)));
    }
    for (limit, side) in [(3, 2), (0, 1)] {
        let refused = GifDecodeError::TooManyPixels {
            width: side,
            height: side,
            limit,
        };
        assert_eq!(with(limit, &bytes), Err(refused));
    }
    // The default, on and one past.
    let got = try_decode_gif(&file((4096, 4096), (0, 0), (1, 1), &[4, 1, 5])).unwrap();
    assert_eq!((got.width, got.height), (4096, 4096));
    assert_eq!(MAX_PIXELS, 16_777_216);
    for (screen_size, frame) in [((65281, 257), (1, 1)), ((1, 1), (65281, 257))] {
        let bytes = file(screen_size, (0, 0), frame, &[4, 1, 5]);
        assert_eq!(error(&bytes), too_many(65281, 257));
    }
    for (width, height) in [(4095, 4097), (4096, 4096)] {
        let bytes = try_encode_gif(&solid(width, height)).unwrap();
        let decoded = try_decode_gif(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (width, height));
    }
}

/// A few bytes that declare a huge image. (tests/cwe_heap_decode.rs measures
/// that nothing of that size is allocated.)
#[test]
fn cwe_789_a_declared_size_with_no_data_is_refused() {
    assert_eq!(error(&gif(65535, 65535, 2, &[0])), too_many(65535, 65535));
    assert_eq!(error(&gif(4096, 4096, 2, &codes(&[4, 1, 5]))), short(1, 4096 * 4096));
}

/// Data that expands past the declared image stops at the limit, which is the
/// declared pixel count: one under, on and over what the data holds.
#[test]
fn cwe_409_an_lzw_bomb_stops_at_the_output_limit() {
    const HELD: usize = 1024 * 1024;
    let packed = try_encode_gif(&solid(1024, 1024)).unwrap();
    // Control: about a thousand pixels per byte, and legal at its true size.
    assert!(packed.len() < 4096);
    let declared = |width: u16, height: u16| {
        let mut file = packed.clone();
        // Header and screen descriptor, color table, then the descriptor's
        // width and height after its separator, left and top.
        let at = 13 + 6 + 5;
        file[at..at + 2].copy_from_slice(&width.to_le_bytes());
        file[at + 2..at + 4].copy_from_slice(&height.to_le_bytes());
        try_decode_gif(&file)
    };
    let too_large = GifDecodeError::Lzw(LzwError::OutputTooLarge);
    // 1023 x 1025 is one pixel under what the data holds.
    assert_eq!(1023 * 1025, HELD - 1);
    assert_eq!(declared(1023, 1025).unwrap_err(), too_large);
    assert!(declared(1024, 1024).is_ok());
    // 61681 x 17 is one pixel over, so the data runs out.
    assert_eq!(61681 * 17, HELD + 1);
    // The canvas stays the 1024 x 1024 screen, grown to hold the frame.
    let limits = DecodeLimits {
        max_pixels: 61681 * 1024,
        ..DecodeLimits::default()
    };
    let mut over = packed.clone();
    over[24..28].copy_from_slice(&[0xF1, 0xF0, 17, 0]);
    let got = try_decode_gif_with_limits(&over, &limits).unwrap_err();
    assert_eq!(got, short(HELD, HELD + 1));
    // Declared as one pixel.
    assert_eq!(declared(1, 1).unwrap_err(), too_large);
    for list in [&[4, 1, 1, 1][..], &[4, 1, 6], &[4, 1, 1, 4, 1]] {
        assert_eq!(error(&gif(2, 1, 2, &codes(list))), too_large);
    }
}

// ── CWE-130, 252: truncation and lengths ─────────────────────────────────────

/// Declared block lengths that run past the end of the file.
#[test]
fn cwe_130_a_sub_block_length_past_the_data_is_refused() {
    let mut extension = screen(1, 1, 0);
    extension.extend([0x21, 0xFE, 200, b'x']);
    assert_eq!(error(&extension), GifDecodeError::UnexpectedEnd);

    let mut no_data = screen(1, 1, 0);
    no_data.extend([0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    assert_eq!(error(&no_data), GifDecodeError::UnexpectedEnd);

    // Control: with the length made honest, the file decodes.
    let mut honest = screen(1, 1, 0);
    honest.extend([0x21, 0xFE, 1, b'x', 0]);
    honest.extend(image(1, 1, 0, 2, &codes(&[4, 1, 5])));
    honest.push(0x3B);
    assert!(try_decode_gif(&honest).is_ok());
}

/// A cut file is never a clean success.
#[test]
fn cwe_252_no_proper_prefix_is_a_success() {
    for fixture in small_fixtures() {
        for len in 0..fixture.len() {
            assert!(try_decode_gif(&fixture[..len]).is_err(), "prefix {len}");
        }
    }
    let mut rng = Rng::new(5);
    let mut noisy = solid(31, 17);
    noisy.data.iter_mut().for_each(|b| *b = rng.below(256) as u8);
    let bytes = try_encode_gif(&noisy).unwrap();
    for len in 0..bytes.len() {
        assert!(try_decode_gif(&bytes[..len]).is_err(), "prefix {len}");
    }
}

/// Half a code used to be padded with zeros into a pixel (#23286).
#[test]
fn cwe_252_a_cut_code_invents_no_pixel() {
    let mut cut = screen(2, 1, 0);
    cut.extend(image(2, 1, 0, 2, &[0x0C]));
    cut.push(0x3B);
    assert_eq!(error(&cut), short(1, 2));
}

// ── CWE-834, 674, 407: work ──────────────────────────────────────────────────

/// Blocks and codes that make no pixel still consume input, so the loops end.
/// The work is at most one code per three bits of data.
#[test]
fn cwe_834_empty_work_is_bounded_by_the_input() {
    let clears = codes(&vec![4; 80_000]);
    let mut bytes = screen(1, 1, 0);
    for _ in 0..10_000 {
        bytes.extend([0x21, 0xFE]);
        bytes.extend(sub_blocks(b""));
    }
    bytes.extend(image(1, 1, 0, 2, &[&clears[..], &codes(&[1, 5])].concat()));
    bytes.push(0x3B);
    let (got, work) = try_decode_gif_counting(&bytes, &DecodeLimits::default()).unwrap();
    assert_eq!(got.width, 1);
    // Control: the stream really is nearly all CLEARs.
    assert!(work >= 80_000);
    assert!(work <= bytes.len() as u64 * 8 / 3);
    // Running out of codes without an EOI ends the loop too; nothing is read
    // past the data, so no pixel appears.
    let endless = gif(1, 1, 2, &codes(&[4; 8]));
    assert_eq!(error(&endless), short(0, 1));
}

/// A flat image builds the longest string chain the table allows. Rebuilding
/// strings is a loop, so a 64 KiB stack is enough.
#[test]
fn cwe_674_the_longest_string_chain_decodes_on_a_small_stack() {
    let bytes = try_encode_gif(&solid(4096, 2048)).unwrap();
    let limits = DecodeLimits::default();
    let decode = move || try_decode_gif_counting(&bytes, &limits).map(|(i, w)| (i.data.len(), w));
    let thread = std::thread::Builder::new().stack_size(64 * 1024);
    let (len, work) = thread.spawn(decode).unwrap().join().unwrap().unwrap();
    assert_eq!(len, 4096 * 2048 * 4);
    // 8 million pixels from under 4200 codes: strings average about 2000
    // entries, so the chain is thousands of links deep.
    assert!(work < 4400, "{work}");
}

/// A median cut that rescans every pixel for each split, the shape the
/// encoder's quantizer must not have. Returns the pixels it looked at.
fn rescanning_quantizer_visits(pixels: &[[u8; 3]], colors: usize) -> u64 {
    let mut bucket_of = vec![0; pixels.len()];
    let mut visits = 0;
    for new_bucket in 1..colors {
        // Every bucket's channel ranges, from all pixels, each time.
        let mut ranges = vec![([u8::MAX; 3], [0u8; 3]); new_bucket];
        for (pixel, &bucket) in pixels.iter().zip(&bucket_of) {
            visits += 1;
            let (low, high) = &mut ranges[bucket];
            for axis in 0..3 {
                low[axis] = low[axis].min(pixel[axis]);
                high[axis] = high[axis].max(pixel[axis]);
            }
        }
        let spread = |b: &usize, axis: usize| ranges[*b].1[axis].saturating_sub(ranges[*b].0[axis]);
        let total = |b: &usize| (0..3).map(|axis| u32::from(spread(b, axis))).sum::<u32>();
        let widest = (0..new_bucket).max_by_key(total).unwrap();
        let axis = (0..3).max_by_key(|&axis| spread(&widest, axis)).unwrap();
        // And all pixels again to find the chosen bucket's members.
        let mut members: Vec<usize> = (0..pixels.len())
            .inspect(|_| visits += 1)
            .filter(|&i| bucket_of[i] == widest)
            .collect();
        members.sort_unstable_by_key(|&i| pixels[i][axis]);
        for &i in &members[members.len() / 2..] {
            bucket_of[i] = new_bucket;
        }
    }
    visits
}

/// Doubling the input at most about doubles the work: LZW codes for the
/// decoder, pixels looked at for the encoder.
#[test]
fn cwe_407_work_grows_linearly_with_the_input() {
    let noisy = |width: u32| {
        let mut rng = Rng::new(9);
        let mut image = solid(width, 256);
        image.data.iter_mut().for_each(|b| *b = rng.below(256) as u8 | 0x80);
        image
    };
    let work = |width: u32| {
        let (bytes, visits) = try_encode_gif_counting(&noisy(width)).unwrap();
        let (_, codes) = try_decode_gif_counting(&bytes, &DecodeLimits::default()).unwrap();
        (visits, codes)
    };
    let (small, large) = (work(128), work(256));
    assert!(large.0 * 2 <= small.0 * 5, "{small:?} {large:?}");
    assert!(large.1 * 2 <= small.1 * 5, "{small:?} {large:?}");
    // At most 32 looks per pixel: median splits halve a bucket, so 255 of them
    // sort and scan no more than 8 full passes each, plus a few single passes.
    let bound = 32 * 128 * 256;
    assert!(small.0 <= bound, "{small:?}");
    // Control: the rescanning quantizer is far past that bound.
    let pixels: Vec<[u8; 3]> = noisy(128)
        .data
        .chunks(4)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let rescanning = rescanning_quantizer_visits(&pixels, 256);
    assert!(rescanning > 4 * bound, "{rescanning}");
}

// ── CWE-682 ──────────────────────────────────────────────────────────────────

/// The declared color table must be the smallest power of two that holds the
/// colors, for every palette size.
#[test]
fn cwe_682_every_palette_size_gets_a_table_that_holds_it() {
    // Control: rounding the logarithm down gives a table too small for any
    // count that is not a power of two.
    let unguarded_entries = |count: u32| 1u32 << count.ilog2();
    assert!(unguarded_entries(5) < 5);
    for colors in 1..=256u32 {
        let mut image = solid(colors, 1);
        for (n, pixel) in image.data.chunks_mut(4).enumerate() {
            pixel.copy_from_slice(&[n as u8, 0, 0, 255]);
        }
        let bytes = try_encode_gif(&image).unwrap();
        let entries = 2u32 << (bytes[10] & 0x07);
        assert_eq!(entries, colors.max(2).next_power_of_two(), "{colors}");
        assert_eq!(try_decode_gif(&bytes).unwrap().data, image.data);
    }
}

/// A palette entry is the mean of up to millions of pixels. A channel that is
/// 255 in every pixel must still be 255 in every mean.
#[test]
fn cwe_682_palette_means_do_not_wrap_on_large_buckets() {
    let mut image = solid(512, 512);
    for (n, pixel) in image.data.chunks_mut(4).enumerate() {
        pixel.copy_from_slice(&[255, n as u8, (n >> 8) as u8 & 3, 255]);
    }
    // Control: a mean summed in 16 bits is wrong after two pixels.
    let unguarded_mean = [255u16; 512].iter().fold(0u16, |a, &b| a.wrapping_add(b)) / 512;
    assert_ne!(unguarded_mean, 255);
    let decoded = try_decode_gif(&try_encode_gif(&image).unwrap()).unwrap();
    assert!(decoded.data.chunks(4).all(|p| p[0] == 255 && p[3] == 255));
}

// ── CWE-776 ──────────────────────────────────────────────────────────────────
//
// An LZW code is a reference to an earlier table entry plus one byte, and it
// can name the entry it is itself defining. Chaining that is the GIF form of
// recursive entity expansion.

/// CLEAR, one literal, then every free code in turn, each defined by itself.
fn self_referring_chain() -> Vec<u8> {
    let (mut list, mut width) = (vec![(4u16, 3u8), (0, 3)], 3u8);
    for code in 6u16..4096 {
        list.push((code, width));
        if u32::from(code) + 1 == 1 << width && width < 12 {
            width += 1;
        }
    }
    list.push((5, width));
    pack(&list)
}

#[test]
fn cwe_776_self_referring_codes_cannot_expand_past_the_declared_image() {
    let chain = self_referring_chain();
    assert!(chain.len() < 6000);
    // Entry k repeats one pixel more than entry k - 1: 1 + 2 + ... + 4091.
    let expanded = 4091 * 4092 / 2;
    // Control: the same stream succeeds once the declared image is exactly as
    // big as what it expands to, three orders of magnitude past the file.
    assert_eq!(expanded, 4091 * 2046);
    let allowed = try_decode_gif(&gif(4091, 2046, 2, &chain)).unwrap();
    assert_eq!(allowed.data.len(), expanded * 4);
    let too_large = GifDecodeError::Lzw(LzwError::OutputTooLarge);
    assert_eq!(error(&gif(100, 100, 2, &chain)), too_large);
}

// ── CWE-172 ──────────────────────────────────────────────────────────────────

/// The three version bytes are the only file bytes a message shows. A terminal
/// escape or a line break among them must arrive as text.
#[test]
fn cwe_172_version_bytes_cannot_put_control_characters_in_a_message() {
    let attacks: [[u8; 3]; 4] = [*b"\x1b[2", *b"\r\n!", [0, 7, 8], [0xC2, 0x9B, 0x7F]];
    // Control: decoding the bytes as text passes the escape through.
    assert!(String::from_utf8_lossy(&attacks[0]).contains('\x1b'));
    for version in attacks {
        let bytes = [&b"GIF"[..], &version, &[0; 7]].concat();
        let refused = error(&bytes);
        assert_eq!(refused, GifDecodeError::UnknownVersion(version));
        let text = refused.to_string();
        assert!(text.chars().all(|c| c == ' ' || c.is_ascii_graphic()), "{text:?}");
    }
}

// ── CWE-436: files that two decoders might read differently ───────────────────
//
// Chromium decodes GIF with Wuffs (std/gif/decode_gif.wuffs). Each test names
// what Wuffs does with the file and holds us to the reading IC07 §11.0
// documents.

/// A 1x1 image of palette index `index`, with a two-entry table: black (0) and
/// (1, 1, 1). `before` goes between the screen and the image.
fn one_pixel_after(before: &[u8], index: u16) -> Vec<u8> {
    let mut bytes = screen(1, 1, 0);
    bytes.extend(before);
    bytes.extend(image(1, 1, 0, 2, &codes(&[4, index, 5])));
    bytes.push(0x3B);
    bytes
}

/// A Graphic Control Extension making `index` transparent, if `flag` is set.
fn control(flag: u8, index: u8) -> [u8; 8] {
    [0x21, 0xF9, 4, flag, 0, 0, index, 0]
}

/// Wuffs and every other decoder stop at the trailer.
#[test]
fn cwe_436_bytes_after_the_trailer_change_nothing() {
    let honest = one_pixel_after(&[], 1);
    let second = image(1, 1, 0, 2, &codes(&[4, 0, 5]));
    for tail in [&b"<script>"[..], &second, &[0x3B, 0x21]] {
        let got = try_decode_gif(&[&honest[..], tail].concat()).unwrap();
        assert_eq!(got.data, try_decode_gif(&honest).unwrap().data);
    }
}

/// Wuffs overwrites its graphic control state each time: the last one counts.
#[test]
fn cwe_436_of_two_graphic_controls_the_last_counts() {
    for (first, last, alpha) in [
        (control(1, 1), control(0, 1), 255),
        (control(0, 1), control(1, 1), 0),
        (control(1, 1), control(1, 0), 255),
    ] {
        let file = one_pixel_after(&[first, last].concat(), 1);
        assert_eq!(try_decode_gif(&file).unwrap().pixel_at(0, 0).3, alpha);
    }
}

/// GIF89a gives a control to the next graphic block, which could be a Plain
/// Text Extension. Wuffs skips that block and keeps the control, so do we.
#[test]
fn cwe_436_a_control_survives_a_plain_text_extension() {
    let mut before = control(1, 1).to_vec();
    before.extend([0x21, 0x01, 12, 0, 0, 0, 0, 1, 0, 1, 0, 8, 8, 1, 0, 1, b'x', 0]);
    let got = try_decode_gif(&one_pixel_after(&before, 1)).unwrap();
    assert_eq!(got.pixel_at(0, 0).3, 0);
}

/// A local table replaces the global one whole. Wuffs fills the slots it does
/// not define with opaque black; they do not fall back to the global colors.
#[test]
fn cwe_436_a_short_local_table_does_not_fall_back_to_the_global_one() {
    let mut bytes = screen(1, 1, 1); // four global grays
    bytes[13..25].copy_from_slice(&[9; 12]);
    let mut frame = image(1, 1, 0x80, 2, &codes(&[4, 2, 5]));
    frame.splice(10..10, [7, 7, 7, 8, 8, 8]);
    bytes.extend(frame);
    bytes.push(0x3B);
    assert_eq!(try_decode_gif(&bytes).unwrap().pixel_at(0, 0), (0, 0, 0, 255));
}

/// Chromium animates a second image; this decoder refuses it rather than
/// showing only the first (IC07 §10).
#[test]
fn cwe_436_a_second_image_is_refused_not_dropped() {
    let second = image(1, 1, 0, 2, &codes(&[4, 0, 5]));
    let file = one_pixel_after(&second, 1);
    assert_eq!(error(&file), GifDecodeError::Animated);
}

/// Wuffs treats any other introducer as the end of the file. This decoder is
/// stricter: the file is refused, never read differently.
#[test]
fn cwe_436_an_unknown_introducer_is_not_taken_for_the_trailer() {
    let mut file = one_pixel_after(&[], 1);
    *file.last_mut().unwrap() = 0x00;
    let refused = GifDecodeError::UnknownBlock {
        introducer: 0,
        offset: file.len() - 1,
    };
    assert_eq!(error(&file), refused);
}

// ── CWE-209, 1104 ────────────────────────────────────────────────────────────

/// Errors name offsets and sizes, not file contents. (The one exception is the
/// three version bytes after "GIF".)
#[test]
fn cwe_209_errors_hold_no_image_bytes() {
    let secret = b"SECRET-7f3a";
    let mut marked = screen(2, 1, 0);
    marked.extend([0x21, 0xFE]);
    marked.extend(sub_blocks(secret));
    marked.extend(image(2, 1, 0, 2, &codes(&[4, 1, 5])));
    marked.push(0x3B);
    let attacks = [
        marked.clone(),
        marked[..marked.len() - 4].to_vec(),
        [&secret[..], &marked].concat(),
        [&b"GIF"[..], secret].concat(),
        [&screen(1, 1, 0)[..], secret].concat(),
    ];
    for bytes in attacks {
        let refused = error(&bytes);
        let text = format!("{refused} {refused:?}");
        assert!(!text.contains("SECRET") && !text.contains("7f3a"), "{text}");
    }
    // Control: the marker really is in the bytes a careless error would echo.
    assert!(String::from_utf8_lossy(&marked).contains("SECRET-7f3a"));
}

/// The manifest and its local dependencies name only repository crates.
#[test]
fn cwe_1104_every_dependency_is_a_path_dependency() {
    fn registry_lines(manifest: &str) -> Vec<&str> {
        let mut inside = false;
        manifest
            .lines()
            .filter(|line| {
                if line.starts_with('[') {
                    inside = line.contains("dependencies");
                    return false;
                }
                inside && line.contains('=') && !line.starts_with('#') && !line.contains("path =")
            })
            .collect()
    }
    // Control: a registry dependency is noticed.
    assert_eq!(registry_lines("[dependencies]\nlibc = \"0.2\""), ["libc = \"0.2\""]);
    for manifest in [
        include_str!("../Cargo.toml"),
        include_str!("../../pixel-container/Cargo.toml"),
        include_str!("../../paint-instructions/Cargo.toml"),
    ] {
        assert_eq!(registry_lines(manifest), Vec::<&str>::new());
    }
}
