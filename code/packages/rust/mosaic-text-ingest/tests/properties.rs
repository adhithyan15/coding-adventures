//! Properties with fixed seeds (VER05 engine), 3000 cases each.

mod common;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use common::{policies, promises_hold, PIECES};
use mosaic_text_ingest::{ingest, Limits, Origin, Shape};

fn text(rng: &mut SplitMix64) -> Result<String, String> {
    Ok((0..rng.bounded(24))
        .map(|_| PIECES[rng.bounded(PIECES.len() as u64) as usize])
        .collect())
}

fn holds(seed: u64, property: fn(&String) -> bool) {
    let options = PbtOptions {
        num_tests: 3000,
        is_ci: true,
        ..PbtOptions::default()
    };
    let verdict = check_property(seed, &options, text, property, |value, _| (value, 0));
    assert_eq!(verdict, Verdict::Pass);
}

fn under(raw: &str, max_bytes: usize, max_chars: usize) -> bool {
    for limits in policies(max_bytes, max_chars) {
        promises_hold(raw.as_bytes(), &limits);
    }
    true
}

#[test]
fn small_caps_are_never_passed() {
    holds(0x9706_0001, |raw| {
        under(raw, 7, 3) && under(raw, 1, 9) && under(raw, 0, 0)
    });
}

#[test]
fn medium_caps_are_never_passed_and_ingest_is_idempotent() {
    holds(0x9706_0002, |raw| {
        under(raw, 20, 8) && under(raw, 1000, 1000)
    });
}

/// Words are never fused and visible characters are neither added nor lost.
#[test]
fn the_visible_characters_are_exactly_those_of_the_input() {
    holds(0x9706_0003, |raw| {
        let visible = |s: &str| -> String {
            s.chars()
                .filter(|&c| !c.is_whitespace() && !matches!(c, '\u{ad}' | '\u{200b}'))
                .collect()
        };
        [Shape::Label, Shape::Line, Shape::Block]
            .into_iter()
            .all(|shape| {
                let limits = Limits {
                    shape,
                    ..Limits::default()
                };
                match ingest(raw, Origin::User, &limits) {
                    Ok(out) => {
                        let words = |s: &str| {
                            s.split(|c: char| c.is_whitespace() || c == '\u{200b}')
                                .filter(|w| !visible(w).is_empty())
                                .count()
                        };
                        visible(out.as_str()) == visible(raw) && words(out.as_str()) == words(raw)
                    }
                    Err(_) => true,
                }
            })
    });
}
