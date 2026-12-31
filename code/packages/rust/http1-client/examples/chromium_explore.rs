//! A deep run of the Chromium oracle (`tests/oracle/mod.rs`):
//! `cargo run --release --example chromium_explore -- <seed> <count>`.
//! The seed and count are arguments, never read from the environment.

#![allow(clippy::unwrap_used, clippy::print_stdout)]

#[path = "../tests/oracle/mod.rs"]
mod oracle;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut number = |default| args.next().map_or(default, |a| a.parse().unwrap());
    let (seed, count) = (number(0), number(100_000));
    let mut tally = oracle::Tally::default();
    oracle::explore(seed, usize::try_from(count).unwrap(), &mut tally);
    println!("seed {seed}, {count} cases: {tally:?}");
}
