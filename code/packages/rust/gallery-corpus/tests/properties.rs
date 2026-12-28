//! Seeded properties (BR10 section 4.6): invariants over generated inputs.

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

use gallery_corpus::gif::assemble;
use gallery_corpus::{check_name, Manifest, ManifestLimits};
use support::{line, Rng};

/// An accepted name never escapes: no empty, dot or option segment.
#[test]
fn accepted_names_have_only_boring_segments() {
    let alphabet = b"ab.-_/\\: %\0";
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        for _ in 0..2000 {
            let name: String = (0..rng.below(8))
                .map(|_| char::from(alphabet[rng.below(alphabet.len())]))
                .collect();
            if check_name(&name).is_ok() {
                for segment in name.split('/') {
                    assert!(!segment.is_empty(), "{name:?}");
                    assert!(!segment.starts_with(['.', '-']), "{name:?}");
                }
                assert!(!name.contains(['\\', ':', ' ', '%', '\0']), "{name:?}");
            }
        }
    }
}

/// Parsing is total and deterministic over mutated manifests, and whatever is
/// accepted respects the limits.
#[test]
fn fuzz_mutated_manifests_never_escape_the_limits() {
    let base = (line("a", "-") + &line("b", "a")).into_bytes();
    let limits = ManifestLimits::default();
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        for _ in 0..500 {
            let mut bytes = base.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(bytes.len());
                match rng.below(4) {
                    0 => bytes[at] = rng.next() as u8,
                    1 => bytes.insert(at, b"\t\n09-/.#"[rng.below(8)]),
                    2 => {
                        bytes.remove(at);
                    }
                    _ => bytes.truncate(at.max(1)),
                }
            }
            let first = Manifest::parse(&bytes, &limits);
            assert_eq!(first, Manifest::parse(&bytes, &limits));
            if let Ok(manifest) = first {
                for case in manifest.cases() {
                    assert!(case.width <= limits.max_dimension);
                    assert_eq!(check_name(&case.input), Ok(()));
                }
            }
        }
    }
}

/// Every assembled file has the framing the format requires, for every palette
/// size and a range of lengths.
#[test]
fn assembled_files_are_well_framed_for_every_palette_size() {
    for colours in 2..=256usize {
        let mut rng = Rng::new(colours as u64);
        let palette = vec![[1, 2, 3]; colours];
        let (width, height) = (1 + rng.below(40) as u16, 1 + rng.below(20) as u16);
        let indices: Vec<u8> = (0..usize::from(width) * usize::from(height))
            .map(|_| rng.below(colours) as u8)
            .collect();
        let file = assemble(width, height, &palette, &indices).unwrap();
        assert_eq!(&file[..6], b"GIF89a");
        assert_eq!(file.last(), Some(&0x3B));
        let table = 3 * colours.next_power_of_two();
        let mut at = 13 + table + 10;
        let min_code_size = file[at];
        assert!((2..=8).contains(&min_code_size));
        at += 1;
        while file[at] != 0 {
            at += 1 + usize::from(file[at]);
        }
        assert_eq!(at + 2, file.len());
    }
}
