//! Properties over seeded random inputs.
//!
//! - `decode(encode(img))` keeps the size and stays within a tolerance of
//!   `img`. The encoder writes one layout, 4:4:4; the decoder's other layouts
//!   are held to a reference decoder in `reference.rs`.
//! - For any dimensions, buffer and quality the encoder returns a JPEG of
//!   that size or the one typed error that applies.
//! - Decoding arbitrary damage to a valid file never panics and never returns
//!   an image outside the limits.

// Test code may panic and do plain arithmetic (BR10 §3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used
)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{self, CoverageBitmap, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::prng::{fnv1a64, SplitMix64};
use image_codec_jpeg::{
    decode_jpeg_inner, decode_jpeg_with_limits, encode_jpeg_inner, DecodeLimits, JpegError,
};

/// Largest per-channel error for random pixels at quality 100.
const RT_NOISE: u8 = 4;
/// Largest per-channel error for a flat colour at quality 75 or more.
const RT_FLAT: u8 = 3;
/// Largest per-channel error for a smooth gradient at quality 75 or more.
const RT_SMOOTH: u8 = 8;

/// Encode, decode, and return the largest colour difference.
fn worst_difference(width: u32, height: u32, rgba: &[u8], quality: u8) -> u8 {
    let file = encode_jpeg_inner(width, height, rgba, quality).expect("valid image");
    let (w, h, decoded) = decode_jpeg_inner(&file).expect("our own file");
    assert_eq!((w, h), (width, height));
    assert_eq!(decoded.len(), rgba.len());
    let mut worst = 0;
    for (a, b) in decoded.chunks(4).zip(rgba.chunks(4)) {
        assert_eq!(a[3], 255);
        for c in 0..3 {
            worst = worst.max(a[c].abs_diff(b[c]));
        }
    }
    worst
}

fn image(width: u32, height: u32, mut pixel: impl FnMut(u32, u32) -> [u8; 4]) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| pixel(x, y))
        .collect()
}

#[test]
fn random_pixels_round_trip_at_quality_100() {
    let mut rng = SplitMix64::new(4);
    let mut worst = 0;
    for _ in 0..300 {
        let (width, height) = (1 + rng.bounded(40) as u32, 1 + rng.bounded(40) as u32);
        let rgba = image(width, height, |_, _| (rng.next_u64() as u32).to_le_bytes());
        worst = worst.max(worst_difference(width, height, &rgba, 100));
    }
    println!("worst {worst}");
    assert!(worst <= RT_NOISE, "{worst}");
}

#[test]
fn flat_colours_and_gradients_round_trip_at_quality_75_and_up() {
    let mut rng = SplitMix64::new(75);
    let (mut flat_worst, mut smooth_worst) = (0, 0);
    for _ in 0..300 {
        let (width, height) = (1 + rng.bounded(40) as u32, 1 + rng.bounded(40) as u32);
        let quality = 75 + rng.bounded(26) as u8;
        let colour = (rng.next_u64() as u32).to_le_bytes();
        let flat = image(width, height, |_, _| colour);
        flat_worst = flat_worst.max(worst_difference(width, height, &flat, quality));

        let base = [rng.bounded(100) as u32, rng.bounded(100) as u32];
        let smooth = image(width, height, |x, y| {
            let r = base[0] + 2 * x;
            let g = base[1] + 2 * y;
            [r as u8, g as u8, ((r + g) / 2) as u8, 255]
        });
        smooth_worst = smooth_worst.max(worst_difference(width, height, &smooth, quality));
    }
    println!("flat {flat_worst} smooth {smooth_worst}");
    assert!(flat_worst <= RT_FLAT, "{flat_worst}");
    assert!(smooth_worst <= RT_SMOOTH, "{smooth_worst}");
}

/// What the encoder must answer for these arguments.
fn expected_error(width: u32, height: u32, len: usize) -> Option<JpegError> {
    let needed = u64::from(width.min(65535)) * u64::from(height.min(65535)) * 4;
    if width == 0 || height == 0 {
        Some(JpegError::EmptyImage { width, height })
    } else if width > 65535 || height > 65535 {
        Some(JpegError::DimensionTooLarge { width, height })
    } else if len as u64 != needed {
        Some(JpegError::BufferLength {
            expected: needed,
            actual: len,
        })
    } else {
        None
    }
}

