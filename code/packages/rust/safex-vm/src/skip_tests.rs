//! # The start skip changes nothing but the time
//!
//! Every case is run twice, walking every position and skipping, and must give
//! the same answer, the same [`Usage`] and, under every smaller budget, the
//! same error with the meters reading the same. The comparison is then pointed
//! at deliberately broken skips, each of which it must catch: a test that
//! cannot fail shows nothing.
//!
//! | Broken mode | What it gets wrong |
//! |---|---|
//! | `OneStepShort` | the charge |
//! | `SkipsNullable` | which patterns may skip |
//! | `MissingLead` | the set of first characters |
//! | `Unbounded` | the budgets |
//! | `IgnoresMemo` | the dead states iteration drops without charge |
//! | `IgnoresAdvance` | the threads still alive |

use crate::checked::{Call, Probed};
use crate::conformance::check_start_scan;
use crate::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeKind, PositionKind};
use crate::program::{Assertion, Inst, Program, ISA_VERSION};
use crate::skip::{SkipMode, StartSkip};
use crate::skip_scan::{scan_injected, Fault, LeadSet, SafeScan, Scanned, StartScan};
use crate::trie::Sharing;
use crate::{
    CheckedPattern, Extent, Ir, Limits, MatchError, MatchResource, NodeId, Operation, Pattern,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::sync::Mutex;

const SEED: u64 = 0x5AFE_2100_0051;
/// Generated cases; some are refused by the compiler.
const CASES: u64 = 3_000;
/// Up to this much use of a budget, every smaller limit is tried.
const EVERY_LIMIT_UP_TO: u64 = 800;
/// Characters of one to four bytes, and a line break.
const LETTERS: [char; 7] = ['a', 'b', 'c', 'é', '€', '😀', '\n'];

// --- The comparison ----------------------------------------------------------

/// The calls `pattern` allows.
pub(crate) fn calls(pattern: &CheckedPattern) -> Vec<Call> {
    [
        (Call::IsMatch, Operation::Matches),
        (Call::Find, Operation::Find),
        (Call::FindAll, Operation::FindAll),
        (Call::Split, Operation::Split),
        (Call::Replace, Operation::Replace),
    ]
    .into_iter()
    .filter(|&(_, operation)| pattern.allowed_operations().allows(operation))
    .map(|(call, _)| call)
    .collect()
}

/// The limits to try for a budget of which `used` was used, `q` being the
/// charge of one passed position: all of them if there are few, else those at
/// both ends and around a sample of whole positions.
fn limits_to_try(used: u64, q: u64) -> Vec<u64> {
    if used <= EVERY_LIMIT_UP_TO {
        return (0..=used).collect();
    }
    let edge = q.saturating_mul(4).min(used);
    let mut out: Vec<u64> = (0..=edge).chain(used - edge..=used).collect();
    let mut rng = SplitMix64::new(SEED ^ used);
    for _ in 0..16 {
        let at = rng.bounded(used / q + 1) * q;
        out.extend(
            [at.saturating_sub(1), at, at + 1]
                .iter()
                .filter(|&&n| n <= used),
        );
    }
    out
}

struct Outcome {
    /// The first difference found.
    difference: Option<String>,
    /// Did the second run pass over any position?
    skipped: bool,
}

/// Run `text` walking every position and in `mode`, under the pattern's own
/// limits and, with `sweep`, under every smaller step, decode and thread
/// budget.
fn differs(pattern: &CheckedPattern, mode: SkipMode, text: &str, sweep: bool) -> Outcome {
    let off = pattern.with_skip(SkipMode::Off);
    let on = pattern.with_skip(mode);
    let q = pattern
        .start_skip()
        .map_or_else(|| pattern.weighted_size(), |s| s.per_position)
        .max(1);
    let mut skipped = false;
    let mut one = |off: &CheckedPattern, on: &CheckedPattern, call: Call| {
        let expected: Probed = off.probe(call, text);
        let got = on.probe(call, text);
        skipped |= got.skipped > 0;
        assert_eq!(expected.skipped, 0, "walking skipped");
        let same = expected.answer == got.answer && expected.usage == got.usage;
        let difference = (!same).then(|| {
            format!(
                "{call:?} on {text:?} under {:?}: walking {expected:?}, {mode:?} {got:?}",
                off.limits()
            )
        });
        (difference, expected)
    };
    let mut run = || -> Option<String> {
        for call in calls(pattern) {
            let (difference, used) = one(&off, &on, call);
            if difference.is_some() {
                return difference;
            }
            if !sweep {
                continue;
            }
            let iteration = !matches!(call, Call::IsMatch | Call::Find);
            let mut under =
                |limits: Limits| one(&off.with_limits(limits), &on.with_limits(limits), call).0;
            for steps in limits_to_try(used.usage.steps, q) {
                let mut limits = off.limits();
                if iteration {
                    limits.max_iteration_steps = steps;
                } else {
                    limits.max_match_steps = steps;
                }
                if let Some(d) = under(limits) {
                    return Some(d);
                }
            }
            for decode in limits_to_try(used.usage.decode_steps, 1) {
                let mut limits = off.limits();
                limits.max_decode_steps = decode;
                if let Some(d) = under(limits) {
                    return Some(d);
                }
            }
            for threads in 0..=used.usage.peak_threads {
                let mut limits = off.limits();
                limits.max_live_threads = threads;
                if let Some(d) = under(limits) {
                    return Some(d);
                }
            }
        }
        None
    };
    let difference = run();
    Outcome {
        difference,
        skipped,
    }
}

// --- Generated cases ---------------------------------------------------------

pub(crate) struct Maker {
    pub(crate) rng: SplitMix64,
    pub(crate) captures: usize,
}

impl Maker {
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.rng.bounded(n)
    }

    fn word(&mut self, longest: u64) -> String {
        (0..1 + self.below(longest))
            .map(|_| LETTERS[self.below(LETTERS.len() as u64) as usize])
            .collect()
    }

    /// Small, large, negated and non-ASCII sets, one of them crossing U+007F.
    fn set(&mut self, ir: &mut Ir) -> NodeId {
        let ranges: &[(char, char)] = match self.below(6) {
            0 => &[('a', 'b')],
            1 => &[('é', 'é'), ('€', '€')],
            2 => &[('b', 'é')],
            3 => &[('\0', '`'), ('b', '\u{D7FF}'), ('\u{E000}', '\u{10FFFF}')],
            4 => &[('😀', '😀')],
            _ => &[('c', 'c')],
        };
        ir.set(ranges)
    }

    fn keywords(&mut self, ir: &mut Ir) -> NodeId {
        let words: Vec<NodeId> = (0..2 + self.below(3))
            .map(|_| {
                let word = self.word(3);
                ir.literal(&word)
            })
            .collect();
        ir.choice(&words)
    }

    fn assertion(&mut self) -> PositionKind {
        match self.below(6) {
            0 => PositionKind::StartOfText,
            1 => PositionKind::EndOfText,
            2 => PositionKind::StartOfLine(LineFamily::Safex),
            3 => PositionKind::EndOfLine(LineFamily::Safex),
            4 => PositionKind::WordBoundary,
            _ => PositionKind::NotWordBoundary,
        }
    }

    fn leaf(&mut self, ir: &mut Ir) -> NodeId {
        match self.below(12) {
            0..=3 => {
                let word = self.word(3);
                ir.literal(&word)
            }
            4..=6 => self.set(ir),
            7 => {
                let kind = self.assertion();
                ir.position(kind)
            }
            8 => {
                let child = self.set(ir);
                let (behind, negated) = (self.below(2) == 0, self.below(2) == 0);
                ir.context(behind, negated, child)
            }
            9 => {
                let stop = ["b", "é€", "c\n"][self.below(3) as usize];
                let include = self.below(2) == 0;
                ir.scan_up_to(&[stop], include)
            }
            10 => ir.seq(&[]),
            _ => self.keywords(ir),
        }
    }

    pub(crate) fn node(&mut self, ir: &mut Ir, depth: u32, repeated: bool) -> NodeId {
        if depth <= 1 {
            return self.leaf(ir);
        }
        match self.below(10) {
            0..=3 => self.leaf(ir),
            4..=5 => {
                let c: Vec<NodeId> = (0..2 + self.below(2))
                    .map(|_| self.node(ir, depth - 1, repeated))
                    .collect();
                ir.seq(&c)
            }
            6 => {
                let c: Vec<NodeId> = (0..2 + self.below(2))
                    .map(|_| self.node(ir, depth - 1, repeated))
                    .collect();
                ir.choice(&c)
            }
            7..=8 => {
                let min = self.below(3) as u32;
                let max = match self.below(5) {
                    0 | 1 => None,
                    k => Some(min + (k as u32 - 2)),
                };
                let child = self.node(ir, depth - 1, true);
                ir.repeat(child, min, max)
            }
            _ => {
                let child = self.node(ir, depth - 1, repeated);
                if repeated {
                    return child;
                }
                self.captures += 1;
                let name = format!("c{}", self.captures);
                ir.capture(&name, child)
            }
        }
    }

    /// A first step that usually can be skipped to.
    pub(crate) fn head(&mut self, ir: &mut Ir) -> NodeId {
        match self.below(5) {
            0 => {
                let word = self.word(3);
                ir.literal(&word)
            }
            1 => self.set(ir),
            2 => self.keywords(ir),
            3 => {
                let set = self.set(ir);
                ir.repeat(set, 1, None)
            }
            _ => {
                let word = self.word(2);
                let child = ir.literal(&word);
                ir.capture("head", child)
            }
        }
    }

    fn pattern(&mut self) -> Pattern {
        self.captures = 0;
        let mut ir = Ir::new();
        let mut extent = match self.below(12) {
            0 => Extent::WholeText,
            1 => Extent::AtStart,
            2 => Extent::EachLine(LineFamily::Safex),
            _ => Extent::Search,
        };
        let root = match self.below(12) {
            // `(?:ab)*a`: a search reads past its match, which is what fills
            // the memo of dead states.
            0 | 1 => {
                extent = Extent::Search;
                let (first, word) = [("a", "ab"), ("é", "é€"), ("c", "cb")][self.below(3) as usize];
                let word = ir.literal(word);
                let again = ir.repeat(word, 0, None);
                let last = ir.literal(first);
                ir.seq(&[again, last])
            }
            // `the same text as`, never in a search: a control.
            2 if extent != Extent::Search => {
                let set = self.set(&mut ir);
                let some = ir.repeat(set, 1, Some(3));
                let name = ir.capture("x", some);
                let dash = ir.literal("-");
                let same = ir.same_text("x");
                ir.seq(&[name, dash, same])
            }
            3 | 4 => self.node(&mut ir, 3, false),
            _ => {
                let head = self.head(&mut ir);
                let rest = self.node(&mut ir, 3, false);
                ir.seq(&[head, rest])
            }
        };
        let mut pattern = ir.finish(root, extent);
        if self.below(3) == 0 {
            pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
            pattern.policies.ambiguity = AmbiguityPolicy::Report;
        }
        pattern
    }

    /// Runs of one letter or one short word, so that there are stretches with
    /// nothing to stop at.
    pub(crate) fn text(&mut self) -> String {
        let longest = if self.below(4) == 0 { 40 } else { 12 };
        let length = self.below(longest + 1) as usize;
        let mut text = String::new();
        let mut scalars = 0;
        while scalars < length {
            let piece = match self.below(4) {
                0 => ["ab", "é€", "cb"][self.below(3) as usize].to_owned(),
                _ => LETTERS[self.below(LETTERS.len() as u64) as usize].to_string(),
            };
            for _ in 0..1 + self.below(4) {
                text.push_str(&piece);
                scalars += piece.chars().count();
            }
        }
        text.chars().take(length).collect()
    }
}

