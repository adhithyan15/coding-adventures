//! Invariants P2 to P5 of the README, each with a mutant that must fail. (P1,
//! the round trips, is `roundtrip.rs`.)
//!
//! The mutants of P3 to P5 change one rule of the real pipeline through its own
//! options; the mutant of P2 shows that the damage is strong enough to matter.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use barcode_decode_1d::{
    decode_image, DecodeOptions, Decoded, Orientation, Symbology, SymbologySet,
};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::{print_modules, random_label, Label, Picture, Print, ALL};

const SEED: u64 = 0x1D_0BAD;

/// Symbologies whose checksum is mandatory.
const CHECKED: [Symbology; 4] = [
    Symbology::Code128,
    Symbology::Ean13,
    Symbology::UpcA,
    Symbology::Ean8,
];

fn run<C: Clone + std::fmt::Debug + 'static>(
    tests: usize,
    generate: impl Fn(&mut SplitMix64) -> C,
    property: impl Fn(&C) -> bool + std::panic::RefUnwindSafe,
) -> Verdict {
    let options = PbtOptions {
        num_tests: tests,
        max_retries: 1,
        max_shrink_steps: 0,
        // Always redact: a failure reports a digest, never the input.
        is_ci: true,
    };
    check_property(
        SEED,
        &options,
        |rng| Ok(generate(rng)),
        property,
        |case, _| (case, 0),
    )
}

fn read(picture: &Picture, options: &DecodeOptions) -> Vec<Decoded> {
    decode_image(picture.image(), options).expect("valid picture")
}

fn printed(label: &Label, module: f64) -> Picture {
    print_modules(
        &label.modules,
        Print {
            module,
            bar_height: 80,
            ..Print::default()
        },
    )
}

// ── P2: damage never produces another message ──────────────────────────────

#[derive(Clone, Debug)]
struct Damaged {
    label: Label,
    picture: Picture,
}

/// Blots sized in modules and placed on the label, so that they land on bars.
fn damaged(rng: &mut SplitMix64) -> Damaged {
    let symbology = CHECKED[rng.bounded(4) as usize];
    let label = random_label(symbology, rng);
    let module = 2.0 + rng.bounded(30) as f64 / 10.0;
    let mut picture = printed(&label, module);
    for _ in 0..1 + rng.bounded(8) {
        let x = rng.bounded(picture.width as u64) as usize;
        let y = rng.bounded(picture.height as u64) as usize;
        let w = 1 + rng.bounded((8.0 * module) as u64) as usize;
        let h = 1 + rng.bounded(picture.height as u64) as usize;
        let level = [0, 255, rng.bounded(256) as u8][rng.bounded(3) as usize];
        picture = picture.occlude(x, y, w, h, level);
    }
    Damaged { label, picture }
}

#[test]
fn p2_damage_never_produces_another_message() {
    let reads = AtomicUsize::new(0);
    let verdict = run(300, damaged, |case| {
        let found = read(&case.picture, &DecodeOptions::default());
        reads.fetch_add(found.len(), Ordering::Relaxed);
        // Restricted to the printed symbology: a blot can cut a shorter,
        // check-free code (ITF) out of another symbol.
        let only = DecodeOptions {
            symbologies: SymbologySet::NONE.with(case.label.symbology),
            ..DecodeOptions::default()
        };
        read(&case.picture, &only)
            .iter()
            .all(|d| case.label.matches(d))
    });
    assert_eq!(verdict, Verdict::Pass);
    // Not vacuous: plenty of damaged labels were still read.
    assert!(reads.load(Ordering::Relaxed) > 50);
}

#[test]
fn p2_mutant_damage_is_strong_enough_to_stop_reads() {
    let verdict = run(300, damaged, |case| {
        read(&case.picture, &DecodeOptions::default()).len() == 1
    });
    assert_ne!(verdict, Verdict::Pass);
}

// ── P3: quarter turns and mirroring ────────────────────────────────────────

#[derive(Clone, Debug)]
struct Turned {
    label: Label,
    picture: Picture,
    turns: u64,
    mirrored: bool,
}

