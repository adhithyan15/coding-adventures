//! # Does a byte scan meet its contract?
//!
//! Anyone may implement [`StartScan`], for instance with vector instructions
//! in a crate that allows `unsafe`, and hand it to a checked pattern. This is
//! the suite such an implementation is run against:
//!
//! ```
//! use safex_vm::{conformance::check_start_scan, SafeScan};
//!
//! check_start_scan(&SafeScan).unwrap();
//! ```
//!
//! It does two things. It calls the scanner directly on many texts and sets
//! and checks every clause of the contract, "never past" included, against a
//! plain walk over `char`s. Then it runs searches with the scanner injected,
//! by both routes, and requires the answers, the [`crate::Usage`] and the
//! errors of a search that walks every position.
//!
//! Passing is evidence on the inputs tried, not a proof.

use crate::skip_scan::{LeadSet, StartScan};
use crate::{CheckedPattern, Extent, Ir, Limits, NodeId};

/// Seeded choices: the crate has no dependencies.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}

/// Run the suite.
///
/// # Errors
///
/// What the first failing input was and what the scanner answered.
pub fn check_start_scan(scanner: &'static dyn StartScan) -> Result<(), String> {
    contract(scanner)?;
    searches(scanner)
}

/// The latest landing the contract allows: the first character whose lead
/// byte is in the set and begins below the cap, else the last boundary at or
/// below the cap.
fn latest(text: &str, from: usize, max_bytes: usize, set: &LeadSet) -> usize {
    let end = from.saturating_add(max_bytes).min(text.len());
    for (i, c) in text[from..].char_indices() {
        let at = from + i;
        if (at < end && set.contains(text.as_bytes()[at])) || at + c.len_utf8() > end {
            return at;
        }
    }
    text.len()
}

fn one(
    scanner: &dyn StartScan,
    text: &str,
    from: usize,
    max_bytes: usize,
    set: &LeadSet,
) -> Result<(), String> {
    let got = scanner.scan(text.as_bytes(), from, max_bytes, set);
    let lands = got.landing >= from
        && got.landing <= latest(text, from, max_bytes, set)
        && text.is_char_boundary(got.landing);
    if lands && got.scalars == text[from..got.landing].chars().count() as u64 {
        return Ok(());
    }
    Err(format!(
        "from {from}, at most {max_bytes} bytes of {text:?} for {set:?}: {got:?}"
    ))
}

fn set_of(chars: &str) -> LeadSet {
    let mut set = LeadSet::default();
    let mut buffer = [0; 4];
    for c in chars.chars() {
        set.insert(c.encode_utf8(&mut buffer).as_bytes()[0]);
    }
    set.classify();
    set
}

/// The greatest boundary of `text` at or below `at`.
fn boundary(text: &str, at: usize) -> usize {
    (0..=at.min(text.len()))
        .rev()
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(0)
}

/// Direct calls: one member at every place of texts whose lengths straddle
/// the block sizes a vectorised scan would use, then random inputs.
fn contract(scanner: &dyn StartScan) -> Result<(), String> {
    let mut random = Random(0x5AFE_2100_0053);
    for chars in [
        "",
        "x",
        "xy",
        "xyé",
        "0123456789",
        "0123456789x",
        "acegikmoqsuwy€😀é",
        "é€😀",
        "\n",
    ] {
        let set = set_of(chars);
        let member = chars.chars().next();
        for length in [0, 1, 8, 9, 10, 31, 32, 33, 63, 64, 65, 127, 128, 129, 300] {
            for filler in ['-', 'è'] {
                for at in 0..=length {
                    let mut text = String::new();
                    text.extend(std::iter::repeat(filler).take(at));
                    let place = text.len();
                    text.extend(member);
                    let width = text.len() - place;
                    text.extend(std::iter::repeat(filler).take(length - at));
                    let some = boundary(&text, random.below(text.len() as u64 + 1) as usize);
                    for from in [0, boundary(&text, 1), some] {
                        for max_bytes in [
                            0,
                            1,
                            place,
                            place + 1,
                            place + width,
                            random.below(text.len() as u64 + 2) as usize,
                            usize::MAX,
                        ] {
                            one(scanner, &text, from, max_bytes, &set)?;
                        }
                    }
                }
            }
        }
    }
    const LETTERS: [char; 8] = ['a', 'b', 'x', '7', ' ', 'é', '€', '😀'];
    for _ in 0..5_000 {
        let chars: String = (0..random.below(12))
            .map(|_| match random.below(3) {
                0 => char::from(random.below(128) as u8),
                _ => LETTERS[random.below(8) as usize],
            })
            .collect();
        let text: String = (0..random.below(300))
            .map(|_| match random.below(40) {
                0 => LETTERS[random.below(8) as usize],
                1..=8 => 'é',
                _ => '.',
            })
            .collect();
        let from = boundary(&text, random.below(text.len() as u64 + 1) as usize);
        let max_bytes = if random.below(2) == 0 {
            usize::MAX
        } else {
            random.below(320) as usize
        };
        one(scanner, &text, from, max_bytes, &set_of(&chars))?;
    }
    Ok(())
}

/// Searches with the scanner injected, against walking every position, under
/// several step and decode budgets.
fn searches(scanner: &'static dyn StartScan) -> Result<(), String> {
    type Build = fn(&mut Ir) -> NodeId;
    let builds: [Build; 4] = [
        |ir| ir.literal("needle"),
        |ir| {
            let (a, b) = (ir.literal("cat"), ir.literal("dog"));
            ir.choice(&[a, b])
        },
        |ir| {
            let digit = ir.set(&[('0', '9')]);
            ir.repeat(digit, 1, None)
        },
        |ir| {
            let word = ir.literal("é€");
            ir.capture("w", word)
        },
    ];
    let texts = [
        String::new(),
        "needle".to_owned(),
        format!("{}needle{}", ".".repeat(200), "é€".repeat(40)),
        format!("{}dog, cat 42 needle", "é€ 😀".repeat(30)),
        "x".repeat(500),
    ];
    let budgets = [0, 1, 2, 5, 17, 100, 1_000, u64::MAX];
    for (index, build) in builds.iter().enumerate() {
        for steps in budgets {
            for decode in budgets {
                let limits = Limits {
                    max_match_steps: steps,
                    max_iteration_steps: steps,
                    max_decode_steps: decode,
                    ..Limits::default()
                };
                let mut ir = Ir::new();
                let root = build(&mut ir);
                let pattern = ir.finish(root, Extent::Search);
                let compile = || {
                    CheckedPattern::compile(&pattern, limits)
                        .map_err(|e| format!("pattern {index} does not compile: {e}"))
                };
                let walking = compile()?.without_start_skip();
                for (route, injected) in [
                    ("checked", compile()?.with_start_scan(scanner)),
                    ("trusted", compile()?.with_trusted_start_scan(scanner)),
                ] {
                    for text in &texts {
                        let same = walking.find_with_usage(text) == injected.find_with_usage(text)
                            && walking.is_match_with_usage(text)
                                == injected.is_match_with_usage(text)
                            && walking.find_all_with_usage(text)
                                == injected.find_all_with_usage(text);
                        if !same {
                            return Err(format!(
                                "{route}: pattern {index} on {text:?}, {steps} steps, {decode} decodes"
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
