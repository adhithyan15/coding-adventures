//! Coverage-guided mutation of valid and hostile JPEG files (VER06 engine).
//!
//! For any bytes at all, the decoder must
//!
//! 1. return rather than panic,
//! 2. return an image no larger than the limit, with `width * height * 4`
//!    bytes of pixels, and
//! 3. request no more heap than a frame within the limit needs.
//!
//! The campaigns are seeded and count iterations, never time, so a run is
//! reproducible. Every build runs the fixed table below; `explore.rs` runs
//! any other seeds.
//!
//! The engine's coverage map is fed from what the decoder reports (which
//! error, or which dimensions and pixels), since stable Rust has no built-in
//! edge instrumentation to plug in.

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

#[path = "support/fuzz.rs"]
mod campaigns;
mod support;

use coding_adventures_test_bootstrap::install_counting_allocator;

install_counting_allocator!();

/// The fixed seed table (BR10 §4.6). A seed that ever fails is appended with
/// a comment saying what it found.
const SEEDS: std::ops::Range<u64> = 0..32;

#[test]
fn cwe_248_mutated_and_random_files_return_within_the_limits() {
    for seed in SEEDS {
        campaigns::mutation_campaign(seed, 700);
    }
}

#[test]
fn random_header_fields_never_panic_or_overshoot_the_limits() {
    let mut decoded = 0;
    for seed in SEEDS {
        decoded += campaigns::header_campaign(seed, 700);
    }
    // The field values are not all rejected up front: some reach the scan.
    println!("decoded={decoded}");
    assert!(decoded > 0);
}
