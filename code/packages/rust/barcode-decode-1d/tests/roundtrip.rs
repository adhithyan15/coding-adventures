//! Round-trip properties: payload -> repository encoder -> simulated print and
//! camera -> decoder -> the same payload, and nothing else.

mod common;

use barcode_decode_1d::{Decoded, Orientation, Symbology};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::{random_label, Label, Picture, Print, ALL};

/// One random experiment.
#[derive(Clone, Debug)]
struct Case {
    label: Label,
    print: Print,
    blur: usize,
    sigma: f64,
    black: u8,
    white: u8,
    dim: f64,
    turned: bool,
    seed: u64,
}

fn between(rng: &mut SplitMix64, low: f64, high: f64) -> f64 {
    low + (high - low) * rng.bounded(1001) as f64 / 1000.0
}

/// Every fault at once, each at a random strength up to the stated maximum:
/// blur 1 pass (2 from 4 px modules), noise sigma 12, contrast down to
/// 60..180, light falling to 55%, skew 4 degrees, bar growth or shrink of 25%
/// of a module.
fn generate(symbology: Symbology, rng: &mut SplitMix64) -> Case {
    let label = random_label(symbology, rng);
    let module = between(rng, 2.0, 6.0);
    let angle = between(rng, -4.0, 4.0);
    let small = module < 3.0;
    // Two-pixel modules cannot also afford heavy growth and blur.
    let growth = between(rng, -0.25, 0.25) * module * if small { 0.4 } else { 1.0 };
    let width = (label.modules.iter().sum::<u32>() + 30) as f64 * module;
    let tilt = width * angle.to_radians().tan().abs();
    Case {
        print: Print {
            module,
            quiet: between(rng, 10.0, 16.0),
            bar_height: (between(rng, 60.0, 120.0) + tilt) as usize,
            angle,
            growth,
        },
        blur: rng.bounded(if module >= 4.0 { 3 } else { 2 }) as usize,
        sigma: between(rng, 0.0, 12.0),
        black: between(rng, 0.0, 60.0) as u8,
        white: between(rng, 180.0, 255.0) as u8,
        dim: between(rng, 0.55, 1.0),
        turned: rng.bounded(4) == 0,
        seed: rng.next_u64(),
        label,
    }
}

fn render(case: &Case) -> Picture {
    let picture = common::print_modules(&case.label.modules, case.print)
        .blur(case.blur)
        .contrast(case.black, case.white)
        .gradient(case.dim)
        .noise(case.sigma, case.seed);
    if case.turned {
        picture.quarter_turn()
    } else {
        picture
    }
}

/// Exactly one symbol, and it is the right one.
fn holds(case: &Case, decoder: &dyn Fn(&Picture) -> Vec<Decoded>) -> bool {
    let found = decoder(&render(case));
    let orientation = if case.turned {
        Orientation::Vertical
    } else {
        Orientation::Horizontal
    };
    found.len() == 1
        && case.label.matches(&found[0])
        && found[0].orientation == orientation
        && found[0].confirmations >= 2
}

fn options(num_tests: usize) -> PbtOptions {
    PbtOptions {
        num_tests,
        max_retries: 1,
        max_shrink_steps: 0,
        // Always redact: a failure reports a digest, never the input.
        is_ci: true,
    }
}

fn round_trip(symbology: Symbology) {
    let verdict = check_property(
        0xBA12_C0DE + symbology as u64,
        &options(60),
        |rng| Ok(generate(symbology, rng)),
        |case| holds(case, &|picture| picture.decode()),
        |case, _| (case, 0),
    );
    assert!(
        matches!(verdict, Verdict::Pass),
        "{symbology:?}: {verdict:?}"
    );
}

#[test]
fn code128() {
    round_trip(Symbology::Code128);
}

#[test]
fn ean13() {
    round_trip(Symbology::Ean13);
}

#[test]
fn upc_a() {
    round_trip(Symbology::UpcA);
}

#[test]
fn ean8() {
    round_trip(Symbology::Ean8);
}

#[test]
fn code39() {
    round_trip(Symbology::Code39);
}

#[test]
fn itf() {
    round_trip(Symbology::Itf);
}

#[test]
fn codabar() {
    round_trip(Symbology::Codabar);
}

/// The property must be able to fail: a decoder that loses the last character
/// of long payloads is caught.
#[test]
fn a_broken_decoder_is_caught() {
    let mutant = |picture: &Picture| {
        let mut found = picture.decode();
        for decoded in &mut found {
            if decoded.text.len() > 6 {
                decoded.text.pop();
            }
        }
        found
    };
    for symbology in ALL {
        let verdict = check_property(
            0xBA12_C0DE + symbology as u64,
            &options(20),
            |rng| Ok(generate(symbology, rng)),
            |case| holds(case, &mutant),
            |case, _| (case, 0),
        );
        assert!(!matches!(verdict, Verdict::Pass), "{symbology:?}");
    }
}
