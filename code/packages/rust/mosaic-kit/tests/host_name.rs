//! The host-text helper: examples, every removed character, properties with
//! fixed seeds, and a fuzz campaign. Inputs are never printed by the fuzzer.

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::Verdict;
use mosaic_kit::{name_from_host, name_slot, Name, Origin, TextError, HOST_NAME_MAX_BYTES};
use mosaic_semantics::{check_accessible_name, NAME_MAX_BYTES};

fn clean(raw: &str) -> Result<String, TextError> {
    name_from_host(name_slot!("label"), raw, Origin::Remote).map(|name: Name| {
        name.text()
            .expect("a slot name is text")
            .as_str()
            .to_owned()
    })
}

#[test]
fn padding_is_trimmed_and_runs_collapse() {
    for (raw, want) in [
        ("Save", "Save"),
        ("  Save  ", "Save"),
        ("\tSave\r\n\u{2028}draft\u{3000}", "Save draft"),
        ("a\u{a0}\u{a0}b", "a b"),
        ("a \u{200b} b", "a b"),
    ] {
        assert_eq!(clean(raw).as_deref(), Ok(want), "{raw:?}");
    }
}

/// Each removed character, one at a time, so that a missing arm shows.
#[test]
fn each_promised_character_is_removed() {
    for c in [
        '\u{ad}',
        '\u{180e}',
        '\u{200e}',
        '\u{200f}',
        '\u{e0000}',
        '\u{e0041}',
        '\u{e007f}',
    ] {
        assert_eq!(clean(&format!("a{c}b{c}")).as_deref(), Ok("ab"), "{c:?}");
    }
}

/// A zero-width space separates words, so it may not vanish between them
/// (issue #23967).
#[test]
fn a_zero_width_space_becomes_a_space() {
    assert_eq!(clean("new\u{200b}york").as_deref(), Ok("new york"));
}

/// Issue #23967: removing these would join their neighbours into one.
#[test]
fn a_removal_that_would_fuse_is_refused() {
    for raw in [
        "\u{1f1fa}\u{ad}\u{1f1f8}",
        "\u{1f44d}\u{ad}\u{1f3fd}",
        "\u{1100}\u{200e}\u{1161}",
        "\u{915}\u{94d}\u{ad}\u{937}",
    ] {
        assert!(
            matches!(clean(raw), Err(TextError::Forbidden { .. })),
            "{raw:?}"
        );
    }
}

/// Honest text in any script may carry a soft hyphen or a direction mark.
#[test]
fn a_hint_between_plain_letters_is_removed_in_any_script() {
    for (raw, want) in [
        ("ин\u{ad}фор", "инфор"),
        ("λό\u{ad}γος", "λόγος"),
        ("مر\u{200f}حبا", "مرحبا"),
        ("של\u{200e}ום", "שלום"),
    ] {
        assert_eq!(clean(raw).as_deref(), Ok(want), "{raw:?}");
    }
}

#[test]
fn nothing_else_is_removed() {
    // Joiners are part of words.
    assert_eq!(clean("a\u{200c}b").as_deref(), Ok("a\u{200c}b"));
    assert_eq!(
        clean("\u{1f468}\u{200d}\u{1f469}").as_deref(),
        Ok("\u{1f468}\u{200d}\u{1f469}")
    );
    // Overrides, controls that are not white space, private use and the byte
    // order mark stay, and are refused.
    for c in [
        '\u{202e}', '\u{2066}', '\0', '\u{1b}', '\u{e000}', '\u{feff}', '\u{2060}',
    ] {
        assert!(
            matches!(clean(&format!("a{c}b")), Err(TextError::Forbidden { .. })),
            "{c:?}"
        );
    }
}

/// Removing a character must not move a mark, selector or joiner onto a new
/// neighbour: `a`, soft hyphen, acute is not `á`.
#[test]
fn a_removal_that_would_reattach_is_refused() {
    for attaching in [
        '\u{301}',
        '\u{fe0f}',
        '\u{200d}',
        '\u{200c}',
        '\u{180b}',
        '\u{e0100}',
    ] {
        for removed in ['\u{ad}', '\u{200e}', '\u{200f}', '\u{180e}', '\u{e0041}'] {
            assert_eq!(
                clean(&format!("a{removed}{attaching}b")),
                Err(TextError::Forbidden { at: 1 }),
                "{removed:?} {attaching:?}"
            );
        }
    }
    // A zero-width space becomes a space, and a mark may not move onto that
    // either.
    assert_eq!(
        clean("a\u{200b}\u{301}b"),
        Err(TextError::Forbidden { at: 2 })
    );
    // Two removals in a row are no way round it.
    assert_eq!(
        clean("a\u{ad}\u{200e}\u{301}"),
        Err(TextError::Forbidden { at: 1 })
    );
    // The offset is into the cleaned string, pending space included.
    assert_eq!(
        clean("\u{200b}\u{200b}ab  \u{ad}\u{301}"),
        Err(TextError::Forbidden { at: 3 })
    );
    // A removal followed by anything else is fine, as is a mark that was
    // already where it is.
    assert_eq!(clean("a\u{ad}b\u{301}").as_deref(), Ok("ab\u{301}"));
    assert_eq!(clean("a\u{301}\u{ad}").as_deref(), Ok("a\u{301}"));
}

