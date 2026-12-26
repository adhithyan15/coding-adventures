//! Hostile inputs: every malformed file must come back as `Err` or as an image
//! of the declared size, never as a panic or an oversized allocation.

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

use image_codec_gif::{try_decode_gif, try_encode_gif};
use pixel_container::PixelContainer;
use support::{codes, featureful, gif, pack, Rng};

fn error(file: &[u8]) -> String {
    try_decode_gif(file).expect_err("accepted").to_string()
}

/// A repeated CLEAR resets an already empty table: it must not be read as a
/// pixel (it used to decode as the two pixels `[0, 0]`).  Pillow 13.0.0 and
/// giflib 5.2.2 give the same pixels for these three-bit streams, and reject
/// the non-literal one.
#[test]
fn repeated_clear_is_a_reset_not_data() {
    let pixels = |width: u16, list: &[u16]| {
        let list: Vec<(u16, u8)> = list.iter().map(|&c| (c, 3)).collect();
        let image = try_decode_gif(&gif(width, 1, 2, &pack(&list))).unwrap();
        image.data.chunks(4).map(|p| p[0]).collect::<Vec<u8>>()
    };
    assert_eq!(pixels(1, &[4, 4, 1, 5]), [1]); // at the start
    assert_eq!(pixels(2, &[4, 1, 4, 4, 1, 5]), [1, 1]); // mid-stream
    assert_eq!(pixels(1, &[4, 4, 4, 4, 4, 4, 1, 5]), [1]);

    // What follows the CLEARs must still be a literal (CWE-129).
    for bad in [6, 7] {
        let got = error(&gif(2, 1, 2, &codes(&[4, 4, bad, 5])));
        assert!(got.contains("invalid first code"), "{got}");
    }
}

#[test]
fn local_table_and_interlace() {
    let decoded = try_decode_gif(&featureful()).unwrap();
    // Index 0 is transparent; 1 is in the local table. Interlaced rows 0, 1
    // of a 2-row image arrive in passes 1 and 4.
    assert_eq!(decoded.pixel_at(0, 0), (10, 10, 10, 0));
    assert_eq!(decoded.pixel_at(1, 0), (20, 20, 20, 255));
    assert_eq!(decoded.pixel_at(0, 1), (20, 20, 20, 255));
    assert_eq!(decoded.pixel_at(1, 1), (10, 10, 10, 0));
}

/// More than 256 colours takes the median-cut path, with and without a slot
/// reserved for transparency.
#[test]
fn many_colors_are_quantized() {
    for alpha in [255u8, 0] {
        let mut source = PixelContainer::new(64, 64);
        let mut rng = Rng::new(3);
        for y in 0..64 {
            for x in 0..64 {
                let [r, g, b] = [0; 3].map(|_| rng.below(256) as u8);
                let a = if x == 0 { alpha } else { 255 };
                source.set_pixel(x, y, r, g, b, a);
            }
        }
        let decoded = try_decode_gif(&try_encode_gif(&source).unwrap()).unwrap();
        assert_eq!(decoded.pixel_at(0, 0).3, alpha);
        assert_eq!(decoded.pixel_at(1, 0).3, 255);
    }
    // Ranges led by green, then by blue, choose the other sort axes.
    for axis in 1..3 {
        let mut source = PixelContainer::new(300, 2);
        for x in 0..300 {
            for y in 0..2 {
                let mut c = [(x % 2) as u8, (y % 2) as u8, 0];
                c[axis] = (x / 2) as u8;
                c[0] = c[0].max((x / 150) as u8);
                source.set_pixel(x, y, c[0], c[1], c[2], 255);
            }
        }
        assert!(try_decode_gif(&try_encode_gif(&source).unwrap()).is_ok());
    }
}