/// Compile as written, or without captures under `ambiguity: report` if the
/// pattern is ambiguous. `None` if it is refused for anything else.
pub(crate) fn accept(mut pattern: Pattern, sharing: Sharing) -> Option<CheckedPattern> {
    let limits = Limits::default();
    match CheckedPattern::compile_sharing(&pattern, limits, sharing) {
        Ok(checked) => Some(checked),
        Err(e) if e.id.as_str().starts_with("SFX-AMBIG-") => {
            for node in &mut pattern.nodes {
                if let NodeKind::Capture { child, .. } = node.kind {
                    node.kind = NodeKind::Seq(vec![child]);
                }
            }
            pattern.policies.ambiguity = AmbiguityPolicy::Report;
            CheckedPattern::compile_sharing(&pattern, limits, sharing).ok()
        }
        Err(_) => None,
    }
}

fn case(index: u64) -> Option<(CheckedPattern, Vec<String>)> {
    let mut maker = Maker {
        rng: SplitMix64::new(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15))),
        captures: 0,
    };
    let pattern = maker.pattern();
    let sharing = if index.is_multiple_of(3) {
        Sharing::Off
    } else {
        Sharing::Trie
    };
    let checked = accept(pattern, sharing)?;
    let texts = (0..3).map(|_| maker.text()).collect();
    Some((checked, texts))
}

