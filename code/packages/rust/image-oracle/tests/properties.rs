//! Seeded properties and fuzzing.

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

use image_oracle::{compare, pnm, tolerance_for, KnownList};
use support::{grey, Rng};

fn random_image(rng: &mut Rng, width: u32, height: u32) -> pixel_container::PixelContainer {
    let mut image = grey(width, height, 0);
    for byte in &mut image.data {
        *byte = rng.next() as u8;
    }
    image
}

/// The metrics agree with the naive definition, are symmetric in size and are
/// zero exactly on equal images; a passing result really is within bounds.
#[test]
fn metrics_match_their_definition() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let (w, h) = (1 + rng.below(9) as u32, 1 + rng.below(9) as u32);
        let a = random_image(&mut rng, w, h);
        let mut b = a.clone();
        for _ in 0..rng.below(4) {
            let at = rng.below(b.data.len());
            b.data[at] = b.data[at].wrapping_add(rng.below(5) as u8);
        }
        let ab = compare(&a, &b).unwrap();
        let ba = compare(&b, &a).unwrap();
        assert_eq!(ab, ba);
        let differences: Vec<u8> = a
            .data
            .iter()
            .zip(&b.data)
            .map(|(x, y)| x.abs_diff(*y))
            .collect();
        assert_eq!(ab.max, *differences.iter().max().unwrap());
        assert_eq!(
            ab.sum,
            differences.iter().map(|&d| u64::from(d)).sum::<u64>()
        );
        assert_eq!(ab.first_difference.is_none(), a == b);
        let rule = tolerance_for(gallery_corpus::Format::Jpeg);
        let within = ab.max == 0 || (ab.max <= 3 && (ab.sum as f64) / (ab.samples as f64) < 0.6);
        assert_eq!(rule.allows(&ab), within, "seed {seed}");
    }
}

/// Writing a PPM and reading it back is the identity.
#[test]
fn pnm_round_trips() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let (w, h) = (1 + rng.below(20) as u32, 1 + rng.below(20) as u32);
        let mut image = random_image(&mut rng, w, h);
        let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
        for pixel in image.data.chunks_mut(4) {
            file.extend_from_slice(&pixel[..3]);
            pixel[3] = 255;
        }
        assert_eq!(pnm::parse(&file, 400).unwrap(), image);
    }
}

#[test]
fn fuzz_pnm_and_known_list_never_panic_or_exceed_limits() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        for _ in 0..500 {
            let mut bytes = match rng.below(3) {
                0 => b"P6 3 2 255\n".to_vec(),
                1 => b"P5\n#x\n2 2\n255\n".to_vec(),
                _ => b"a\tpixels\tcrash\thttps://x\n".to_vec(),
            };
            bytes.extend((0..rng.below(24)).map(|_| rng.next() as u8));
            for _ in 0..rng.below(4) {
                let at = rng.below(bytes.len());
                let alphabet = b" 0123456789#\n\tP6\xff";
                bytes[at] = alphabet[rng.below(alphabet.len())];
            }
            if let Ok(image) = pnm::parse(&bytes, 64) {
                assert!(u64::from(image.width) * u64::from(image.height) <= 64);
                assert_eq!(
                    image.data.len() as u64,
                    4 * u64::from(image.width * image.height)
                );
            }
            let _ = KnownList::parse(&bytes);
        }
    }
}
