//! `, trimmed` (SAFEX20 §4.8).
//!
//! The oracle is the standard library: a trimmed capture must be the raw one
//! of the same pattern, cut by `str::trim_matches` with the six ASCII
//! whitespace characters, on every capture of every match.

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeId, ValueModifier};
use safex_vm::{
    modelled_step_bound, CheckedPattern, Extent, Ir, Limits, MatchError, NodeKind, Pattern,
    TemplatePart,
};
use std::ops::Range;

const SIX: [char; 6] = ['\t', '\n', '\u{b}', '\u{c}', '\r', ' '];
/// Letters, all six whitespace characters, and two that are not in the set:
/// U+00A0 and U+2028.
const ALPHABET: [char; 11] = [
    'a', 'b', ' ', ' ', '\t', '\n', '\u{b}', '\u{c}', '\r', '\u{a0}', '\u{2028}',
];
const TEXTS: u64 = 20_000;
const SEED: u64 = 0x5AFE_2100_0013;

fn capture(ir: &mut Ir, name: &str, child: NodeId, modifier: ValueModifier) -> NodeId {
    ir.add(NodeKind::Capture {
        name: vec![name.to_owned()],
        child,
        modifier,
    })
}

/// Any character but those listed.
fn but(ir: &mut Ir, excluded: &[char]) -> NodeId {
    let mut ranges = Vec::new();
    let mut low = 0;
    let mut cuts: Vec<u32> = excluded.iter().map(|&c| u32::from(c)).collect();
    cuts.extend(0xD800..=0xDFFF);
    cuts.sort_unstable();
    for cut in cuts {
        if cut > low {
            ranges.push((low, cut - 1));
        }
        low = cut + 1;
    }
    ranges.push((low, 0x10_FFFF));
    ir.add(NodeKind::Set { ranges })
}

/// The shapes compared, each built with one modifier for all its captures.
fn shapes(modifier: ValueModifier) -> Vec<(&'static str, Pattern)> {
    let build = |extent, f: &dyn Fn(&mut Ir) -> NodeId| {
        let mut ir = Ir::new();
        let root = f(&mut ir);
        ir.finish(root, extent)
    };
    vec![
        (
            "the whole text",
            build(Extent::WholeText, &|ir| {
                let any = but(ir, &[]);
                let all = ir.repeat(any, 0, None);
                capture(ir, "x", all, modifier)
            }),
        ),
        (
            "runs found by a search",
            build(Extent::Search, &|ir| {
                let inside = but(ir, &['b']);
                let run = ir.repeat(inside, 1, None);
                capture(ir, "x", run, modifier)
            }),
        ),
        (
            "two captures around a character",
            build(Extent::Search, &|ir| {
                let left = but(ir, &['b']);
                let left = ir.repeat(left, 0, None);
                let left = capture(ir, "x", left, modifier);
                let middle = ir.literal("b");
                let right = but(ir, &['b']);
                let right = ir.repeat(right, 0, None);
                let right = capture(ir, "y", right, modifier);
                ir.seq(&[left, middle, right])
            }),
        ),
        (
            "an optional capture on each line",
            build(Extent::EachLine(LineFamily::Safex), &|ir| {
                let inside = but(ir, &['b', '\r', '\n']);
                let run = ir.repeat(inside, 1, None);
                let run = capture(ir, "x", run, modifier);
                let maybe = ir.repeat(run, 0, Some(1));
                let end = ir.literal("b");
                ir.seq(&[maybe, end])
            }),
        ),
        (
            "a capture inside a capture, at the start",
            build(Extent::AtStart, &|ir| {
                let space = ir.set(&[(' ', ' ')]);
                let spaces = ir.repeat(space, 0, None);
                let inside = but(ir, &['b', ' ']);
                let word = ir.repeat(inside, 1, Some(3));
                let word = capture(ir, "y", word, modifier);
                let both = ir.seq(&[spaces, word]);
                capture(ir, "x", both, modifier)
            }),
        ),
    ]
}