// --- The property ------------------------------------------------------------

#[test]
fn skipping_changes_no_answer_usage_or_error() {
    let (mut compared, mut skipping) = (0_u64, 0_u64);
    for index in 0..CASES {
        let Some((pattern, texts)) = case(index) else {
            continue;
        };
        compared += 1;
        let mut skipped = false;
        for (i, text) in texts.iter().enumerate() {
            let outcome = differs(&pattern, SkipMode::Exact, text, i == 0);
            assert_eq!(outcome.difference, None, "case {index} of seed {SEED:#x}");
            skipped |= outcome.skipped;
        }
        skipping += u64::from(skipped);
    }
    // A generator that never reaches the skip would prove nothing.
    assert!(
        compared > 1_200 && skipping > 300,
        "{compared} compared, {skipping} skipped"
    );
}

/// Long texts: nothing to stop at, one place at the end, and a place at every
/// other character.
#[test]
fn skipping_changes_nothing_on_long_runs() {
    let search = |build: &dyn Fn(&mut Ir) -> NodeId| {
        let mut ir = Ir::new();
        let root = build(&mut ir);
        CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default()).unwrap()
    };
    let patterns = [
        (search(&|ir| ir.literal("needle")), "needle"),
        (
            search(&|ir| {
                let (a, b) = (ir.literal("cat"), ir.literal("dog"));
                ir.choice(&[a, b])
            }),
            "dog",
        ),
        (
            search(&|ir| {
                let digit = ir.set(&[('0', '9')]);
                ir.repeat(digit, 1, None)
            }),
            "42",
        ),
        (
            search(&|ir| {
                let word = ir.literal("é€");
                ir.capture("w", word)
            }),
            "é€",
        ),
    ];
    for (pattern, hit) in &patterns {
        for length in [1_000, 10_000] {
            let filler: String = "xz€😀 ".chars().cycle().take(length).collect();
            let at_end = format!("{filler}{hit}");
            for text in [&filler, &at_end] {
                let outcome = differs(pattern, SkipMode::Exact, text, true);
                assert_eq!(outcome.difference, None);
                assert!(outcome.skipped, "{hit} {length}");
            }
        }
        let first = hit.chars().next().unwrap();
        let often: String = [first, 'x'].iter().cycle().take(1_000).collect();
        assert_eq!(
            differs(pattern, SkipMode::Exact, &often, true).difference,
            None
        );
    }
}

// --- The negative controls ---------------------------------------------------

fn search(build: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = build(&mut ir);
    CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default()).unwrap()
}

/// `mode` is told apart from walking on the witness, where the true skip is
/// not, and on at least one generated case.
fn caught(mode: SkipMode, pattern: &CheckedPattern, text: &str) {
    assert_eq!(
        differs(pattern, SkipMode::Exact, text, true).difference,
        None
    );
    assert!(
        differs(pattern, mode, text, true).difference.is_some(),
        "{mode:?} not caught on {text:?}"
    );
    let generated = (0..CASES).filter_map(case).any(|(pattern, texts)| {
        texts
            .iter()
            .any(|t| differs(&pattern, mode, t, true).difference.is_some())
    });
    assert!(generated, "{mode:?} not caught on any generated case");
}

#[test]
fn a_charge_one_step_short_is_caught() {
    let b = search(|ir| ir.literal("b"));
    caught(SkipMode::OneStepShort, &b, "aaab");
}

