//! Attacks on the layer below the pixels.
//!
//! Every symbology decoder consumes a list of run widths. Pixel fuzzing only
//! reaches the lists that thresholding happens to produce, so here the lists
//! are made up directly: any widths a scanline of [`MAX_DIMENSION`] pixels
//! could yield, including zeros, giants and damaged real symbols. Run in debug,
//! where an integer overflow (CWE-190) or a bad index (CWE-129/617) panics.

use crate::runs::{Runs, UNIT};
use crate::symbol::{Budget, Hit, MAX_CHARACTERS};
use crate::testing::{ean8_runs, runs_from_modules, values_to_runs};
use crate::{hits, DecodeOptions, MAX_DIMENSION};
use alloc::vec::Vec;
use coding_adventures_test_bootstrap::prng::SplitMix64;

/// The longest line, in sub-pixel units: the sum of all widths never exceeds it.
const LINE: u32 = MAX_DIMENSION as u32 * UNIT;

fn check(widths: Vec<u32>) {
    let mut left = LINE;
    let mut bounded: Vec<u32> = widths
        .into_iter()
        .map(|w| {
            let w = w.min(left);
            left -= w;
            w
        })
        .collect();
    // The list starts and ends with a space.
    if bounded.len().is_multiple_of(2) {
        bounded.push(0);
    }
    let runs = Runs::from_widths(bounded);
    let options = DecodeOptions {
        min_itf_digits: 2,
        ..DecodeOptions::default()
    };
    for runs in [&runs, &runs.reversed()] {
        let mut budget = Budget { remaining: 100_000 };
        let mut found: Vec<Hit> = Vec::new();
        hits(runs, &options, &mut budget, &mut found);
        for hit in found {
            // Progress (CWE-835) and bounded output (CWE-400/770).
            assert!(hit.first_run < hit.end_run && hit.end_run < runs.widths.len());
            assert!(hit.text.chars().count() <= 2 * MAX_CHARACTERS + 4);
        }
    }
}

fn width(rng: &mut SplitMix64, unit: u32) -> u32 {
    match rng.bounded(12) {
        0 => 0,
        1 => 1,
        2 => LINE,
        3 => rng.bounded(u64::from(LINE)) as u32,
        4..=7 => unit * (1 + rng.bounded(4) as u32),
        _ => unit + rng.bounded(u64::from(unit) + 1) as u32,
    }
}

#[test]
fn arbitrary_run_lists() {
    let mut rng = SplitMix64::new(0x129);
    for _ in 0..4000 {
        let unit = 1 + rng.bounded(2000) as u32;
        let n = rng.bounded(400) as usize;
        check((0..n).map(|_| width(&mut rng, unit)).collect());
    }
}

#[test]
fn damaged_symbols_as_run_lists() {
    let mut seeds = alloc::vec![
        values_to_runs(&[104, 33, 34, 35], 3),
        values_to_runs(&[105, 102, 12, 34], 2),
        ean8_runs("96385074", 3),
    ];
    for encoded in [
        ean_13::expand_ean13_runs("4006381333931"),
        upc_a::expand_upc_a_runs("036000291452"),
    ] {
        seeds.push(runs_from_modules(&encoded.unwrap(), 3));
    }
    seeds.push(runs_from_modules(
        &code39::expand_code39_runs("HELLO").unwrap(),
        3,
    ));
    seeds.push(runs_from_modules(
        &codabar::expand_codabar_runs("1234", None, None).unwrap(),
        3,
    ));
    seeds.push(runs_from_modules(
        &itf::expand_itf_runs("12345670").unwrap(),
        3,
    ));
    let mut rng = SplitMix64::new(0x617);
    for seed in &seeds {
        for _ in 0..1500 {
            let mut widths = seed.widths.clone();
            for _ in 0..1 + rng.bounded(6) {
                if widths.is_empty() {
                    break;
                }
                let at = rng.bounded(widths.len() as u64) as usize;
                match rng.bounded(4) {
                    0 => widths[at] = width(&mut rng, 3 * UNIT),
                    1 => widths.truncate(at),
                    2 => {
                        widths.remove(at);
                    }
                    // Repeat a slice: symbols longer than any real one.
                    _ => {
                        let copy: Vec<u32> = widths[at..].iter().take(40).copied().collect();
                        for _ in 0..rng.bounded(30) {
                            widths.extend_from_slice(&copy);
                        }
                    }
                }
            }
            check(widths);
        }
    }
}

/// Symbols with far more data than the cap are refused, not accumulated.
#[test]
fn over_long_symbols_are_refused() {
    let mut values = alloc::vec![104usize];
    values.extend([33; MAX_CHARACTERS + 5]);
    let digits: alloc::string::String = "12".repeat(MAX_CHARACTERS);
    let options = DecodeOptions::default();
    for runs in [
        values_to_runs(&values, 2),
        runs_from_modules(&itf::expand_itf_runs(&digits).unwrap(), 2),
        runs_from_modules(
            &code39::expand_code39_runs(&"A".repeat(MAX_CHARACTERS + 5)).unwrap(),
            2,
        ),
    ] {
        let mut budget = Budget { remaining: 100_000 };
        let mut found = Vec::new();
        hits(&runs, &options, &mut budget, &mut found);
        // Nothing may carry the over-long payload. (A shorter pattern found
        // inside it must still respect the cap.)
        assert!(found.iter().all(|h| h.text.len() <= MAX_CHARACTERS + 2));
    }
}