fn turned(rng: &mut SplitMix64) -> Turned {
    let label = random_label(ALL[rng.bounded(7) as usize], rng);
    let mut picture = printed(&label, 3.0);
    let mirrored = rng.bounded(2) == 1;
    if mirrored {
        picture = picture.mirrored();
    }
    let turns = rng.bounded(4);
    for _ in 0..turns {
        picture = picture.quarter_turn();
    }
    Turned {
        label,
        picture,
        turns,
        mirrored,
    }
}

fn turned_reads_the_same(case: &Turned, options: &DecodeOptions) -> bool {
    let found = read(&case.picture, options);
    let orientation = if case.turns % 2 == 1 {
        Orientation::Vertical
    } else {
        Orientation::Horizontal
    };
    found.len() == 1
        && case.label.matches(&found[0])
        && found[0].orientation == orientation
        && found[0].reversed == (case.mirrored ^ (case.turns >= 2))
}

#[test]
fn p3_turning_or_mirroring_keeps_the_message() {
    let verdict = run(150, turned, |case| {
        turned_reads_the_same(case, &DecodeOptions::default())
    });
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn p3_mutant_without_the_column_pass_is_caught() {
    let verdict = run(150, turned, |case| {
        let options = DecodeOptions {
            scan_vertical: false,
            ..DecodeOptions::default()
        };
        turned_reads_the_same(case, &options)
    });
    assert_ne!(verdict, Verdict::Pass);
}

// ── P4: random stripes are not a barcode ───────────────────────────────────

/// Half the cases are free stripes, one to four modules wide. The other half
/// are shaped like the shortest ITF symbol (start, one random digit pair,
/// stop), the pattern random paper comes closest to.
fn stripes(rng: &mut SplitMix64) -> Picture {
    let modules: Vec<u32> = if rng.bounded(2) == 0 {
        let count = 9 + 2 * rng.bounded(30);
        (0..count).map(|_| 1 + rng.bounded(4) as u32).collect()
    } else {
        let body = (0..10).map(|_| 1 + 2 * rng.bounded(2) as u32);
        [1, 1, 1, 1]
            .into_iter()
            .chain(body)
            .chain([3, 1, 1])
            .collect()
    };
    let print = Print {
        module: 3.0,
        bar_height: 60,
        ..Print::default()
    };
    print_modules(&modules, print)
}

#[test]
fn p4_random_stripes_read_as_nothing() {
    let verdict = run(400, stripes, |picture| {
        read(picture, &DecodeOptions::default()).is_empty()
    });
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn p4_mutant_that_believes_two_digit_itf_is_caught() {
    let verdict = run(400, stripes, |picture| {
        let options = DecodeOptions {
            min_itf_digits: 2,
            ..DecodeOptions::default()
        };
        read(picture, &options).is_empty()
    });
    assert_ne!(verdict, Verdict::Pass);
}

// ── P5: a picture cannot confirm itself ────────────────────────────────────

/// A clean label only one to five pixels high.
fn thin(rng: &mut SplitMix64) -> Picture {
    let label = random_label(ALL[rng.bounded(7) as usize], rng);
    let full = printed(&label, 3.0);
    let height = 1 + rng.bounded(5) as usize;
    let row = full.height / 2 * full.width;
    Picture {
        data: full.data[row..row + full.width].repeat(height),
        width: full.width,
        height,
    }
}

fn reads_nothing_across(picture: &Picture, min_confirmations: u8) -> bool {
    let options = DecodeOptions {
        min_confirmations,
        scan_vertical: false,
        ..DecodeOptions::default()
    };
    read(picture, &options).is_empty()
}

#[test]
fn p5_a_thin_picture_cannot_agree_with_itself() {
    let verdict = run(100, thin, |p| reads_nothing_across(p, 2));
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn p5_mutant_without_the_agreement_rule_is_caught() {
    let verdict = run(100, thin, |p| reads_nothing_across(p, 1));
    assert_ne!(verdict, Verdict::Pass);
}