#[test]
fn skipping_for_a_nullable_pattern_is_caught() {
    let stars = search(|ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    caught(SkipMode::SkipsNullable, &stars, "bbb");
}

#[test]
fn a_missing_first_character_is_caught() {
    let either = search(|ir| {
        let (x, y) = (ir.literal("x"), ir.literal("y"));
        ir.choice(&[x, y])
    });
    caught(SkipMode::MissingLead, &either, "aay");
}

#[test]
fn skipping_past_a_budget_is_caught() {
    let b = search(|ir| ir.literal("b"));
    caught(SkipMode::Unbounded, &b, "aaaa");
}

/// `(?:ab)*a`, then `a`: the first search marks offset 2 dead, so the seed
/// there costs nothing in the second.
fn reads_past_its_match() -> CheckedPattern {
    search(|ir| {
        let word = ir.literal("ab");
        let again = ir.repeat(word, 0, None);
        let last = ir.literal("a");
        ir.seq(&[again, last])
    })
}

#[test]
fn skipping_where_the_memo_prunes_is_caught() {
    caught(SkipMode::IgnoresMemo, &reads_past_its_match(), "abxxxx");
}

#[test]
fn skipping_past_a_live_thread_is_caught() {
    let ab = search(|ir| ir.literal("ab"));
    caught(SkipMode::IgnoresAdvance, &ab, "ab");
}

/// The scanner's own faults that would change what a search does, on texts
/// long enough to reach its chunks.
#[test]
fn a_broken_byte_scan_changes_a_search() {
    let digits_or_x = search(|ir| ir.set(&[('0', '9'), ('x', 'x')]));
    let b = search(|ir| ir.literal("b"));
    let late = format!("{}x", "a".repeat(40));
    for (fault, pattern, text) in [
        (Fault::DropsRun, &digits_or_x, late.as_str()),
        (Fault::CountsBytes, &b, "ééb"),
    ] {
        assert_eq!(
            differs(pattern, SkipMode::Exact, text, true).difference,
            None
        );
        assert!(
            differs(pattern, SkipMode::Scanner(fault), text, true)
                .difference
                .is_some(),
            "{fault:?} not caught on {text:?}"
        );
    }
}

// --- What disables the skip --------------------------------------------------

/// A search program by hand, so that each instruction can be put into the
/// start closure.
fn by_hand(extent: Extent, insts: Vec<Inst>) -> Program {
    Program {
        version: ISA_VERSION,
        extent,
        policies: crate::ir::Policies::default(),
        insts,
        classes: Vec::new(),
        tables: Vec::new(),
        scans: Vec::new(),
        looks: Vec::new(),
        obliging: false,
        slot_count: 2,
        history: false,
    }
}

#[test]
fn an_instruction_that_costs_something_else_disables_it() {
    let beside_a_character = |other: Inst| {
        by_hand(
            Extent::Search,
            vec![Inst::Split(1, 2), Inst::Char('a'), other, Inst::Match],
        )
    };
    // The control: with a `Jmp` there instead, the program skips.
    assert!(StartSkip::of(&beside_a_character(Inst::Jmp(1))).is_some());
    for other in [
        Inst::Match,
        Inst::Assert(Assertion::StartOfText),
        Inst::Assert(Assertion::EndOfText),
        Inst::Assert(Assertion::StartOfLine),
        Inst::Assert(Assertion::EndOfLine),
        Inst::Assert(Assertion::WordBoundary),
        Inst::Assert(Assertion::NotWordBoundary),
        Inst::Look(0),
        Inst::Scan(0),
        Inst::EqualText(0, 4),
        Inst::Oblige(0, 0),
        Inst::RecallStart,
    ] {
        assert_eq!(StartSkip::of(&beside_a_character(other)), None, "{other:?}");
    }
}

#[test]
fn only_a_search_skips() {
    let one = |extent| StartSkip::of(&by_hand(extent, vec![Inst::Char('a'), Inst::Match]));
    assert!(one(Extent::Search).is_some());
    for extent in [
        Extent::WholeText,
        Extent::AtStart,
        Extent::EachLine(LineFamily::Safex),
    ] {
        assert_eq!(one(extent), None, "{extent:?}");
    }
}

/// An optional group before `the same text as`: the comparison is reached
/// without consuming.
#[test]
fn a_comparison_in_the_start_closure_disables_it() {
    let program = by_hand(
        Extent::Search,
        vec![
            Inst::Split(1, 4),
            Inst::Save(0),
            Inst::Char('a'),
            Inst::Save(1),
            Inst::EqualText(0, 1),
            Inst::Match,
        ],
    );
    assert_eq!(StartSkip::of(&program), None);
}

#[test]
fn patterns_whose_start_is_not_one_character_do_not_skip() {
    let none = |pattern: CheckedPattern| assert_eq!(pattern.start_skip(), None);
    let report = |build: &dyn Fn(&mut Ir) -> NodeId| {
        let mut ir = Ir::new();
        let root = build(&mut ir);
        let mut pattern = ir.finish(root, Extent::Search);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        CheckedPattern::compile(&pattern, Limits::default()).unwrap()
    };
    // Nullable: a star, and an empty branch.
    none(report(&|ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    }));
    none(report(&|ir| {
        let (a, empty) = (ir.literal("a"), ir.seq(&[]));
        ir.choice(&[a, empty])
    }));
    for kind in [
        PositionKind::StartOfText,
        PositionKind::EndOfText,
        PositionKind::StartOfLine(LineFamily::Safex),
        PositionKind::EndOfLine(LineFamily::Safex),
        PositionKind::WordBoundary,
        PositionKind::NotWordBoundary,
    ] {
        none(report(&|ir| {
            let (at, a) = (ir.position(kind), ir.literal("a"));
            ir.seq(&[at, a])
        }));
    }
    for (behind, negated) in [(true, false), (true, true), (false, false), (false, true)] {
        none(report(&|ir| {
            let child = ir.literal("b");
            let window = ir.context(behind, negated, child);
            let a = ir.literal("a");
            ir.seq(&[window, a])
        }));
    }
    none(report(&|ir| ir.scan_up_to(&["a"], true)));
}

fn members(set: &LeadSet) -> Vec<u8> {
    (0..=u8::MAX).filter(|&b| set.contains(b)).collect()
}

#[test]
fn what_one_position_costs_is_read_from_the_program() {
    let expect = |pattern: CheckedPattern, q: u64, threads: usize, lead: &[u8]| {
        let skip = pattern.start_skip().expect("skips");
        assert_eq!(
            (skip.per_position, skip.threads, members(&skip.lead)),
            (q, threads, lead.to_vec())
        );
    };
    expect(search(|ir| ir.literal("needle")), 1, 1, b"n");
    expect(
        search(|ir| {
            let digit = ir.set(&[('0', '9')]);
            ir.repeat(digit, 1, None)
        }),
        2,
        1,
        b"0123456789",
    );
    // A keyword list: one `Switch` of two entries.
    expect(
        search(|ir| {
            let (a, b) = (ir.literal("cat"), ir.literal("dog"));
            ir.choice(&[a, b])
        }),
        3,
        1,
        b"cd",
    );
    // A `Save` is charged 1 + the two slots.
    expect(
        search(|ir| {
            let word = ir.literal("ab");
            ir.capture("n", word)
        }),
        4,
        1,
        b"a",
    );
    expect(search(|ir| ir.literal("é")), 1, 1, &[0xC3]);
    expect(
        search(|ir| ir.set(&[('~', 'é')])),
        2,
        1,
        &[0x7E, 0x7F, 0xC2, 0xC3],
    );
}

// --- The work of building it -------------------------------------------------

/// `count` ranges of one character each, none touching the next, from `from`.
fn scattered(from: u32, count: u32) -> Vec<(char, char)> {
    (0..count)
        .filter_map(|i| char::from_u32(from + 3 * i))
        .map(|c| (c, c))
        .collect()
}

/// `(?:C?){n}...z` for each class C of `classes` in turn: every copy of every
/// class is in the start closure, and all copies of one share its table.
/// Optional copies are ambiguous, so this compiles as the regex front end
/// does, leftmost-first and reporting.
fn optional_copies(classes: &[Vec<(char, char)>], n: u32) -> CheckedPattern {
    let mut ir = Ir::new();
    let mut parts: Vec<NodeId> = classes
        .iter()
        .map(|ranges| {
            let set = ir.set(ranges);
            let optional = ir.repeat(set, 0, Some(1));
            ir.repeat(optional, n, Some(n))
        })
        .collect();
    parts.push(ir.literal("z"));
    let root = ir.seq(&parts);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    CheckedPattern::compile(&pattern, Limits::default()).unwrap()
}

