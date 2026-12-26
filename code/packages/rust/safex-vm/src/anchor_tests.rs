//! # Starting one thread changes nothing but the work
//!
//! A `search` that can only match at offset 0 is run from one start
//! ([`crate::anchor`]). What it did before, a thread at every position, is
//! still there to compare with: every case is run both ways and must give the
//! same answer, and the new way must never use more of any meter. The
//! comparison is then pointed at a pattern wrongly taken for anchored, which
//! it must catch.

use crate::anchor::starts_only_at_text_start;
use crate::checked::Probed;
use crate::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, PositionKind};
use crate::program::{Assertion, Inst, Look, Program, ISA_VERSION};
use crate::skip_tests::{accept, calls, Maker};
use crate::trie::Sharing;
use crate::{modelled_step_bound, CheckedPattern, Extent, Ir, Limits, MatchError, NodeId, Pattern};
use coding_adventures_test_bootstrap::prng::SplitMix64;

const SEED: u64 = 0x5AFE_2100_0052;
const CASES: u64 = 3_000;

// --- Helpers -----------------------------------------------------------------

fn compile(policy: MatchPolicy, build: &dyn Fn(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = build(&mut ir);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = policy;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    CheckedPattern::compile(&pattern, Limits::default()).unwrap()
}

fn search(build: &dyn Fn(&mut Ir) -> NodeId) -> CheckedPattern {
    compile(MatchPolicy::LeftmostLongest, build)
}

/// `^` then `word`.
fn anchored(ir: &mut Ir, word: &str) -> NodeId {
    let (at, word) = (ir.position(PositionKind::StartOfText), ir.literal(word));
    ir.seq(&[at, word])
}

/// Run `text` both ways under the pattern's limits. The first difference in
/// what they answer, or meter on which the new way used more.
fn differs(old: &CheckedPattern, new: &CheckedPattern, text: &str) -> Option<String> {
    calls(new).into_iter().find_map(|call| {
        let before: Probed = old.probe(call, text);
        let after: Probed = new.probe(call, text);
        let (b, a) = (before.usage, after.usage);
        let no_more = a.steps <= b.steps
            && a.decode_steps <= b.decode_steps
            && a.peak_threads <= b.peak_threads
            && a.workspace_bytes == b.workspace_bytes
            && a.memo_bytes <= b.memo_bytes;
        (before.answer != after.answer || !no_more)
            .then(|| format!("{call:?} on {text:?}: everywhere {before:?}, one start {after:?}"))
    })
}

fn check(pattern: &CheckedPattern, texts: &[&str]) {
    for text in texts {
        assert_eq!(differs(&pattern.seeding_everywhere(), pattern, text), None);
    }
}

const TEXTS: [&str; 12] = [
    "", "a", "b", "ab", "abc", "xabc", "abab", "aaab", "b\nabc", "a\r\nab", "éabc", "abcabc",
];

// --- Which patterns are anchored ---------------------------------------------

#[test]
fn an_anchored_literal_is_anchored() {
    let p = search(&|ir| anchored(ir, "abc"));
    assert!(p.is_text_anchored());
    assert!(!search(&|ir| ir.literal("abc")).is_text_anchored());
    check(&p, &TEXTS);
    assert_eq!(p.find("abcabc").unwrap().unwrap().span, 0..3);
    assert!(p.find("xabc").unwrap().is_none());
}

#[test]
fn every_branch_must_be_anchored() {
    let both = search(&|ir| {
        let (a, b) = (anchored(ir, "a"), anchored(ir, "b"));
        ir.choice(&[a, b])
    });
    assert!(both.is_text_anchored());
    check(&both, &TEXTS);
    for first in [true, false] {
        let one = search(&|ir| {
            let (a, b) = (anchored(ir, "a"), ir.literal("b"));
            ir.choice(&if first { [a, b] } else { [b, a] })
        });
        assert!(!one.is_text_anchored());
        check(&one, &TEXTS);
        assert_eq!(one.find("xxb").unwrap().unwrap().span, 2..3);
    }
}

#[test]
fn anchors_inside_groups_and_repeats() {
    // (^a) captured, then b: under both match policies, each with
    // the ambiguity policy it needs when there are captures.
    for policy in [MatchPolicy::LeftmostLongest, MatchPolicy::LeftmostFirst] {
        let mut ir = Ir::new();
        let a = anchored(&mut ir, "a");
        let group = ir.capture("x", a);
        let b = ir.literal("b");
        let root = ir.seq(&[group, b]);
        let mut pattern = ir.finish(root, Extent::Search);
        pattern.policies.match_policy = policy;
        if policy == MatchPolicy::LeftmostFirst {
            pattern.policies.ambiguity = AmbiguityPolicy::Report;
        }
        let captured = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
        assert!(captured.is_text_anchored());
        check(&captured, &TEXTS);
        let found = captured.find("abab").unwrap().unwrap();
        assert_eq!((found.span, found.captures), (0..2, vec![Some(0..1)]));
    }

    // Rounds that must happen carry the anchor; rounds that may not, do not.
    for (min, max, expected) in [
        (1, None, true),
        (1, Some(3), true),
        (2, Some(2), true),
        (0, None, false),
        (0, Some(1), false),
    ] {
        let p = search(&|ir| {
            let a = anchored(ir, "a");
            let repeat = ir.repeat(a, min, max);
            let b = ir.literal("b");
            ir.seq(&[repeat, b])
        });
        assert_eq!(p.is_text_anchored(), expected, "{{{min},{max:?}}}");
        check(&p, &TEXTS);
    }

    // The anchor after what may be empty, and after what reads.
    let after_nothing = search(&|ir| {
        let empty = ir.seq(&[]);
        let a = anchored(ir, "a");
        ir.seq(&[empty, a])
    });
    assert!(after_nothing.is_text_anchored());
    let late = search(&|ir| {
        let (a, rest) = (ir.literal("a"), anchored(ir, "b"));
        ir.seq(&[a, rest])
    });
    assert!(!late.is_text_anchored());
    check(&late, &TEXTS);
}

#[test]
fn what_may_match_anywhere_is_not_anchored() {
    let empty = search(&|ir| ir.seq(&[]));
    assert!(!empty.is_text_anchored());
    check(&empty, &TEXTS);
    assert_eq!(empty.find_all("ab").unwrap().len(), 3);

    for kind in [
        PositionKind::EndOfText,
        PositionKind::StartOfLine(LineFamily::Safex),
        PositionKind::EndOfLine(LineFamily::Safex),
        PositionKind::WordBoundary,
        PositionKind::NotWordBoundary,
    ] {
        let p = search(&|ir| {
            let (at, a) = (ir.position(kind), ir.literal("a"));
            ir.seq(&[at, a])
        });
        assert!(!p.is_text_anchored(), "{kind:?}");
        check(&p, &TEXTS);
    }
    let scan = search(&|ir| ir.scan_up_to(&["a"], true));
    assert!(!scan.is_text_anchored());
}

/// Alone, the empty match at offset 0: one, and found without reading on.
#[test]
fn a_bare_anchor_matches_once() {
    let p = search(&|ir| ir.position(PositionKind::StartOfText));
    assert!(p.is_text_anchored());
    check(&p, &TEXTS);
    assert_eq!(p.find_all("abc").unwrap().len(), 1);
    assert_eq!(p.split("abc").unwrap(), ["", "abc"]);
}

/// Tests before the anchor are followed as tests that may pass.
#[test]
fn a_test_before_the_anchor_does_not_hide_it() {
    for (behind, negated) in [(true, false), (true, true), (false, false), (false, true)] {
        let p = search(&|ir| {
            let child = ir.literal("a");
            let window = ir.context(behind, negated, child);
            let rest = anchored(ir, "a");
            ir.seq(&[window, rest])
        });
        assert!(p.is_text_anchored(), "{behind} {negated}");
        check(&p, &TEXTS);
    }
    // But a window alone does not anchor, whatever it holds.
    let inside = search(&|ir| {
        let child = anchored(ir, "a");
        let window = ir.context(true, false, child);
        let b = ir.literal("b");
        ir.seq(&[window, b])
    });
    assert!(!inside.is_text_anchored());
    check(&inside, &TEXTS);
}

/// Each instruction on its own, between the start and `Match`.
#[test]
fn the_walk_reads_every_instruction() {
    let program = |insts: Vec<Inst>| Program {
        version: ISA_VERSION,
        extent: Extent::Search,
        policies: crate::ir::Policies::default(),
        insts,
        classes: Vec::new(),
        tables: Vec::new(),
        scans: Vec::new(),
        looks: vec![Look {
            behind: true,
            negated: false,
            exit: 1,
            chars: 0,
            cost: 0,
        }],
        obliging: false,
        slot_count: 2,
        history: false,
    };
    let anchor = Inst::Assert(Assertion::StartOfText);
    let is = |insts| starts_only_at_text_start(&program(insts));
    assert!(is(vec![anchor, Inst::Match]));
    // A loop with no way out reads nothing, and finishes nothing.
    assert!(is(vec![Inst::Jmp(0)]));
    for passes in [
        Inst::Jmp(1),
        Inst::Save(0),
        Inst::Assert(Assertion::EndOfText),
        Inst::Assert(Assertion::WordBoundary),
        Inst::Look(0),
    ] {
        assert!(is(vec![passes, anchor, Inst::Match]), "{passes:?}");
        assert!(!is(vec![passes, Inst::Match]), "{passes:?}");
    }
    for reads in [
        Inst::Char('a'),
        Inst::Class(0),
        Inst::Switch(0),
        Inst::Scan(0),
        Inst::EqualText(0, 4),
        Inst::Oblige(0, 0),
        Inst::RecallStart,
        Inst::Match,
    ] {
        assert!(!is(vec![reads, anchor, Inst::Match]), "{reads:?}");
    }
    // What cannot be read is not anchored.
    assert!(!is(vec![Inst::Jmp(9)]));
    assert!(!is(vec![Inst::Look(9), anchor]));
}

/// The other extents already start one thread, and are left as they were.
#[test]
fn other_extents_are_unchanged() {
    for extent in [Extent::WholeText, Extent::AtStart] {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let p = CheckedPattern::compile(&ir.finish(a, extent), Limits::default()).unwrap();
        check(&p, &TEXTS);
    }
}

// --- The work ----------------------------------------------------------------

/// The point of it all: a miss costs the same on any length of text.
#[test]
fn an_anchored_miss_costs_the_same_on_any_text() {
    for policy in [MatchPolicy::LeftmostLongest, MatchPolicy::LeftmostFirst] {
        let p = compile(policy, &|ir| anchored(ir, "abc"));
        let used = |n: usize| {
            let text = "x".repeat(n);
            let (found, one) = p.is_match_with_usage(&text).unwrap();
            let (all, many) = p.find_all_with_usage(&text).unwrap();
            assert!(!found && all.is_empty());
            (one, many)
        };
        let (short, long) = (used(10), used(1_000_000));
        assert_eq!(short, long);
        assert!(long.0.steps <= p.weighted_size(), "{long:?}");
        assert_eq!(long.0.decode_steps, 1);
        // Before, both grew with the text.
        let text = "x".repeat(1_000);
        let (_, before) = p.seeding_everywhere().is_match_with_usage(&text).unwrap();
        assert!(before.steps > 1_000 && before.decode_steps == 1_000);
    }
}

/// After a match, `find_all` does not go looking for another.
#[test]
fn find_all_over_an_anchored_hit_stops_at_the_hit() {
    let p = search(&|ir| anchored(ir, "ab"));
    let text = format!("ab{}", "ab".repeat(100_000));
    let (all, used) = p.find_all_with_usage(&text).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(used.decode_steps, 2);
    assert!(used.steps <= modelled_step_bound(p.weighted_size(), 2).unwrap());
    check(&p, &[&text[..200]]);
}

/// A budget too small for the old walk is now enough, and one too small for
/// the pattern still refuses.
#[test]
fn budgets_still_hold() {
    let p = search(&|ir| anchored(ir, "abc"));
    let text = "x".repeat(10_000);
    let (_, used) = p.is_match_with_usage(&text).unwrap();
    let under = |steps: u64| {
        let limits = Limits {
            max_match_steps: steps,
            ..Limits::default()
        };
        p.with_limits(limits).is_match(&text)
    };
    assert_eq!(under(used.steps), Ok(false));
    assert!(matches!(
        under(used.steps - 1),
        Err(MatchError::LimitExceeded { .. })
    ));
}

// --- The differential --------------------------------------------------------

/// A pattern with anchors where they make a difference to the question.
fn pattern(maker: &mut Maker) -> Pattern {
    maker.captures = 0;
    let mut ir = Ir::new();
    let branch = |maker: &mut Maker, ir: &mut Ir| {
        let head = maker.head(ir);
        let rest = maker.node(ir, 3, false);
        match maker.below(6) {
            // Mostly anchored, some not, some anchored too late.
            0..=2 => {
                let at = ir.position(PositionKind::StartOfText);
                ir.seq(&[at, head, rest])
            }
            3 => {
                let at = ir.position(PositionKind::StartOfText);
                let at = ir.repeat(at, maker.below(2) as u32, Some(1));
                ir.seq(&[at, head, rest])
            }
            4 => {
                let at = ir.position(PositionKind::StartOfText);
                ir.seq(&[head, at, rest])
            }
            _ => ir.seq(&[head, rest]),
        }
    };
    let root = match maker.below(4) {
        0 => {
            let (a, b) = (branch(maker, &mut ir), branch(maker, &mut ir));
            ir.choice(&[a, b])
        }
        1 => {
            let a = branch(maker, &mut ir);
            let min = maker.below(3) as u32;
            ir.repeat(a, min, Some(2))
        }
        2 => maker.node(&mut ir, 4, false),
        _ => branch(maker, &mut ir),
    };
    let mut pattern = ir.finish(root, Extent::Search);
    if maker.below(2) == 0 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    pattern
}

fn case(index: u64) -> Option<(CheckedPattern, Vec<String>)> {
    let mut maker = Maker {
        rng: SplitMix64::new(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15))),
        captures: 0,
    };
    let pattern = pattern(&mut maker);
    let sharing = if index.is_multiple_of(3) {
        Sharing::Off
    } else {
        Sharing::Trie
    };
    let checked = accept(pattern, sharing)?;
    let texts = (0..6).map(|_| maker.text()).collect();
    Some((checked, texts))
}

