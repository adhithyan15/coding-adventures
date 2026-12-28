//! # Properties and guarded fuzzing over arbitrary input
//!
//! The claim: for *any* strings, the encoder never panics. It returns either an
//! error or a well-formed symbol, and which of the two is decided by the
//! alphabet alone. Both engines come from `test-bootstrap` and are seeded, so
//! every run sees the same inputs.

use std::sync::atomic::{AtomicUsize, Ordering};

use codabar::{encode_codabar, expand_codabar_runs, layout_codabar, normalize_codabar};
use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target_guarded, Budgets, FuzzOptions, FuzzOutcome,
};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

#[derive(Clone, Debug)]
struct Input {
    data: String,
    start: Option<String>,
    stop: Option<String>,
}

/// The specification, written independently of the library.
fn should_encode(input: &Input) -> bool {
    let guard = |c: char| "ABCDabcd".contains(c);
    let body = |c: char| "0123456789-$:/.+".contains(c);
    let option_ok = |value: &Option<String>| {
        value
            .as_ref()
            .is_none_or(|v| v.chars().count() == 1 && v.chars().all(guard))
    };
    let chars: Vec<char> = input.data.chars().collect();
    let inner = match chars.as_slice() {
        [first, inner @ .., last] if guard(*first) && guard(*last) => inner,
        all => all,
    };
    option_ok(&input.start) && option_ok(&input.stop) && inner.iter().all(|c| body(*c))
}

/// Run every public entry point; `false` means they broke the contract.
fn holds(input: &Input) -> bool {
    let start = input.start.as_deref();
    let stop = input.stop.as_deref();
    let normalized = normalize_codabar(&input.data, start, stop);
    let encoded = encode_codabar(&input.data, start, stop);
    let runs = expand_codabar_runs(&input.data, start, stop);
    let scene = layout_codabar(&input.data, start, stop, &Default::default());

    if !should_encode(input) {
        return normalized.is_err() && encoded.is_err() && runs.is_err() && scene.is_err();
    }
    let (Ok(normalized), Ok(encoded), Ok(runs), Ok(_)) = (normalized, encoded, runs, scene) else {
        return false;
    };
    let text: String = encoded.iter().map(|s| s.ch.as_str()).collect();
    let roles_ok = encoded.iter().enumerate().all(|(i, symbol)| {
        let expected = if i == 0 {
            "Start"
        } else if i + 1 == encoded.len() {
            "Stop"
        } else {
            "Data"
        };
        format!("{:?}", symbol.role) == expected
    });
    text == normalized && encoded.len() >= 2 && roles_ok && !runs.is_empty()
}

/// Mostly alphabet characters, so that valid inputs are common, mixed with
/// multi-byte characters and arbitrary Unicode scalar values.
fn any_char(rng: &mut SplitMix64) -> char {
    const KNOWN: &[u8] = b"0123456789-$:/.+ABCDabcd";
    const AWKWARD: [char; 8] = ['é', '\u{131}', '\u{17f}', '€', '１', '😀', '\0', ' '];
    match rng.bounded(16) {
        0 => AWKWARD[rng.bounded(AWKWARD.len() as u64) as usize],
        // Surrogate code points are not `char`s; substitute the replacement.
        1 => char::from_u32(rng.bounded(0x11_0000) as u32).unwrap_or('\u{fffd}'),
        _ => KNOWN[rng.bounded(KNOWN.len() as u64) as usize] as char,
    }
}

fn any_string(rng: &mut SplitMix64, max_len: u64) -> String {
    let len = rng.bounded(max_len + 1);
    (0..len).map(|_| any_char(rng)).collect()
}

fn any_option(rng: &mut SplitMix64) -> Option<String> {
    match rng.bounded(4) {
        0 | 1 => None,
        2 => Some(["A", "B", "C", "D", "a", "d"][rng.bounded(6) as usize].to_string()),
        _ => Some(any_string(rng, 3)),
    }
}

#[test]
fn arbitrary_input_never_panics_and_is_classified_correctly() {
    let options = PbtOptions {
        num_tests: 5_000,
        max_retries: 100,
        max_shrink_steps: 1_000,
        is_ci: false,
    };
    let (accepted, refused) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let verdict = check_property(
        24_142,
        &options,
        |rng| {
            Ok(Input {
                data: any_string(rng, 8),
                start: any_option(rng),
                stop: any_option(rng),
            })
        },
        |input| {
            let tally = if should_encode(input) {
                &accepted
            } else {
                &refused
            };
            tally.fetch_add(1, Ordering::Relaxed);
            holds(input)
        },
        // Shrink by deleting one data character at a time while still failing.
        |mut input, still_holds| {
            let mut steps = 0;
            'again: loop {
                for (at, ch) in input.data.char_indices() {
                    let mut smaller = input.clone();
                    smaller.data.replace_range(at..at + ch.len_utf8(), "");
                    if !still_holds(&smaller) {
                        input = smaller;
                        steps += 1;
                        continue 'again;
                    }
                }
                return (input, steps);
            }
        },
    );
    assert_eq!(verdict, Verdict::Pass);
    // Guard against a generator that only ever exercises one side.
    let (accepted, refused) = (accepted.into_inner(), refused.into_inner());
    assert!(accepted > 200, "accepted {accepted}");
    assert!(refused > 200, "refused {refused}");
}

/// Bytes become `data`, `start` and `stop`, separated by `,` (not a Codabar
/// symbol). Invalid UTF-8 turns into U+FFFD, itself a multi-byte character.
fn decode(bytes: &[u8]) -> Input {
    let text = String::from_utf8_lossy(bytes);
    let mut parts = text.splitn(3, ',');
    Input {
        data: parts.next().unwrap_or("").to_string(),
        start: parts.next().map(str::to_string),
        stop: parts.next().map(str::to_string),
    }
}

#[test]
fn guarded_fuzz_of_every_entry_point() {
    let corpus: Vec<Vec<u8>> = ["40156", "A12B", "é1", "1é,é", ",,", "12,b,C"]
        .iter()
        .map(|seed| seed.as_bytes().to_vec())
        .collect();
    let options = FuzzOptions {
        max_iterations: 20_000,
        seed: 24_142,
        max_input_len: 64,
        base_energy: 10,
    };
    let budgets = Budgets {
        max_steps: Some(128),
        max_alloc_bytes: None,
        wall_clock: None,
        max_crash_records: std::num::NonZeroUsize::new(8),
    };
    let found = fuzz_target_guarded(&corpus, &options, &budgets, |bytes, coverage, steps| {
        let input = decode(bytes);
        for _ in input.data.chars() {
            steps.tick();
        }
        // Coarse feedback: length, and whether the input was accepted.
        coverage.record_edge(input.data.len() * 2 + usize::from(should_encode(&input)));
        if holds(&input) {
            FuzzOutcome::Pass
        } else {
            FuzzOutcome::Crash {
                kind: "contract".to_string(),
                frames: vec![],
            }
        }
    })
    .expect("no allocation budget, so no allocator is needed");
    assert!(found.is_clean(), "{:?}", found.failure_lines("codabar"));
}