/// Was each distinct class of `pattern`, `ranges` in all, read exactly once?
fn reads_each_class_once(pattern: &CheckedPattern, mode: SkipMode, ranges: u64) -> bool {
    let built = pattern.with_skip(mode);
    built.start_skip().expect("skips").ranges_inserted == ranges
}

#[test]
fn a_class_is_read_once_however_often_it_is_named() {
    for n in [1, 2, 200] {
        let one = optional_copies(&[scattered(0x1000, 1_000)], n);
        let skip = one.start_skip().expect("skips");
        // Every instruction still counts: its thread and its charge.
        assert_eq!(skip.threads, n as usize + 1);
        // n Splits, n classes of 1 + 1,000, and the `z`.
        assert_eq!(skip.per_position, u64::from(n) * 1_002 + 1);
        assert!(reads_each_class_once(&one, SkipMode::Exact, 1_000), "{n}");
        // Two classes: the work is that of both, once each.
        let two = optional_copies(&[scattered(0x1000, 1_000), scattered(0x61, 7)], n);
        assert!(reads_each_class_once(&two, SkipMode::Exact, 1_007), "{n}");
    }
}

/// The negative control: reading a class for every instruction, as the first
/// version did, is seen by the same assertion.
#[test]
fn reading_a_class_for_every_instruction_is_caught() {
    let pattern = optional_copies(&[scattered(0x1000, 1_000)], 200);
    assert!(reads_each_class_once(&pattern, SkipMode::Exact, 1_000));
    assert!(!reads_each_class_once(
        &pattern,
        SkipMode::ReinsertsClasses,
        1_000
    ));
    assert!(reads_each_class_once(
        &pattern,
        SkipMode::ReinsertsClasses,
        200 * 1_000
    ));
}

/// Reading each class once builds what reading it every time built: the same
/// set, in the same order, the same charge and the same threads.
#[test]
fn reading_a_class_once_builds_the_same_skip() {
    let mut repeated = 0_u64;
    let mut same = |pattern: &CheckedPattern| {
        let once = pattern.with_skip(SkipMode::Exact);
        let every = pattern.with_skip(SkipMode::ReinsertsClasses);
        let (once, every) = (once.start_skip(), every.start_skip());
        let parts = |s: &StartSkip| (s.lead, s.per_position, s.threads);
        assert_eq!(once.map(parts), every.map(parts));
        repeated += u64::from(
            once.zip(every)
                .is_some_and(|(a, b)| a.ranges_inserted < b.ranges_inserted),
        );
    };
    for (pattern, _) in (0..CASES).filter_map(case) {
        same(&pattern);
    }
    // The generator above rarely names one class twice in a start closure, so
    // make patterns that always do.
    let mut rng = SplitMix64::new(SEED ^ 0xC1A55);
    for _ in 0..200 {
        let classes: Vec<Vec<(char, char)>> = (0..1 + rng.bounded(3))
            .map(|_| {
                // One- to three-byte characters, and classes that overlap.
                let from = [0x30, 0x61, 0x7E, 0x7F0, 0x1000][rng.bounded(5) as usize];
                scattered(from, 1 + rng.bounded(40) as u32)
            })
            .collect();
        same(&optional_copies(&classes, 2 + rng.bounded(4) as u32));
    }
    assert!(repeated >= 200, "{repeated} named a class twice");
}

// --- What disables it at run time --------------------------------------------

/// Both runs end in the same error, and nothing was skipped.
fn refused_alike(pattern: &CheckedPattern, limits: Limits, text: &str, resource: MatchResource) {
    let pattern = pattern.with_limits(limits);
    let off = pattern.with_skip(SkipMode::Off).probe(Call::Find, text);
    let on = pattern.with_skip(SkipMode::Exact).probe(Call::Find, text);
    assert_eq!((&off.answer, off.usage), (&on.answer, on.usage));
    assert!(
        matches!(&on.answer, Err(MatchError::LimitExceeded { resource: r, .. }) if *r == resource),
        "{:?}",
        on.answer
    );
    assert_eq!(on.skipped, 0);
}

#[test]
fn more_start_threads_than_may_live_is_left_to_fail() {
    let stars_b = search(|ir| {
        let a = ir.literal("a");
        let stars = ir.repeat(a, 0, None);
        let b = ir.literal("b");
        ir.seq(&[stars, b])
    });
    let limits = Limits {
        max_live_threads: 1,
        ..Limits::default()
    };
    refused_alike(&stars_b, limits, "xxxx", MatchResource::LiveThreads);
}

#[test]
fn a_budget_that_cannot_pay_for_a_position_passes_none() {
    let b = search(|ir| ir.literal("b"));
    let steps = Limits {
        max_match_steps: 0,
        ..Limits::default()
    };
    refused_alike(&b, steps, "aaaa", MatchResource::MatchSteps);
    let decode = Limits {
        max_decode_steps: 0,
        ..Limits::default()
    };
    refused_alike(&b, decode, "aaaa", MatchResource::DecodeSteps);
}

/// The second search of `find_all` starts inside the block the first one
/// marked, and walks; past the marks it skips again.
#[test]
fn a_memo_that_may_prune_holds_the_skip_off() {
    let pattern = reads_past_its_match().with_skip(SkipMode::Exact);
    let short = pattern.probe(Call::FindAll, "abxxxx");
    assert_eq!(short.skipped, 0);
    let long = format!("abxxxx{}", "x".repeat(200));
    assert!(pattern.probe(Call::FindAll, &long).skipped > 0);
    assert_eq!(
        differs(&pattern, SkipMode::Exact, &long, true).difference,
        None
    );
}

/// A match still being looked for, and threads still reading.
#[test]
fn a_live_thread_or_a_recorded_match_holds_the_skip_off() {
    let longer = search(|ir| {
        let a = ir.literal("a");
        let more = ir.literal("bbb");
        let more = ir.repeat(more, 0, Some(1));
        ir.seq(&[a, more])
    });
    for text in ["abbxxxx", "abbbabxx", "xxabab"] {
        assert_eq!(
            differs(&longer, SkipMode::Exact, text, true).difference,
            None
        );
    }
}