fn compile(p: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(p, Limits::default()).unwrap_or_else(|e| panic!("{e}: {p:?}"))
}

fn text(rng: &mut SplitMix64) -> String {
    (0..rng.bounded(12))
        .map(|_| ALPHABET[rng.bounded(ALPHABET.len() as u64) as usize])
        .collect()
}

/// Every match of `p`, however many starts its extent has.
fn matches(p: &CheckedPattern, input: &str) -> Vec<safex_vm::Match> {
    match p.find_all(input) {
        Ok(all) => all,
        Err(MatchError::OperationNotAllowed { .. }) => {
            p.find(input).expect("within budget").into_iter().collect()
        }
        Err(e) => panic!("{e}"),
    }
}

/// The rule of §4.8 written with the standard library: leading first, and an
/// all-whitespace value is empty at the raw end.
fn expected(input: &str, raw: &Range<usize>, set: &dyn Fn(char) -> bool) -> Range<usize> {
    let value = &input[raw.clone()];
    let kept = value.trim_matches(set);
    if kept.is_empty() {
        return raw.end..raw.end;
    }
    let start = raw.start + (value.len() - value.trim_start_matches(set).len());
    start..start + kept.len()
}

/// How many captures of the raw pattern, cut by `set`, differ from what the
/// trimmed pattern gives, over generated texts. Spans must always agree.
fn differences(set: &dyn Fn(char) -> bool) -> (u64, u64) {
    let (mut differing, mut compared) = (0, 0);
    let raw = shapes(ValueModifier::Raw);
    let trimmed = shapes(ValueModifier::Trimmed);
    for ((name, raw), (_, trimmed)) in raw.iter().zip(&trimmed) {
        let (raw, trimmed) = (compile(raw), compile(trimmed));
        let mut rng = SplitMix64::new(SEED);
        for _ in 0..TEXTS {
            let input = text(&mut rng);
            let (before, after) = (matches(&raw, &input), matches(&trimmed, &input));
            assert_eq!(before.len(), after.len(), "{name} {input:?}");
            assert_eq!(raw.is_match(&input), trimmed.is_match(&input));
            for (b, a) in before.iter().zip(&after) {
                assert_eq!(b.span, a.span, "{name} {input:?}");
                for (b, a) in b.captures.iter().zip(&a.captures) {
                    let wanted = b.as_ref().map(|b| expected(&input, b, set));
                    differing += u64::from(*a != wanted);
                    compared += 1;
                }
            }
        }
    }
    (differing, compared)
}

#[test]
fn every_capture_of_every_match_is_the_raw_one_trimmed() {
    let (differing, compared) = differences(&|c| SIX.contains(&c));
    assert_eq!(differing, 0);
    assert!(compared > TEXTS, "{compared}");
}

/// The controls: the oracle must see a rule that is slightly wrong.
#[test]
fn a_wrong_whitespace_set_is_caught() {
    // Unicode whitespace would also take U+00A0 and U+2028.
    assert!(differences(&char::is_whitespace).0 > 100);
    // And a set without the vertical tab would leave it.
    assert!(differences(&|c| SIX.contains(&c) && c != '\u{b}').0 > 100);
}

fn whole_capture(modifier: ValueModifier) -> CheckedPattern {
    compile(&shapes(modifier)[0].1)
}

#[test]
fn what_is_and_is_not_removed() {
    let p = whole_capture(ValueModifier::Trimmed);
    let value = |input: &str| {
        let found = p.find(input).unwrap().unwrap();
        assert_eq!(found.span, 0..input.len());
        found.captures[0].clone().unwrap()
    };
    assert_eq!(value("\t\n\u{b}\u{c}\r a b \r\u{c}\u{b}\n\t"), 6..9);
    assert_eq!(value("\u{a0}a\u{2028}"), 0..6);
    assert_eq!(value(" é "), 1..3);
    // All whitespace: empty, at the raw end.
    assert_eq!(value("   "), 3..3);
    assert_eq!(value(""), 0..0);
}