/// Coverage-guided fuzz of the encoder (VER06 engine). An input is
/// `[width_le32, height_le32, quality, mode, pixel bytes...]`.
fn check_encoder(input: &[u8], coverage: &mut CoverageBitmap) -> FuzzOutcome {
    let mut head = [0u8; 10];
    let n = input.len().min(head.len());
    head[..n].copy_from_slice(&input[..n]);
    let mut width = u32::from_le_bytes(head[..4].try_into().unwrap());
    let mut height = u32::from_le_bytes(head[4..8].try_into().unwrap());
    let (quality, mode) = (head[8], head[9]);
    // Most inputs are steered to small images with a buffer that fits, so
    // the pixel path is exercised; the rest stay wild.
    if mode % 2 == 0 {
        width = width % 24 + 1;
        height = height % 24 + 1;
    }
    let mut rgba = input[n..].to_vec();
    if mode % 4 == 0 {
        rgba = rgba
            .iter()
            .copied()
            .cycle()
            .take((width * height * 4) as usize)
            .collect();
    }

    let result = catch_unwind(AssertUnwindSafe(|| {
        encode_jpeg_inner(width, height, &rgba, quality)
    }));
    let crash = |kind: String| FuzzOutcome::Crash {
        kind,
        frames: vec!["encode_jpeg_inner".to_string()],
    };
    let Ok(result) = result else {
        return crash(format!("panic at {width}x{height}"));
    };
    let expected = expected_error(width, height, rgba.len());
    match result {
        Err(error) if Some(&error) == expected.as_ref() => {
            let shape: String = error
                .to_string()
                .chars()
                .filter(|c| !c.is_ascii_digit())
                .collect();
            coverage.record_edge(fnv1a64(shape.as_bytes()) as usize);
        }
        Ok(file) if expected.is_none() => match decode_jpeg_inner(&file) {
            Ok((w, h, _)) if (w, h) == (width, height) => {
                coverage.record_edge(fnv1a64(&[width as u8, height as u8]) as usize);
                coverage.record_edge(fnv1a64(&file[file.len().saturating_sub(4)..]) as usize);
            }
            other => {
                return crash(format!(
                    "{width}x{height} decodes as {:?}",
                    other.map(|i| (i.0, i.1))
                ))
            }
        },
        other => return crash(format!("{width}x{height}: {:?}", other.map(|f| f.len()))),
    }
    FuzzOutcome::Pass
}

#[test]
fn fuzzed_encoder_arguments_give_a_jpeg_or_the_right_error() {
    let seed = |width: u32, height: u32, mode: u8| {
        let mut input = width.to_le_bytes().to_vec();
        input.extend(height.to_le_bytes());
        input.extend([90, mode, 1, 2, 3, 255, 250, 0, 9, 7]);
        input
    };
    let seeds = [
        seed(7, 7, 0),
        seed(8, 9, 4),
        seed(1, 1, 2),
        seed(0, 5, 1),
        seed(70_000, 1, 1),
        seed(2, 1, 3),
    ];
    let options = FuzzOptions {
        max_iterations: 4_000,
        seed: 23288,
        max_input_len: 512,
        base_energy: 16,
    };
    let report = fuzz::fuzz_target(&seeds, &options, check_encoder);
    println!(
        "iterations={} edges={}",
        report.iterations, report.total_edges
    );
    assert!(report.is_clean(), "{:#?}", report.crashes);
}

/// Any damage to a valid file: an `Err`, or an image within the limits.
#[test]
fn damaged_files_never_break_the_limits() {
    let limits = DecodeLimits {
        max_pixels: 1024,
        max_input_bytes: 4096,
    };
    let fixtures = ["w16_420", "w16_422", "w16_440", "w5_420", "w4_440"].map(|name| {
        let path = format!("{}/tests/fixtures/{name}.jpg", env!("CARGO_MANIFEST_DIR"));
        std::fs::read(path).unwrap()
    });
    let mut rng = SplitMix64::new(23228);
    let (mut decoded, mut refused) = (0, 0);
    for round in 0..6000 {
        let mut file = fixtures[round % fixtures.len()].clone();
        for _ in 0..1 + rng.bounded(4) {
            let at = rng.bounded(file.len() as u64) as usize;
            match rng.bounded(4) {
                0 => file[at] = rng.next_u64() as u8,
                1 => file[at] ^= 1 << rng.bounded(8),
                2 => file.insert(at, rng.next_u64() as u8),
                _ => drop(file.remove(at)),
            }
        }
        match decode_jpeg_with_limits(&file, &limits) {
            Ok(image) => {
                let pixels = image.width as usize * image.height as usize;
                assert!(pixels > 0 && pixels <= limits.max_pixels, "round {round}");
                assert_eq!(image.data.len(), pixels * 4, "round {round}");
                decoded += 1;
            }
            Err(_) => refused += 1,
        }
    }
    println!("decoded {decoded} refused {refused}");
    assert!(decoded > 100 && refused > 100);
}
