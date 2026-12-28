//! # Negative controls: break the mapping, and the harness must notice
//!
//! A differential that passes proves something only if it would have failed.
//! Each control takes accepted patterns, breaks the translation the way a
//! real bug would (drop a negation, swap branch priority, treat a lazy
//! quantifier as greedy, ...), and runs the same comparison against `regex`.
//! The **catch rate** is the share of broken patterns on which some text
//! disagreed. It is below 100% because some mutants mean the same as the
//! original (reversing `a|b`), and some differences need a text nobody drew.

mod support;

use safex_regex::{compile, Options, Translation};
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy, NodeKind, PositionKind};
use safex_vm::{CheckedPattern, Limits, Pattern};
use support::{pattern, texts, Seeded, Syntax};

const SEED: u64 = 0x5AFE_2700_0004;
const CASES: u64 = 12_000;

/// Apply a mutation; `false` if the pattern has nothing for it to break.
type Mutation = fn(&str, &mut Pattern) -> bool;

fn dropped_negation(source: &str, pattern: &mut Pattern) -> bool {
    for node in &mut pattern.nodes {
        let written = &source[node.span.start..node.span.end];
        let negated = written.starts_with("[^")
            || [r"\D", r"\W", r"\S", r"\P"]
                .iter()
                .any(|p| written.starts_with(p));
        if let (true, NodeKind::Set { ranges }) = (negated, &mut node.kind) {
            let mut gaps = Vec::new();
            let mut next = 0;
            for &(low, high) in ranges.iter() {
                if low > next {
                    gaps.push((next, low - 1));
                }
                next = high + 1;
            }
            if next <= 0x10_FFFF {
                gaps.push((next, 0x10_FFFF));
            }
            // Keep clear of the surrogates, or the engine refuses the set.
            *ranges = gaps
                .into_iter()
                .flat_map(|(low, high)| {
                    [(low, high.min(0xD7FF)), (low.max(0xE000), high)]
                        .into_iter()
                        .filter(|(a, b)| a <= b)
                })
                .collect();
            return true;
        }
    }
    false
}

fn reversed_priority(_: &str, pattern: &mut Pattern) -> bool {
    let mut any = false;
    for node in &mut pattern.nodes {
        if let NodeKind::Choice(children) = &mut node.kind {
            children.reverse();
            any = true;
        }
    }
    any
}

fn longest_instead_of_first(_: &str, pattern: &mut Pattern) -> bool {
    pattern.policies.match_policy = MatchPolicy::LeftmostLongest;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    for node in &mut pattern.nodes {
        if let NodeKind::Capture { child, .. } = node.kind {
            node.kind = NodeKind::Seq(vec![child]);
        }
    }
    true
}

fn dropped_anchor(_: &str, pattern: &mut Pattern) -> bool {
    for node in &mut pattern.nodes {
        if matches!(node.kind, NodeKind::Position(_)) {
            node.kind = NodeKind::Seq(Vec::new());
            return true;
        }
    }
    false
}

fn flipped_word_boundary(_: &str, pattern: &mut Pattern) -> bool {
    for node in &mut pattern.nodes {
        if let NodeKind::Context { negated, .. } = &mut node.kind {
            *negated = !*negated;
            return true;
        }
        if let NodeKind::Position(kind) = &mut node.kind {
            *kind = match kind {
                PositionKind::WordBoundary => PositionKind::NotWordBoundary,
                PositionKind::NotWordBoundary => PositionKind::WordBoundary,
                _ => continue,
            };
            return true;
        }
    }
    false
}

fn one_round_too_few(_: &str, pattern: &mut Pattern) -> bool {
    for node in &mut pattern.nodes {
        if let NodeKind::Repeat { min, max, .. } = &mut node.kind {
            match max {
                Some(max) if *max > *min => *max -= 1,
                _ if *min > 0 => {
                    *min -= 1;
                    *max = max.map(|m| m - 1);
                }
                _ => continue,
            }
            return true;
        }
    }
    false
}

/// Compare a translation with `regex` on generated texts.
fn disagrees(expected: &regex::Regex, broken: &CheckedPattern, inputs: &[String]) -> bool {
    inputs.iter().any(|text| {
        let want = expected.find(text).map(|m| m.range());
        let got = broken.find(text).expect("within budget").map(|m| m.span);
        got != want
    })
}

/// Returns (caught, applicable).
fn run(mutation: Mutation, lazy_oracle: bool) -> (u64, u64) {
    let (mut caught, mut applicable) = (0, 0);
    for case in 0..CASES {
        let mut g = Seeded::new(SEED + case);
        let source = pattern(&mut g, Syntax::Rust);
        let Ok(re) = compile(&source, &Options::rust()) else {
            continue;
        };
        let Translation {
            pattern: original, ..
        } = re.translation().clone();
        let mut broken = original.clone();
        // With `swap_greed` the oracle reads every quantifier as lazy: what a
        // front end that compiled lazy as greedy would be compared against.
        let expected = regex::RegexBuilder::new(&source)
            .swap_greed(lazy_oracle)
            .build()
            .expect("accepted patterns are valid");
        let changed = if lazy_oracle {
            original
                .nodes
                .iter()
                .any(|n| matches!(n.kind, NodeKind::Repeat { min, max, .. } if max != Some(min)))
        } else {
            mutation(&source, &mut broken)
        };
        if !changed {
            continue;
        }
        let broken = CheckedPattern::compile(&broken, Limits::default()).expect("still valid IR");
        applicable += 1;
        let (inputs, _) = texts(&mut g, &original);
        caught += u64::from(disagrees(&expected, &broken, &inputs));
    }
    (caught, applicable)
}

#[test]
fn every_broken_mapping_is_caught() {
    let none: Mutation = |_, _| true;
    let controls: [(&str, Mutation, bool, u64); 7] = [
        ("dropped negation", dropped_negation, false, 40),
        ("reversed branch priority", reversed_priority, false, 15),
        ("lazy compiled as greedy", none, true, 30),
        (
            "leftmost-longest instead of first",
            longest_instead_of_first,
            false,
            1,
        ),
        ("dropped anchor", dropped_anchor, false, 30),
        (
            "flipped word boundary or window",
            flipped_word_boundary,
            false,
            40,
        ),
        ("one repetition round too few", one_round_too_few, false, 30),
    ];
    // The harness itself: with nothing broken, nothing disagrees.
    let (caught, applicable) = run(none, false);
    assert_eq!(
        caught, 0,
        "an unbroken mapping disagreed ({applicable} patterns)"
    );
    for (name, mutation, lazy, least) in controls {
        let (caught, applicable) = run(mutation, lazy);
        let rate = 100.0 * caught as f64 / applicable as f64;
        println!("CONTROL | {name} | caught {caught} of {applicable} ({rate:.1}%)");
        assert!(applicable > 200, "{name} applied to too few patterns");
        assert!(
            caught * 100 >= applicable * least,
            "{name}: only {rate:.1}% caught"
        );
    }
}