#[test]
fn one_start_changes_no_answer() {
    let (mut anchored, mut other) = (0_u64, 0_u64);
    for index in 0..CASES {
        let Some((pattern, texts)) = case(index) else {
            continue;
        };
        if pattern.is_text_anchored() {
            anchored += 1;
        } else {
            other += 1;
        }
        let everywhere = pattern.seeding_everywhere();
        for text in &texts {
            assert_eq!(
                differs(&everywhere, &pattern, text),
                None,
                "case {index} of seed {SEED:#x}"
            );
        }
    }
    assert!(
        anchored > 300 && other > 300,
        "{anchored} anchored, {other} not"
    );
}

/// The negative control: a pattern with one anchored branch, searched from one
/// start all the same, is caught, on its witness and on generated cases.
#[test]
fn taking_one_anchored_branch_for_all_is_caught() {
    let p = search(&|ir| {
        let (a, b) = (anchored(ir, "a"), ir.literal("b"));
        ir.choice(&[a, b])
    });
    assert!(differs(&p.seeding_everywhere(), &p.seeding_once(), "xxb").is_some());
    let generated = (0..CASES).filter_map(case).any(|(pattern, texts)| {
        texts.iter().any(|text| {
            differs(&pattern.seeding_everywhere(), &pattern.seeding_once(), text).is_some()
        })
    });
    assert!(generated);
}