/// A trace records what every position did, so none is passed.
#[cfg(feature = "trace")]
#[test]
fn a_traced_run_is_not_skipped() {
    for index in 0..300 {
        let Some((pattern, texts)) = case(index) else {
            continue;
        };
        let off = pattern.with_skip(SkipMode::Off);
        let on = pattern.with_skip(SkipMode::Exact);
        for text in &texts {
            assert_eq!(off.visited(text), on.visited(text), "case {index}");
        }
    }
}

// --- Which patterns get it ---------------------------------------------------

#[test]
fn literals_and_keyword_lists_skip_and_can_be_told_not_to() {
    let needle = search(|ir| ir.literal("needle"));
    let words = search(|ir| {
        let (a, b) = (ir.literal("cat"), ir.literal("dog"));
        ir.choice(&[a, b])
    });
    for (pattern, text) in [(needle, "a haystack"), (words, "a bird and a fish")] {
        assert!(pattern.has_start_skip());
        assert!(pattern.probe(Call::Find, text).skipped > 0);
        let walking = pattern.without_start_skip();
        assert!(!walking.has_start_skip());
        assert_eq!(walking.probe(Call::Find, text).skipped, 0);
    }
    let nullable = search(|ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    assert!(!nullable.has_start_skip());
}

// --- Injected scanners -------------------------------------------------------

/// How a scanner lies.
#[derive(Clone, Copy, Debug)]
enum Lie {
    /// Lands at the cap, past anything it should have stopped at, with the
    /// right count for that place.
    Late,
    /// Counts one character too many.
    Count,
    /// Lands one byte past the cap, whatever is there.
    PastTheCap,
    /// Lands inside a character.
    Inside,
    /// Lands one byte before the offset it was given.
    BeforeFrom,
    /// Lands one byte past the text it was given.
    PastTheText,
    /// Claims to have passed more characters than any text has.
    AbsurdCount,
}

#[derive(Debug)]
struct Liar(Lie);

static LATE: Liar = Liar(Lie::Late);
static MISCOUNTS: Liar = Liar(Lie::Count);
static PAST_THE_CAP: Liar = Liar(Lie::PastTheCap);
static INSIDE: Liar = Liar(Lie::Inside);
static BEFORE_FROM: Liar = Liar(Lie::BeforeFrom);
static PAST_THE_TEXT: Liar = Liar(Lie::PastTheText);
static ABSURD_COUNT: Liar = Liar(Lie::AbsurdCount);

impl StartScan for Liar {
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned {
        let honest = SafeScan.scan(hay, from, max_bytes, set);
        let nothing = LeadSet::default();
        match self.0 {
            Lie::Late => SafeScan.scan(hay, from, max_bytes, &nothing),
            Lie::Count => Scanned {
                scalars: honest.scalars + 1,
                ..honest
            },
            // The text it is given ends at the cap, so it cannot walk past:
            // it can only say that it did.
            // Where the text goes on that far, the landing is on a boundary
            // and the count is right: the cap is all that is wrong.
            Lie::PastTheCap => {
                let mut landing = from.saturating_add(max_bytes).saturating_add(1);
                while hay.get(landing).is_some_and(|&b| b & 0xC0 == 0x80) {
                    landing += 1;
                }
                let scalars = hay.get(from..landing).map_or(honest.scalars, |passed| {
                    passed.iter().filter(|&&b| b & 0xC0 != 0x80).count() as u64
                });
                Scanned { landing, scalars }
            }
            Lie::BeforeFrom => Scanned {
                landing: from.saturating_sub(1),
                scalars: 0,
            },
            Lie::PastTheText => Scanned {
                landing: hay.len() + 1,
                ..honest
            },
            Lie::AbsurdCount => Scanned {
                scalars: u64::MAX,
                ..honest
            },
            Lie::Inside => hay[from..]
                .iter()
                .position(|&b| b & 0xC0 == 0x80)
                .map_or(honest, |i| Scanned {
                    landing: from + i,
                    scalars: i as u64,
                }),
        }
    }
}

#[test]
fn an_honest_injected_scanner_passes_the_suite_and_skips() {
    assert_eq!(check_start_scan(&SafeScan), Ok(()));
    let b = search(|ir| ir.literal("b"));
    for injected in [
        b.with_limits(b.limits()).with_start_scan(&SafeScan),
        b.with_limits(b.limits()).with_trusted_start_scan(&SafeScan),
    ] {
        let walking = b.with_skip(SkipMode::Off).probe(Call::Find, "aaaab");
        let got = injected.probe(Call::Find, "aaaab");
        assert_eq!((&got.answer, got.usage), (&walking.answer, walking.usage));
        assert_eq!(got.skipped, 4);
    }
}

#[test]
fn the_suite_catches_every_lie() {
    for liar in [
        &LATE,
        &MISCOUNTS,
        &PAST_THE_CAP,
        &INSIDE,
        &BEFORE_FROM,
        &PAST_THE_TEXT,
        &ABSURD_COUNT,
    ] {
        assert!(check_start_scan(liar).is_err(), "{liar:?}");
    }
}

/// The checked route: whatever the scanner answers, the result and the meters
/// are those of walking, also under a budget, and nothing is skipped.
#[test]
fn a_lying_scanner_changes_no_checked_search() {
    let b = search(|ir| ir.literal("b"));
    let text = format!("aaé{}b", "a".repeat(40));
    let short = Limits {
        max_match_steps: 5,
        ..Limits::default()
    };
    // Past the cap is only a lie under a budget shorter than the text.
    for (liar, limits) in [
        (&LATE, Limits::default()),
        (&MISCOUNTS, Limits::default()),
        (&MISCOUNTS, short),
        (&PAST_THE_CAP, short),
        (&INSIDE, Limits::default()),
    ] {
        let pattern = b.with_limits(limits);
        let walking = pattern.with_skip(SkipMode::Off).probe(Call::Find, &text);
        let got = pattern.with_start_scan(liar).probe(Call::Find, &text);
        assert_eq!(
            (&got.answer, got.usage, got.skipped),
            (&walking.answer, walking.usage, 0),
            "{liar:?}"
        );
    }
}

/// The trusted route checks everything but "never past": a late landing there
/// loses the match, which is why it is named for trust. Every other lie is
/// still rejected.
#[test]
fn the_trusted_route_rejects_every_lie_but_a_late_landing() {
    let b = search(|ir| ir.literal("b"));
    let text = format!("aaé{}b", "a".repeat(40));
    let walking = b.with_skip(SkipMode::Off).probe(Call::Find, &text);
    for liar in [&MISCOUNTS, &INSIDE] {
        let got = b
            .with_limits(b.limits())
            .with_trusted_start_scan(liar)
            .probe(Call::Find, &text);
        assert_eq!((&got.answer, got.usage), (&walking.answer, walking.usage));
    }
    // Past the cap is only a lie under a budget shorter than the text.
    let short = b.with_limits(Limits {
        max_match_steps: 5,
        ..Limits::default()
    });
    let expected = short.with_skip(SkipMode::Off).probe(Call::Find, &text);
    assert!(expected.answer.is_err(), "the budget has to run out");
    let got = short
        .with_trusted_start_scan(&PAST_THE_CAP)
        .probe(Call::Find, &text);
    assert_eq!(
        (&got.answer, got.usage, got.skipped),
        (&expected.answer, expected.usage, 0)
    );
    let late = b
        .with_limits(b.limits())
        .with_trusted_start_scan(&LATE)
        .probe(Call::Find, &text);
    assert_ne!(late.answer, walking.answer);
    // Late or not, it is never charged past a limit.
    let limited = b.with_limits(Limits {
        max_match_steps: 5,
        ..Limits::default()
    });
    let got = limited
        .with_trusted_start_scan(&LATE)
        .probe(Call::Find, &text);
    assert!(got.usage.steps <= 5, "{:?}", got.usage);
}

/// A landing past the text, or with an absurd count: both routes reject it,
/// and the search is the walking one.
#[test]
fn both_routes_reject_landings_outside_the_text() {
    let bc = search(|ir| ir.literal("bc"));
    // The first scan starts after the `b` that goes nowhere, so that the
    // offset the VM adds back is not zero.
    let text = format!("b{}bc", "a".repeat(40));
    let walking = bc.with_skip(SkipMode::Off).probe(Call::Find, &text);
    let honest = bc
        .with_limits(bc.limits())
        .with_start_scan(&SafeScan)
        .probe(Call::Find, &text);
    assert!(honest.skipped > 0, "the scanner is asked");
    for liar in [&PAST_THE_TEXT, &ABSURD_COUNT] {
        for injected in [
            bc.with_limits(bc.limits()).with_start_scan(liar),
            bc.with_limits(bc.limits()).with_trusted_start_scan(liar),
        ] {
            let got = injected.probe(Call::Find, &text);
            assert_eq!(
                (&got.answer, got.usage, got.skipped),
                (&walking.answer, walking.usage, 0),
                "{liar:?}"
            );
        }
    }
}

/// A landing before the offset. The VM's own offset is 0, where there is no
/// such landing, so the check is asked directly.
#[test]
fn the_offset_is_checked_on_both_routes() {
    let text = "a".repeat(40);
    let set = LeadSet::from_bytes(b"b");
    let lie = BEFORE_FROM.scan(text.as_bytes(), 5, 40, &set);
    assert_eq!((lie.landing, lie.scalars), (4, 0));
    for trusted in [false, true] {
        let answer = |scanner| scan_injected(scanner, trusted, text.as_bytes(), 5, 40, &set);
        assert_eq!(answer(&BEFORE_FROM), None);
        assert_eq!(
            scan_injected(&SafeScan, trusted, text.as_bytes(), 5, 40, &set),
            Some((40, 35))
        );
    }
}

/// A scanner is handed nothing before the offset, so nothing it could be asked
/// may depend on what is there. What looks back keeps the skip off.
#[test]
fn a_start_that_looks_back_asks_no_scanner() {
    static ASKED: Recorder = Recorder(Mutex::new(Vec::new()));
    let asked = |pattern: CheckedPattern| {
        ASKED.0.lock().unwrap().clear();
        let _ = pattern.with_start_scan(&ASKED).probe(Call::Find, "xx xa a");
        ASKED.0.lock().unwrap().len()
    };
    let report = |build: &dyn Fn(&mut Ir) -> NodeId| {
        let mut ir = Ir::new();
        let root = build(&mut ir);
        let mut pattern = ir.finish(root, Extent::Search);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        CheckedPattern::compile(&pattern, Limits::default()).unwrap()
    };
    // The control: the same letter with nothing before it is asked about.
    assert!(asked(report(&|ir| ir.literal("a"))) > 0);
    for kind in [
        PositionKind::WordBoundary,
        PositionKind::NotWordBoundary,
        PositionKind::StartOfText,
        PositionKind::StartOfLine(LineFamily::Safex),
    ] {
        let pattern = report(&|ir| {
            let (at, a) = (ir.position(kind), ir.literal("a"));
            ir.seq(&[at, a])
        });
        assert_eq!(pattern.start_skip(), None, "{kind:?}");
        assert_eq!(asked(pattern), 0, "{kind:?}");
    }
    let behind = report(&|ir| {
        let child = ir.literal("x");
        let window = ir.context(true, false, child);
        let a = ir.literal("a");
        ir.seq(&[window, a])
    });
    assert_eq!(asked(behind), 0);
}

// --- What a scanner is handed ------------------------------------------------

/// Scans honestly and records, for each call, the length of the text it was
/// given, the offset and the cap.
#[derive(Debug)]
struct Recorder(Mutex<Vec<(usize, usize, usize)>>);

impl StartScan for Recorder {
    fn scan(&self, hay: &[u8], from: usize, max_bytes: usize, set: &LeadSet) -> Scanned {
        self.0.lock().unwrap().push((hay.len(), from, max_bytes));
        SafeScan.scan(hay, from, max_bytes, set)
    }
}

static RECORDER: Recorder = Recorder(Mutex::new(Vec::new()));

/// The calls a search for `b` in `text` makes to an injected scanner, under
/// `steps` match steps.
fn handed(mode: SkipMode, trusted: bool, steps: u64, text: &str) -> Vec<(usize, usize, usize)> {
    let b = search(|ir| ir.literal("b")).with_limits(Limits {
        max_match_steps: steps,
        ..Limits::default()
    });
    let skipping = b.with_skip(mode);
    let injected = if trusted {
        skipping.with_trusted_start_scan(&RECORDER)
    } else {
        skipping.with_start_scan(&RECORDER)
    };
    RECORDER.0.lock().unwrap().clear();
    let _ = injected.probe(Call::Find, text);
    std::mem::take(&mut *RECORDER.0.lock().unwrap())
}

/// Every call was offered, and given from its offset 0, no more than `steps`
/// pays for: one position of `b` costs one step.
fn within_budget(calls: &[(usize, usize, usize)], steps: usize) -> bool {
    !calls.is_empty()
        && calls
            .iter()
            .all(|&(length, from, max)| from == 0 && max <= steps && length <= steps)
}

/// One test, since the record is shared: the bound, then the two skips that
/// break it.
#[test]
fn a_scanner_is_handed_no_more_than_the_budget_pays_for() {
    // Two-byte characters, so that the cut falls back to a boundary.
    for text in ["a".repeat(1_000), "é".repeat(1_000)] {
        for trusted in [false, true] {
            for steps in [1, 2, 11, 100] {
                let calls = handed(SkipMode::Exact, trusted, steps, &text);
                assert!(within_budget(&calls, steps as usize), "{steps}: {calls:?}");
            }
            // The negative controls: ignoring the budget, and keeping the cap
            // but handing over the whole window.
            let unbounded = handed(SkipMode::Unbounded, trusted, 11, &text);
            assert!(!within_budget(&unbounded, 11));
            assert_eq!(unbounded[0], (text.len(), 0, usize::MAX));
            let uncut = handed(SkipMode::Uncut, trusted, 11, &text);
            assert!(!within_budget(&uncut, 11));
            assert_eq!(uncut[0], (text.len(), 0, 11));
        }
    }
}

/// With the whole window handed over, a landing past the cap is inside the
/// text, on a boundary and counted right. The search is still the walking one.
#[test]
fn past_the_cap_of_an_uncut_text_changes_nothing() {
    let b = search(|ir| ir.literal("b")).with_limits(Limits {
        max_match_steps: 5,
        ..Limits::default()
    });
    let text = format!("{}b", "a".repeat(40));
    let walking = b.with_skip(SkipMode::Off).probe(Call::Find, &text);
    assert!(walking.answer.is_err(), "the budget has to run out");
    let uncut = || b.with_skip(SkipMode::Uncut);
    for injected in [
        uncut().with_start_scan(&PAST_THE_CAP),
        uncut().with_trusted_start_scan(&PAST_THE_CAP),
    ] {
        let got = injected.probe(Call::Find, &text);
        assert_eq!(
            (&got.answer, got.usage, got.skipped),
            (&walking.answer, walking.usage, 0)
        );
    }
}

/// The cap check by itself: in a search the meters would refuse the charge as
/// well, so it is asked for directly. Nothing else is wrong with the answer.
#[test]
fn the_cap_is_checked_on_both_routes() {
    let text = "a".repeat(40);
    let set = LeadSet::from_bytes(b"b");
    let lie = PAST_THE_CAP.scan(text.as_bytes(), 0, 5, &set);
    assert_eq!((lie.landing, lie.scalars), (6, 6));
    for trusted in [false, true] {
        let answer = |max| scan_injected(&PAST_THE_CAP, trusted, text.as_bytes(), 0, max, &set);
        assert_eq!(answer(5), None);
        // The same landing under a cap that allows it.
        let honest = scan_injected(&SafeScan, trusted, text.as_bytes(), 0, 6, &set);
        assert_eq!(honest, Some((6, 6)));
    }
}

static LINEAR: Recorder = Recorder(Mutex::new(Vec::new()));

/// Find in `text` with a recording scanner: the bytes each call was handed,
/// all of them from the offset on. The search must be the walking one.
fn handed_in_all(mode: SkipMode, trusted: bool, text: &str) -> Vec<usize> {
    let either = search(|ir| {
        let (a, b) = (ir.literal("Az"), ir.literal("Bz"));
        ir.choice(&[a, b])
    });
    let walking = either.with_skip(SkipMode::Off).probe(Call::Find, text);
    let skipping = either.with_skip(mode);
    let injected = if trusted {
        skipping.with_trusted_start_scan(&LINEAR)
    } else {
        skipping.with_start_scan(&LINEAR)
    };
    LINEAR.0.lock().unwrap().clear();
    let got = injected.probe(Call::Find, text);
    assert_eq!((&got.answer, got.usage), (&walking.answer, walking.usage));
    assert!(got.skipped > 0);
    let calls = std::mem::take(&mut *LINEAR.0.lock().unwrap());
    assert!(calls.iter().all(|&(_, from, _)| from == 0));
    calls.iter().map(|&(length, _, _)| length).collect()
}

/// One test, since the record is shared. A scanner that reads all it is given
/// does the work counted here, whatever it answers.
#[test]
fn what_scanners_are_handed_in_all_is_linear_in_the_text() {
    // One byte in three is a member. The thread it starts dies on the next,
    // so the scanner is asked at the third and passes one byte: the worst case
    // for handing over text again and again. (In `xAxA` it would be asked only
    // once: the walk always stops on an `A`, where there is nothing to ask.)
    let dense = "Axx".repeat(3_334);
    // Nothing is a member: the window doubles, and calls are few.
    let sparse = "x".repeat(100_000);
    // The model: 64 bytes a call at least, and twice what is passed.
    let linear = |text: &str, calls: &[usize]| {
        calls.iter().sum::<usize>() <= 64 * calls.len() + 2 * text.len() + 64
    };
    for trusted in [false, true] {
        let calls = handed_in_all(SkipMode::Exact, trusted, &dense);
        assert!(calls.len() >= 3_000, "{}", calls.len());
        // One byte passed a call: the window stays at its first size.
        assert!(calls.iter().all(|&length| length <= 64));
        assert!(linear(&dense, &calls));
        let calls = handed_in_all(SkipMode::Exact, trusted, &sparse);
        assert!(calls.len() <= 12, "{}", calls.len());
        // All passed: the k-th window is at most twice the one before.
        assert!(calls
            .iter()
            .enumerate()
            .all(|(k, &length)| length <= 64 << k));
        assert!(linear(&sparse, &calls));
        // The negative control: the budget's cut alone, every time.
        let calls = handed_in_all(SkipMode::NoGrowth, trusted, &dense);
        assert!(!linear(&dense, &calls));
    }
}
