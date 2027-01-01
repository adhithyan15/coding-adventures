//! # Input generation, through the public API
//!
//! Two things are shown here, both against an engine that shares nothing with
//! SafeX, the `regex` crate:
//!
//! 1. **The H4 witnesses.** Hand-written regexes for everyday formats,
//!    transcribed node by node into SafeX IR, compared with a strict version.
//!    `compare` names a shortest text each wrongly accepts, or wrongly
//!    refuses. The `regex` crate confirms every witness against the regex as
//!    a person wrote it.
//! 2. **A differential.** Every example must be accepted by the regex, and
//!    every near miss refused, so the transcription and the generators are
//!    checked together.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::generate::{compare, Coverage, GenerationLimits, Generator, Rng};
use safex_vm::ir::AmbiguityPolicy;
use safex_vm::{CheckedPattern, Extent, Ir, Limits, NodeId, Pattern};
use support::structured::Structured;

struct Seeded(SplitMix64);

impl Rng for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

/// A whole-text pattern. Hand-written regexes are often ambiguous, which
/// does not change what they accept.
fn whole(build: impl Fn(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = build(&mut ir);
    let mut pattern = ir.finish(root, Extent::WholeText);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    pattern
}

fn times(ir: &mut Ir, ranges: &[(char, char)], min: u32, max: Option<u32>) -> NodeId {
    let set = ir.set(ranges);
    ir.repeat(set, min, max)
}

/// `head`, then `tail` repeated after each `separator`.
fn groups(ir: &mut Ir, ranges: &[(char, char)], lengths: &[u32], separator: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (i, &n) in lengths.iter().enumerate() {
        if i > 0 {
            out.push(ir.literal(separator));
        }
        out.push(times(ir, ranges, n, Some(n)));
    }
    out
}

const DIGIT: (char, char) = ('0', '9');
const HEX: [(char, char); 3] = [DIGIT, ('A', 'F'), ('a', 'f')];

/// `\d{1,3}(\.\d{1,3}){3}`.
fn loose_ipv4(ir: &mut Ir) -> NodeId {
    let first = times(ir, &[DIGIT], 1, Some(3));
    let dot = ir.literal(".");
    let next = times(ir, &[DIGIT], 1, Some(3));
    let pair = ir.seq(&[dot, next]);
    let rest = ir.repeat(pair, 3, Some(3));
    ir.seq(&[first, rest])
}

/// `25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9]`.
fn octet(ir: &mut Ir) -> NodeId {
    let two_five = ir.literal("25");
    let low = ir.set(&[('0', '5')]);
    let a = ir.seq(&[two_five, low]);
    let two = ir.literal("2");
    let tens = ir.set(&[('0', '4')]);
    let units = ir.set(&[DIGIT]);
    let b = ir.seq(&[two, tens, units]);
    let one = ir.literal("1");
    let tens = ir.set(&[DIGIT]);
    let units = ir.set(&[DIGIT]);
    let c = ir.seq(&[one, tens, units]);
    let lead = ir.set(&[('1', '9')]);
    let lead = ir.repeat(lead, 0, Some(1));
    let units = ir.set(&[DIGIT]);
    let d = ir.seq(&[lead, units]);
    ir.choice(&[a, b, c, d])
}

fn strict_ipv4(ir: &mut Ir) -> NodeId {
    let first = octet(ir);
    let dot = ir.literal(".");
    let next = octet(ir);
    let pair = ir.seq(&[dot, next]);
    let rest = ir.repeat(pair, 3, Some(3));
    ir.seq(&[first, rest])
}

/// `0[1-9]|1[0-2]`, or with `3[01]` and `[12]\d` for days.
fn date(ir: &mut Ir) -> NodeId {
    let two = |ir: &mut Ir, first: &str, range: (char, char)| {
        let first = ir.literal(first);
        let second = ir.set(&[range]);
        ir.seq(&[first, second])
    };
    let year = times(ir, &[DIGIT], 4, Some(4));
    let dash = ir.literal("-");
    let a = two(ir, "0", ('1', '9'));
    let b = two(ir, "1", ('0', '2'));
    let month = ir.choice(&[a, b]);
    let again = ir.literal("-");
    let a = two(ir, "0", ('1', '9'));
    let tens = ir.set(&[('1', '2')]);
    let units = ir.set(&[DIGIT]);
    let b = ir.seq(&[tens, units]);
    let c = two(ir, "3", ('0', '1'));
    let day = ir.choice(&[a, b, c]);
    ir.seq(&[year, dash, month, again, day])
}

/// One H4 case: a regex as written, its transcription, the strict version and
/// that version as a regex.
struct Case {
    name: &'static str,
    written: &'static str,
    loose: Pattern,
    strict_regex: &'static str,
    strict: Pattern,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "UUID",
            written: "^[0-9a-z]{8}-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{12}$",
            loose: whole(|ir| {
                let steps = groups(ir, &[DIGIT, ('a', 'z')], &[8, 4, 4, 4, 12], "-");
                ir.seq(&steps)
            }),
            strict_regex:
                "^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$",
            strict: whole(|ir| {
                let steps = groups(ir, &HEX, &[8, 4, 4, 4, 12], "-");
                ir.seq(&steps)
            }),
        },
        Case {
            name: "IPv4",
            written: r"^[0-9]{1,3}(\.[0-9]{1,3}){3}$",
            loose: whole(loose_ipv4),
            strict_regex: r"^(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])(\.(25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])){3}$",
            strict: whole(strict_ipv4),
        },
        Case {
            name: "hex colour",
            written: "^#?[0-9a-fA-F]{3,6}$",
            loose: whole(|ir| {
                let hash = ir.literal("#");
                let hash = ir.repeat(hash, 0, Some(1));
                let digits = times(ir, &HEX, 3, Some(6));
                ir.seq(&[hash, digits])
            }),
            strict_regex: "^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$",
            strict: whole(|ir| {
                let hash = ir.literal("#");
                let three = times(ir, &HEX, 3, Some(3));
                let six = times(ir, &HEX, 6, Some(6));
                let either = ir.choice(&[three, six]);
                ir.seq(&[hash, either])
            }),
        },
        Case {
            name: "identifier",
            written: "^[A-z0-9_]+$",
            loose: whole(|ir| times(ir, &[DIGIT, ('A', 'z')], 1, None)),
            strict_regex: "^[A-Za-z0-9_]+$",
            strict: whole(|ir| times(ir, &[DIGIT, ('A', 'Z'), ('_', '_'), ('a', 'z')], 1, None)),
        },
        Case {
            name: "date",
            written: "^[0-9]{4}-[0-9]{2}-[0-9]{2}$",
            loose: whole(|ir| {
                let steps = groups(ir, &[DIGIT], &[4, 2, 2], "-");
                ir.seq(&steps)
            }),
            strict_regex: "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$",
            strict: whole(date),
        },
    ]
}

