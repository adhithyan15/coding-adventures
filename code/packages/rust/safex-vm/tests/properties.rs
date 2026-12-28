//! # Differential property tests: the VM against the oracle
//!
//! Each case draws a random M1 pattern from a seed, and an input that is in
//! turn a random string of at most eight characters and one derived from the
//! pattern's tree, then requires `is_match`, `find`, `find_all`,
//! `split` and `replace` to agree with the exhaustive matcher in
//! `support/oracle.rs`.
//!
//! Captures must be equal, and the oracle must find exactly **one** capture
//! assignment for every winning span: the ambiguity check accepted the
//! pattern. A pattern it refuses is run again with `ambiguity: report` and no
//! captures, so the VM is still tested on it.
//!
//! Every run uses a fixed seed; a failure prints it with the case number.

mod support;

use safex_vm::{
    modelled_step_bound, CheckedPattern, Limits, MatchError, Operation, Pattern, TemplatePart,
};
use std::ops::Range;
use support::generate::Gen;
use support::oracle::{all_matches, every_parse, Caps, Policy, Winner};
use support::structured::Structured;

const SEED: u64 = 0x5AFE_2100_0001;
const CASES: u64 = 30_000;

fn case(index: u64) -> (Pattern, String) {
    let mut g = Gen::new(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let (pattern, _) = support::compile_either(g.pattern());
    // Half random strings, half derived from the tree (`support/structured`):
    // the second kind reaches deep branches far more often.
    let text = if index.is_multiple_of(2) {
        g.text()
    } else {
        Structured::new(SEED ^ index).input(&pattern)
    };
    (pattern, text)
}

fn ranges(captures: &[Option<Range<usize>>]) -> Caps {
    captures
        .iter()
        .map(|c| c.as_ref().map(|r| (r.start, r.end)))
        .collect()
}

#[derive(Default, Debug)]
struct Stats {
    matched: u64,
    iterated: u64,
    several_matches: u64,
    unique_captures: u64,
    ambiguous_captures: u64,
    extents: [u64; 4],
}

/// Why a case did not pass. The negative controls count only `Mismatch`: a
/// run that merely errored is not evidence that the comparison works.
#[derive(Debug)]
enum Failure {
    /// The VM and the oracle gave different answers.
    Mismatch(String),
    /// Compiling or running failed.
    Error(String),
}

macro_rules! same {
    ($what:expr, $vm:expr, $oracle:expr) => {
        if $vm != $oracle {
            return Err(Failure::Mismatch(format!(
                "{}: vm {:?} != oracle {:?}",
                $what, $vm, $oracle
            )));
        }
    };
}

fn compare_match(m: &safex_vm::Match, w: &Winner, stats: &mut Stats) -> Result<(), Failure> {
    same!("span", (m.span.start, m.span.end), (w.start, w.end));
    let caps = ranges(&m.captures);
    if !w.captures.contains(&caps) {
        return Err(Failure::Mismatch(format!(
            "captures {caps:?} are not a parse: {:?}",
            w.captures
        )));
    }
    if !caps.is_empty() {
        if w.captures.len() == 1 {
            stats.unique_captures += 1;
        } else {
            stats.ambiguous_captures += 1;
        }
    }
    Ok(())
}

fn check(pattern: &Pattern, text: &str, policy: Policy, stats: &mut Stats) -> Result<(), Failure> {
    check_against(pattern, text, &all_matches(pattern, text, policy), stats)
}

/// Compare every operation with the expected matches.
fn check_against(
    pattern: &Pattern,
    text: &str,
    expected: &[Winner],
    stats: &mut Stats,
) -> Result<(), Failure> {
    let checked = CheckedPattern::compile(pattern, Limits::default())
        .map_err(|e| Failure::Error(format!("compile: {e}")))?;
    let fail = |e: MatchError| Failure::Error(format!("run: {e}"));

    let (is_match, usage) = checked.is_match_with_usage(text).map_err(fail)?;
    same!("is_match", is_match, !expected.is_empty());
    let bound = modelled_step_bound(checked.weighted_size(), text.chars().count() as u64);
    if Some(usage.steps) > bound {
        return Err(Failure::Error(format!(
            "steps {} exceed {bound:?}",
            usage.steps
        )));
    }

    let (found, usage) = checked.find_with_usage(text).map_err(fail)?;
    if Some(usage.steps) > bound {
        return Err(Failure::Error(format!("find steps {}", usage.steps)));
    }
    same!("find is_some", found.is_some(), !expected.is_empty());
    if let (Some(m), Some(w)) = (&found, expected.first()) {
        stats.matched += 1;
        compare_match(m, w, stats)?;
    }

    if !checked.allowed_operations().allows(Operation::FindAll) {
        same!(
            "find_all refusal",
            checked.find_all(text).err(),
            Some(MatchError::OperationNotAllowed {
                operation: Operation::FindAll
            })
        );
        return Ok(());
    }
    stats.iterated += 1;
    let all = checked.find_all(text).map_err(fail)?;
    same!("find_all count", all.len(), expected.len());
    for (m, w) in all.iter().zip(expected) {
        compare_match(m, w, stats)?;
    }
    stats.several_matches += u64::from(all.len() > 1);

    // split: the oracle's pieces are what lies between its matches.
    let mut pieces = Vec::new();
    let mut last = 0;
    for w in expected {
        pieces.push(&text[last..w.start]);
        last = w.end;
    }
    pieces.push(&text[last..]);
    same!("split", checked.split(text).map_err(fail)?, pieces);

    // replace, when every capture value is determined.
    if expected.iter().all(|w| w.captures.len() == 1) {
        let mut template = vec![TemplatePart::Literal("<".to_owned())];
        if let Some(name) = checked.capture_names().first() {
            template.push(TemplatePart::Capture(name.clone()));
        }
        let mut out = String::new();
        let mut last = 0;
        for w in expected {
            out.push_str(&text[last..w.start]);
            out.push('<');
            if let Some(Some((a, b))) = w.captures[0].first() {
                out.push_str(&text[*a..*b]);
            }
            last = w.end;
        }
        out.push_str(&text[last..]);
        same!(
            "replace",
            checked.replace(text, &template).map_err(fail)?,
            out
        );
    }
    Ok(())
}

#[test]
fn vm_agrees_with_the_oracle() {
    let mut stats = Stats::default();
    for index in 0..CASES {
        let (pattern, text) = case(index);
        stats.extents[match pattern.extent {
            safex_vm::Extent::WholeText => 0,
            safex_vm::Extent::AtStart => 1,
            safex_vm::Extent::Search => 2,
            safex_vm::Extent::EachLine(_) => 3,
        }] += 1;
        if let Err(why) = check(&pattern, &text, Policy::LeftmostLongest, &mut stats) {
            panic!(
                "seed {SEED:#x} case {index}: {why:?}\ntext {text:?}\n{:?} {:#?}",
                pattern.extent, pattern.nodes
            );
        }
    }
    println!("seed {SEED:#x}, {CASES} cases: {stats:?}");
    // Guard against a generator that makes the comparison vacuous.
    assert!(stats.matched > CASES / 3, "{stats:?}");
    assert!(stats.matched < CASES * 19 / 20, "{stats:?}");
    assert!(stats.several_matches > CASES / 20, "{stats:?}");
    assert!(stats.unique_captures > CASES / 20, "{stats:?}");
    assert_eq!(
        stats.ambiguous_captures, 0,
        "the ambiguity check let one through"
    );
    assert!(stats.extents.iter().all(|&n| n > CASES / 20), "{stats:?}");
}

/// Did the comparison find a different answer? Any other failure panics.
fn disagrees(result: Result<(), Failure>) -> bool {
    match result {
        Ok(()) => false,
        Err(Failure::Mismatch(why)) => !why.is_empty(),
        Err(Failure::Error(why)) => panic!("not a disagreement: {why}"),
    }
}

/// Negative control: a harness that cannot fail proves nothing. Against an
/// oracle with the **wrong** match rule (leftmost-first) the same comparison
/// must find a disagreement, and often.
#[test]
fn negative_control_a_leftmost_first_oracle_is_caught() {
    let mut stats = Stats::default();
    let disagreements = (0..CASES)
        .filter(|&index| {
            let (pattern, text) = case(index);
            disagrees(check(&pattern, &text, Policy::LeftmostFirst, &mut stats))
        })
        .count() as u64;
    println!("negative control: {disagreements} of {CASES} cases disagreed");
    assert!(disagreements > CASES / 100, "only {disagreements}");
}

/// Negative control for captures: give the oracle's first match the captures
/// of a **different** parse. Where the right captures are unambiguous, every
/// such swap must be noticed.
#[test]
fn negative_control_captures_from_another_parse_are_caught() {
    let mut stats = Stats::default();
    let (mut mutated, mut caught) = (0_u64, 0_u64);
    for index in 0..CASES {
        let (pattern, text) = case(index);
        let mut expected = all_matches(&pattern, &text, Policy::LeftmostLongest);
        let Some(first) = expected.first_mut() else {
            continue;
        };
        let [right] = first.captures.as_slice() else {
            continue;
        };
        let Some(other) = every_parse(&pattern, &text)
            .into_iter()
            .find(|captures| captures != right)
        else {
            continue;
        };
        first.captures = vec![other];
        mutated += 1;
        caught += u64::from(disagrees(check_against(
            &pattern, &text, &expected, &mut stats,
        )));
    }
    println!("capture control: {caught} of {mutated} swapped captures caught");
    assert!(mutated > CASES / 100, "only {mutated} cases to swap");
    assert_eq!(caught, mutated);
}
