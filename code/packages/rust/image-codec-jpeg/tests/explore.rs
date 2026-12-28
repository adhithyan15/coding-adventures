//! The same campaigns on any seeds, for a long or nightly run. The seeds are
//! command-line arguments:
//!
//! ```text
//! cargo test --release -p image-codec-jpeg --test explore -- --from 1000 --count 50
//! ```
//!
//! With no arguments (as in an ordinary `cargo test`) it runs nothing. A
//! failure names the seed; `--from <seed> --count 1` replays it.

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

/// The value after `flag` on the command line, or 0.
fn argument(args: &[String], flag: &str) -> u64 {
    args.iter()
        .position(|a| a == flag)
        .and_then(|at| args.get(at + 1))
        .map_or(0, |v| v.parse().expect("a number after the flag"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (from, count) = (argument(&args, "--from"), argument(&args, "--count"));
    for seed in (0..count).map(|i| from.wrapping_add(i)) {
        campaigns::mutation_campaign(seed, 20_000);
        campaigns::header_campaign(seed, 20_000);
    }
}
