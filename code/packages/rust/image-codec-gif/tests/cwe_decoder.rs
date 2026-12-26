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
    // Control: the canvas below has 2^32 pixels, which wraps to none in u32.
    assert_eq!(65536u32.wrapping_mul(65536), 0);
    let far = file((1, 1), (65535, 65535), (1, 1), &[4, 1, 5]);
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
    // Control: a u16 cannot be shifted this far.
    assert_eq!(1u16.checked_shl(16), None);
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

/// Data that expands past the declared image stops at the limit.
#[test]
fn cwe_409_an_lzw_bomb_stops_at_the_output_limit() {
    let packed = try_encode_gif(&solid(1024, 1024)).unwrap();
    // Control: about a thousand pixels per byte, and legal at its true size.
    assert!(packed.len() < 4096);
    assert!(try_decode_gif(&packed).is_ok());
    // The same data declared one pixel smaller.
    let mut bomb = packed.clone();
    let descriptor = 13 + 6 + 5; // header and LSD, table, descriptor position
    bomb[descriptor..descriptor + 4].copy_from_slice(&[0x01, 0x00, 0x01, 0x00]);
    assert_eq!(error(&bomb), GifDecodeError::Lzw(LzwError::OutputTooLarge));
    for list in [&[4, 1, 1, 1][..], &[4, 1, 6], &[4, 1, 1, 4, 1]] {
        let refused = GifDecodeError::Lzw(LzwError::OutputTooLarge);
        assert_eq!(error(&gif(2, 1, 2, &codes(list))), refused);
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

/// Doubling the input at most about doubles the work: LZW codes for the
/// decoder, pixel visits for the quantizer.
#[test]
fn cwe_407_work_grows_linearly_with_the_input() {
    let work = |width: u32| {
        let mut rng = Rng::new(9);
        let mut noisy = solid(width, 256);
        noisy.data.iter_mut().for_each(|b| *b = rng.below(256) as u8 | 0x80);
        let (bytes, visits) = try_encode_gif_counting(&noisy).unwrap();
        let (_, codes) = try_decode_gif_counting(&bytes, &DecodeLimits::default()).unwrap();
        (visits, codes)
    };
    let (small, large) = (work(128), work(256));
    assert!(large.0 * 2 <= small.0 * 5, "{small:?} {large:?}");
    assert!(large.1 * 2 <= small.1 * 5, "{small:?} {large:?}");
    // Control: a quantizer that rescanned every pixel for each of its 255
    // splits would make 255 visits per pixel; this one makes at most 9.
    assert!(small.0 > 0 && small.0 <= 9 * 128 * 256, "{small:?}");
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