#[test]
fn a_name_is_never_invented() {
    for raw in ["", "   ", "\u{ad}\u{200b}\u{200e}", "\n\t", "\u{e0041}"] {
        assert_eq!(clean(raw), Err(TextError::Empty), "{raw:?}");
    }
    for raw in ["\u{3164}", "\u{2800}", "\u{fe0f}", "\u{301}"] {
        assert!(
            matches!(
                clean(raw),
                Err(TextError::Invisible | TextError::Forbidden { .. })
            ),
            "{raw:?}"
        );
    }
}

#[test]
fn both_caps_are_typed_errors() {
    let long = "a".repeat(NAME_MAX_BYTES + 1);
    assert_eq!(
        clean(&long),
        Err(TextError::TooLong {
            limit: NAME_MAX_BYTES
        })
    );
    // Padding that goes away does not count against the name's own cap.
    let padded = format!("a{}", " ".repeat(NAME_MAX_BYTES * 2));
    assert_eq!(clean(&padded).as_deref(), Ok("a"));
    let huge = " ".repeat(HOST_NAME_MAX_BYTES + 1);
    assert_eq!(
        clean(&huge),
        Err(TextError::TooLong {
            limit: HOST_NAME_MAX_BYTES
        })
    );
}

const PIECES: &[&str] = &[
    "a",
    "é",
    "保",
    " ",
    "  ",
    "\t",
    "\n",
    "\u{a0}",
    "\u{3000}",
    "\u{ad}",
    "\u{200b}",
    "\u{200c}",
    "\u{200d}",
    "\u{200e}",
    "\u{202e}",
    "\u{301}",
    "\u{fe0f}",
    "\u{3164}",
    "\u{e000}",
    "\u{e0041}",
    "\u{1f600}",
    "\0",
];

fn text(rng: &mut SplitMix64) -> Result<String, String> {
    Ok((0..rng.bounded(24))
        .map(|_| PIECES[rng.bounded(PIECES.len() as u64) as usize])
        .collect())
}

/// What is left of the input after the helper's own removals, white space
/// aside (the zero-width space becomes white space). The output must hold exactly these characters in this order.
fn kept(raw: &str) -> String {
    raw.chars()
        .filter(|&c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '\u{ad}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{e0000}'
                        ..='\u{e007f}'
                )
        })
        .collect()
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

#[test]
fn output_always_passes_the_name_rule() {
    holds(0x6b17_0001, |raw| match clean(raw) {
        Ok(name) => check_accessible_name(&name).is_ok(),
        Err(_) => true,
    });
}

#[test]
fn cleaning_twice_changes_nothing() {
    holds(0x6b17_0002, |raw| match clean(raw) {
        Ok(name) => clean(&name).as_ref() == Ok(&name),
        Err(_) => true,
    });
}

#[test]
fn nothing_is_added_and_nothing_else_is_lost() {
    holds(0x6b17_0003, |raw| match clean(raw) {
        Ok(name) => kept(&name) == kept(raw),
        Err(_) => true,
    });
}

/// Every mark, selector and joiner that survives still follows the character it
/// followed in the input.
#[test]
fn nothing_is_reattached() {
    holds(0x6b17_0004, |raw| match clean(raw) {
        Ok(name) => {
            let pairs = |text: &str| -> Vec<(char, char)> {
                text.chars()
                    .zip(text.chars().skip(1))
                    .filter(|&(_, c)| mosaic_semantics::attaches_to_previous(c))
                    .collect()
            };
            // White space may have become one plain space.
            let spaced: String = raw
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c })
                .collect();
            let before = pairs(&spaced);
            pairs(&name).iter().all(|pair| before.contains(pair))
        }
        Err(_) => true,
    });
}

#[test]
fn fuzz_the_helper_is_total() {
    const ITERATIONS: usize = 30_000;
    let corpus: Vec<Vec<u8>> = [
        &b"Save"[..],
        b"  a\xc2\xad b\n",
        b"\xe2\x80\x8b\xf3\xa0\x81\x81",
        b"a\xe2\x80\xaeb",
    ]
    .iter()
    .map(|s| s.to_vec())
    .collect();
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x6b17_1001,
        max_input_len: 4096,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len().min(2000));
        coverage.record_edge(2001 + usize::from(input.first().copied().unwrap_or(0)));
        let ok = std::panic::catch_unwind(|| {
            let raw = String::from_utf8_lossy(input);
            clean(&raw).map_or(true, |name| {
                check_accessible_name(&name).is_ok() && clean(&name) == Ok(name)
            })
        });
        match ok {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}