fn compiled(pattern: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(pattern, Limits::default()).unwrap()
}

#[test]
fn compare_finds_what_hand_written_patterns_get_wrong() {
    for case in cases() {
        let written = regex::Regex::new(case.written).unwrap();
        let strict = regex::Regex::new(case.strict_regex).unwrap();
        let found = compare(
            &compiled(&case.loose),
            &compiled(&case.strict),
            &GenerationLimits::default(),
        )
        .unwrap();
        println!(
            "H4 | {} | {} | wrongly accepts {:?} | wrongly refuses {:?} | {:?}",
            case.name, case.written, found.only_first, found.only_second, found.coverage
        );
        // Either both directions have their witness, or every text of every
        // length was decided.
        assert!(
            found.coverage == Coverage::Complete || found.only_second.is_some(),
            "{}",
            case.name
        );
        let accepts = found.only_first.expect("each of these is too lax");
        assert!(written.is_match(&accepts) && !strict.is_match(&accepts));
        if let Some(refuses) = &found.only_second {
            assert!(!written.is_match(refuses) && strict.is_match(refuses));
        }
        let expected = match case.name {
            "UUID" => Some("g"),
            "identifier" => Some("["),
            _ => None,
        };
        if let Some(expected) = expected {
            assert!(accepts.contains(expected), "{accepts}");
        }
    }
}

#[test]
fn examples_and_near_misses_agree_with_the_regex_crate() {
    let (mut examples, mut misses, mut derived) = (0_u64, 0_u64, 0_u64);
    let budget = GenerationLimits {
        max_results: 600,
        random_examples: 100,
        ..GenerationLimits::default()
    };
    let mut rng = Seeded(SplitMix64::new(0x5AFE_2400_0009));
    for case in cases() {
        for (source, pattern) in [
            (case.written, &case.loose),
            (case.strict_regex, &case.strict),
        ] {
            let theirs = regex::Regex::new(source).unwrap();
            let generator = Generator::new(pattern, Limits::default(), budget).unwrap();
            let found = generator.examples(&mut rng).unwrap();
            assert!(!found.examples.is_empty(), "{source}");
            for e in &found.examples {
                assert!(theirs.is_match(&e.text), "{source}: example {:?}", e.text);
                examples += 1;
            }
            for miss in generator.near_misses(&found).unwrap().misses {
                assert!(
                    !theirs.is_match(&miss.text),
                    "{source}: miss {:?}",
                    miss.text
                );
                misses += 1;
            }
            // The independent generator, on the same transcription.
            let mut structured = Structured::new(7);
            for _ in 0..400 {
                let text = structured.input(pattern);
                assert_eq!(
                    generator.checked().is_match(&text),
                    Ok(theirs.is_match(&text)),
                    "{source}: {text:?}"
                );
                derived += 1;
            }
        }
    }
    println!("regex differential: {examples} examples, {misses} near misses, {derived} derived");
    assert!(examples > 200 && misses > 1_000);
}