#[test]
fn replace_reads_the_trimmed_value() {
    let p = compile(&shapes(ValueModifier::Trimmed)[2].1);
    let template = [
        TemplatePart::Literal("[".into()),
        TemplatePart::Capture(vec!["y".into()]),
        TemplatePart::Literal("|".into()),
        TemplatePart::Capture(vec!["x".into()]),
        TemplatePart::Literal("]".into()),
    ];
    assert_eq!(p.replace(" k b v ", &template).unwrap(), "[v|k]");
}

/// `the same text as` compares while matching, so it reads the raw text.
#[test]
fn a_comparison_reads_the_raw_text() {
    let mut ir = Ir::new();
    let set = ir.set(&[(' ', ' '), ('a', 'a')]);
    let run = ir.repeat(set, 1, Some(4));
    let x = capture(&mut ir, "x", run, ValueModifier::Trimmed);
    let eq = ir.literal("=");
    let same = ir.same_text("x");
    let root = ir.seq(&[x, eq, same]);
    let p = compile(&ir.finish(root, Extent::WholeText));
    assert_eq!(p.is_match(" a= a"), Ok(true));
    assert_eq!(p.is_match(" a=a"), Ok(false));
    let found = p.find(" a= a").unwrap().unwrap();
    assert_eq!(found.captures, [Some(1..2)]);
}

/// Trimming costs one step for each character it reads, on the same meter as
/// matching, and no more than the model's one for each character and one.
#[test]
fn trimming_is_metered() {
    let (raw, trimmed) = (
        whole_capture(ValueModifier::Raw),
        whole_capture(ValueModifier::Trimmed),
    );
    assert_eq!(trimmed.weighted_size(), raw.weighted_size() + 1);
    for input in ["", "a", "  a  ", "        ", "a      ", "      a"] {
        let (_, before) = raw.find_with_usage(input).unwrap();
        let (_, after) = trimmed.find_with_usage(input).unwrap();
        let removed = (input.len() - input.trim_matches(' ').len()) as u64;
        let extra = after.steps - before.steps;
        assert!(
            extra >= removed && extra <= removed + 2,
            "{input:?}: {extra}"
        );
        let n = input.chars().count() as u64;
        assert!(after.steps <= modelled_step_bound(trimmed.weighted_size(), n).unwrap());
    }
    // A budget that just covers matching does not cover the trimming.
    let input = "          a          ";
    let (_, before) = raw.find_with_usage(input).unwrap();
    let limits = Limits {
        max_match_steps: before.steps,
        ..Limits::default()
    };
    let p = CheckedPattern::compile(&shapes(ValueModifier::Trimmed)[0].1, limits).unwrap();
    assert!(matches!(
        p.find(input),
        Err(MatchError::LimitExceeded { .. })
    ));
    // A yes or no answer reads no capture, so it trims nothing.
    assert_eq!(p.is_match(input), Ok(true));
}

#[test]
fn leftmost_first_refuses_it() {
    let mut p = shapes(ValueModifier::Trimmed).remove(0).1;
    p.policies.match_policy = MatchPolicy::LeftmostFirst;
    p.policies.ambiguity = AmbiguityPolicy::Report;
    let e = CheckedPattern::compile(&p, Limits::default()).expect_err("refused");
    assert_eq!(e.id.as_str(), "SFX-IR-007");
}

/// The check compares raw spans, so it refuses `spaces` before a trimmed
/// capture that may start with one, although every split gives one value.
/// This pins the over-refusal until the check knows the modifier.
#[test]
fn the_ambiguity_check_still_compares_raw_spans() {
    let mut ir = Ir::new();
    let space = ir.set(&[(' ', ' ')]);
    let spaces = ir.repeat(space, 0, None);
    let any = but(&mut ir, &[]);
    let rest = ir.repeat(any, 0, None);
    let x = capture(&mut ir, "x", rest, ValueModifier::Trimmed);
    let root = ir.seq(&[spaces, x]);
    let e = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default())
        .expect_err("over-refused");
    assert_eq!(e.id.as_str(), "SFX-AMBIG-001");
}
