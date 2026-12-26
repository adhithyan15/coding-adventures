//! The differential campaign (old runtime against new) from any seeds:
//!
//! ```text
//! cargo test --release -p state-machine-tokenizer --test explore -- --from 1000 --count 50
//! ```
//!
//! Without `--from` or `--count` (an ordinary `cargo test`) it runs the fixed
//! table, seeds 0..32. A failure names the generator state; seeds come only
//! from constants and arguments, never from a clock or the environment.

// Test code may relax the library's no-panic and numeric sets (BR10 §3.9).
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::string_slice,
    clippy::unwrap_used
)]

#[allow(dead_code, clippy::all, clippy::restriction)]
#[path = "reference/tokenizer_v0.rs"]
#[rustfmt::skip]
mod v0;

mod support;

#[path = "support/differential.rs"]
mod differential;

/// The fixed table every build runs.
const SEEDS: u64 = 32;

/// Cases per seed, which bounds the whole run.
const ROUNDS: u32 = 500;

/// The value after `flag` on the command line, if there is one.
fn argument(args: &[String], flag: &str) -> Option<u64> {
    let at = args.iter().position(|arg| arg == flag)?;
    let value = args.get(at + 1).and_then(|value| value.parse().ok());
    Some(value.unwrap_or_else(|| panic!("a number after {flag}")))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Asked only to list the tests: there are none to name.
    if args.iter().any(|arg| arg == "--list") {
        return;
    }
    let from = argument(&args, "--from").unwrap_or(0);
    let count = argument(&args, "--count").unwrap_or(SEEDS);
    for seed in (0..count).map(|offset| from.wrapping_add(offset)) {
        // Spread the bits, and keep the generator state off zero.
        let state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        println!("explore: seed {seed}");
        differential::campaign(state, ROUNDS);
    }
}
