//! # Validation of the generators
//!
//! The generators are judged by code that shares nothing with them: the
//! exhaustive oracle (`tests/support/oracle.rs`), the tests' own derivations
//! (`tests/support/structured.rs`) and brute force over short strings.
//!
//! Every check here also has a **negative control**: the generator with one
//! part switched off, which the same check must catch. A check that cannot
//! fail proves nothing.

use super::alphabet::representatives;
use super::compare::{compare_under, state_charge, Rules as CompareRules};
use super::derive::{window, write, Rules as ExampleRules, Shape, Windows};
use super::near::Rules as NearRules;
use super::*;
use crate::cost::modelled_step_bound;
use crate::ir::{AmbiguityPolicy, LineFamily, MatchPolicy, NodeKind, Pattern};
use crate::support::generate::Gen;
use crate::support::oracle::{all_matches, uses, Aim, Policy};
use crate::support::smith::{self, feature, Choices, Config, Tree};
use crate::support::structured::Structured;
use crate::{CheckedPattern, Extent, Ir, Limits, MatchError};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::collections::BTreeSet;

struct Seeded(SplitMix64);

impl Rng for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn seeded(seed: u64) -> Seeded {
    Seeded(SplitMix64::new(seed))
}

/// Does the pattern accept `text`, according to the oracle?
fn oracle_accepts(pattern: &Pattern, text: &str) -> bool {
    !all_matches(pattern, text, Policy::LeftmostLongest).is_empty()
}

fn budget() -> GenerationLimits {
    GenerationLimits {
        max_results: 24,
        random_examples: 4,
        ..GenerationLimits::default()
    }
}

const SEED: u64 = 0x5AFE_2400_0001;
const THREADS: u64 = 4;
const CASES: u64 = 20_000;

/// A pattern for case `index`: every other one from the random tree
/// generator, which has stops, windows, equality and nesting, the rest from
/// the small one.
fn pattern(index: u64) -> Pattern {
    let seed = SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    if index.is_multiple_of(2) {
        return crate::support::compile_either(Gen::new(seed).pattern()).0;
    }
    let mut c = seeded(seed);
    for _ in 0..64 {
        let config = Config {
            features: feature::ALL | feature::EQUAL | feature::NESTED,
            ..Config::default()
        }
        .swarm(&mut c);
        let tree = smith::tree(&mut c, &config);
        let candidate = tree.pattern(smith::extent(&mut c));
        match CheckedPattern::compile(&candidate, Limits::default()) {
            Ok(_) => return candidate,
            Err(_) => continue,
        }
    }
    crate::support::compile_either(Gen::new(seed).pattern()).0
}

fn generator(pattern: &Pattern) -> Generator {
    Generator::new(pattern, Limits::default(), budget()).expect("compiled once already")
}

/// Is `b` one deletion, replacement or insertion from `a`?
fn one_edit(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let front = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let back = a[front..]
        .iter()
        .rev()
        .zip(b[front..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (left_a, left_b) = (a.len() - front - back, b.len() - front - back);
    a != b && left_a <= 1 && left_b <= 1
}

#[derive(Default, Debug)]
struct Counts {
    patterns: u64,
    examples: u64,
    misses: u64,
    uncovered: u64,
    /// The independent generator found a match.
    satisfiable: u64,
    /// ... and there were examples.
    satisfiable_with_examples: u64,
}

#[derive(Default, Debug)]
struct Wrong {
    examples: u64,
    misses: u64,
}

fn check_case(
    index: u64,
    examples_rules: ExampleRules,
    near_rules: NearRules,
    counts: &mut Counts,
) -> Wrong {
    let pattern = pattern(index);
    let generator = generator(&pattern);
    let mut rng = seeded(index);
    let found = generator
        .examples_under(&mut rng, examples_rules)
        .unwrap_or_else(|e| panic!("case {index}: {e} {:?}", pattern.nodes));
    let mut wrong = Wrong::default();
    counts.patterns += 1;
    counts.uncovered += found.uncovered.len() as u64;
    for example in &found.examples {
        counts.examples += 1;
        wrong.examples += u64::from(!oracle_accepts(&pattern, &example.text));
    }
    let misses = generator
        .near_misses_under(&found, near_rules)
        .unwrap_or_else(|e| panic!("case {index}: {e} {:?}", pattern.nodes));
    for miss in &misses.misses {
        counts.misses += 1;
        assert!(
            one_edit(&found.examples[miss.from].text, &miss.text),
            "case {index}: {miss:?}"
        );
        wrong.misses += u64::from(oracle_accepts(&pattern, &miss.text));
    }
    // The independent generator: where it can match, so must we have.
    let mut structured = Structured::new(SEED ^ index);
    if (0..6).any(|_| oracle_accepts(&pattern, &structured.input(&pattern))) {
        counts.satisfiable += 1;
        counts.satisfiable_with_examples += u64::from(!found.examples.is_empty());
    }
    wrong
}

#[test]
fn examples_match_and_near_misses_do_not() {
    let mut counts = Counts::default();
    for index in 0..CASES {
        let wrong = check_case(
            index,
            ExampleRules::default(),
            NearRules::default(),
            &mut counts,
        );
        assert_eq!(wrong.examples, 0, "case {index}: {:?}", pattern(index));
        assert_eq!(wrong.misses, 0, "case {index}: {:?}", pattern(index));
    }
    println!("seed {SEED:#x}: {counts:?}");
    assert!(counts.examples > CASES, "{counts:?}");
    assert!(counts.misses > CASES, "{counts:?}");
    assert!(counts.satisfiable > CASES / 2, "{counts:?}");
    // Windows and position tests can defeat every derivation; rarely.
    assert!(
        counts.satisfiable_with_examples * 100 >= counts.satisfiable * 98,
        "{counts:?}"
    );
}

#[test]
fn negative_control_unjudged_examples_and_misses_are_caught() {
    let mut counts = Counts::default();
    let (mut examples, mut misses) = (0, 0);
    for index in 0..2_000 {
        let unjudged = ExampleRules {
            judge: false,
            ..ExampleRules::default()
        };
        examples += check_case(index, unjudged, NearRules::default(), &mut counts).examples;
        let unjudged = NearRules { judge: false };
        misses += check_case(index, ExampleRules::default(), unjudged, &mut counts).misses;
    }
    println!("control: {examples} examples and {misses} near misses the oracle refuted");
    assert!(examples > 100, "{examples}");
    assert!(misses > 100, "{misses}");
}

/// Is every branch of every choice taken by some example? Asked of the
/// oracle: an example takes branch `i` if it still matches when the choice is
/// narrowed to that branch.
fn uncovered_branches(pattern: &Pattern, texts: &[String]) -> u64 {
    let mut missed = 0;
    for (node, item) in pattern.nodes.iter().enumerate() {
        let NodeKind::Choice(branches) = &item.kind else {
            continue;
        };
        for &branch in branches {
            let mut narrowed = pattern.clone();
            narrowed.nodes[node].kind = NodeKind::Choice(vec![branch]);
            // A branch dropped from the tree would leave an orphan, which the
            // oracle, unlike the validator, does not mind.
            missed += u64::from(!texts.iter().any(|t| oracle_accepts(&narrowed, t)));
        }
    }
    missed
}

/// Patterns every derivation of which matches: no position tests, windows,
/// stops or equality, and the whole text.
fn plain(index: u64) -> Option<Pattern> {
    let mut c = seeded(SEED ^ (index << 1));
    let config = Config {
        features: feature::LITERAL
            | feature::SET
            | feature::SEQ
            | feature::CHOICE
            | feature::REPEAT
            | feature::UNBOUNDED
            | feature::CAPTURE
            | feature::EMPTY,
        ..Config::default()
    };
    let pattern = smith::tree(&mut c, &config).pattern(Extent::WholeText);
    CheckedPattern::compile(&pattern, Limits::default())
        .ok()
        .map(|_| pattern)
}

fn texts(pattern: &Pattern, rules: ExampleRules) -> (Vec<String>, usize) {
    let budget = GenerationLimits::default();
    let generator = Generator::new(pattern, Limits::default(), budget).unwrap();
    let found = generator
        .examples_under(&mut seeded(1), rules)
        .unwrap_or_else(|e| panic!("{e}: {:?}", pattern.nodes));
    assert!(!found.truncated);
    let texts = found.examples.iter().map(|e| e.text.clone()).collect();
    (texts, found.uncovered.len())
}

#[test]
fn examples_cover_every_branch_of_a_plain_pattern() {
    let (mut patterns, mut control) = (0, 0);
    for index in 0..6_000 {
        let Some(pattern) = plain(index) else {
            continue;
        };
        patterns += 1;
        let (all, uncovered) = texts(&pattern, ExampleRules::default());
        assert_eq!(uncovered, 0, "case {index}: {:?}", pattern.nodes);
        assert_eq!(uncovered_branches(&pattern, &all), 0, "case {index}");
        let without = ExampleRules {
            last_branch: false,
            ..ExampleRules::default()
        };
        control += uncovered_branches(&pattern, &texts(&pattern, without).0);
    }
    println!("coverage: {patterns} plain patterns; control left {control} branches");
    assert!(patterns > 1_000, "{patterns}");
    assert!(control > 100, "{control}");
}

#[test]
fn examples_take_each_loop_count_edge_stop_and_depth() {
    let mut ir = Ir::new();
    let digit = ir.set(&[('3', '7')]);
    let digits = ir.repeat(digit, 1, Some(4));
    let dot = ir.literal(".");
    let scan = ir.scan_up_to(&["::", ";"], true);
    let body = ir.set(&[('x', 'x')]);
    let group = ir.nested('(', ')', 3, body);
    let root = ir.seq(&[digits, dot, scan, group]);
    let pattern = ir.finish(root, Extent::WholeText);
    let (all, uncovered) = texts(&pattern, ExampleRules::default());
    assert_eq!(uncovered, 0);
    let has = |wanted: &str| all.iter().any(|t| t.starts_with(wanted));
    for start in ["3.", "33.", "3333.", "7."] {
        assert!(has(start), "{start}: {all:?}");
    }
    for part in ["::", ";", "((()))", "(())"] {
        assert!(all.iter().any(|t| t.contains(part)), "{part}: {all:?}");
    }
}

#[test]
fn equality_windows_and_line_tests_get_examples() {
    // "<" name ">" "</" the same name ">"
    let mut ir = Ir::new();
    let open = ir.literal("<");
    let letter = ir.set(&[('a', 'z')]);
    let letters = ir.repeat(letter, 1, Some(3));
    let name = ir.capture("name", letters);
    let middle = ir.literal("></");
    let same = ir.same_text("name");
    let close = ir.literal(">");
    let root = ir.seq(&[open, name, middle, same, close]);
    let (all, uncovered) = texts(&ir.finish(root, Extent::WholeText), ExampleRules::default());
    assert_eq!(
        (uncovered, all.contains(&"<a></a>".to_owned())),
        (0, true),
        "{all:?}"
    );

    // "a", only after "$" : the window's text must be added around.
    let mut ir = Ir::new();
    let dollar = ir.literal("$");
    let after = ir.context(true, false, dollar);
    let a = ir.literal("a");
    let root = ir.seq(&[after, a]);
    let (all, _) = texts(&ir.finish(root, Extent::Search), ExampleRules::default());
    assert_eq!(all, ["$a"]);
}

// --- compare -----------------------------------------------------------------

/// Every string over `alphabet` of at most `longest` characters, shortest
/// first.
fn strings(alphabet: &[char], longest: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut from = 0;
    for _ in 0..longest {
        let to = out.len();
        for i in from..to {
            for &c in alphabet {
                let mut next = out[i].clone();
                next.push(c);
                out.push(next);
            }
        }
        from = to;
    }
    out
}

fn compiled(pattern: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(pattern, Limits::default()).unwrap()
}

/// Compare `compare` with brute force over `every`, which is shortest first
/// and complete up to `longest` characters. Returns what disagrees.
fn against_brute_force(
    (a, b): (&Pattern, &Pattern),
    every: &[String],
    longest: usize,
    longer: &[String],
    rules: CompareRules,
    stats: &mut [u64; 4],
) -> Option<String> {
    let limits = GenerationLimits {
        max_length: 12,
        max_states: 4_000,
        max_work: 2_000_000,
        ..GenerationLimits::default()
    };
    let (first, second) = (compiled(a), compiled(b));
    let found = match compare_under(&first, &second, &limits, rules) {
        Ok(found) => found,
        Err(GenerateError::Budget { decided_length, .. }) => {
            stats[3] += 1;
            // Up to where it got, brute force must find nothing either.
            let decided = decided_length?.min(longest);
            let wrong = every
                .iter()
                .filter(|t| t.chars().count() <= decided)
                .find(|t| oracle_accepts(a, t) != oracle_accepts(b, t));
            return wrong.map(|t| format!("said no difference, but {t:?}"));
        }
        // A witness that the patterns' own answers refute: the last line of
        // defence, which only a broken search should ever reach.
        Err(GenerateError::Invariant) => return Some("unconfirmed witness".to_owned()),
        Err(e) => panic!("{e}: {:?} {:?}", a.nodes, b.nodes),
    };
    stats[usize::from(found.coverage != Coverage::Complete)] += 1;
    for (witness, first_accepts) in [(&found.only_first, true), (&found.only_second, false)] {
        let brute = every.iter().find(|t| {
            oracle_accepts(a, t) == first_accepts && oracle_accepts(b, t) != first_accepts
        });
        let length = |t: &String| t.chars().count();
        match (witness, brute) {
            (Some(w), _) if oracle_accepts(a, w) != first_accepts => {
                return Some(format!("witness {w:?} is not accepted as claimed"))
            }
            (Some(w), _) if oracle_accepts(b, w) == first_accepts => {
                return Some(format!("witness {w:?} is no difference"))
            }
            (Some(w), Some(t)) if length(w) != length(t) => {
                return Some(format!("witness {w:?} is not shortest: {t:?}"))
            }
            (Some(w), None) if length(w) <= longest => {
                return Some(format!("brute force has no {w:?}"))
            }
            (None, Some(t)) => return Some(format!("missed {t:?}")),
            _ => {}
        }
        stats[2] += u64::from(witness.is_some());
        // Longer texts, from the independent generator.
        for t in longer {
            if oracle_accepts(a, t) == first_accepts && oracle_accepts(b, t) != first_accepts {
                let covered = match found.coverage {
                    Coverage::Complete => true,
                    Coverage::UpToLength(n) => length(t) <= n,
                };
                if covered && witness.as_ref().is_none_or(|w| length(w) > length(t)) {
                    return Some(format!("{t:?} differs; reported {witness:?}"));
                }
            }
        }
    }
    None
}

/// Two related or unrelated patterns, and longer texts for them.
fn pair(index: u64, features: u32) -> Option<(Pattern, Pattern, Vec<String>)> {
    let mut c = seeded(SEED ^ 0xC0 ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let config = Config {
        features,
        depth: 4,
        bound: 3,
        ..Config::default()
    };
    let extent = smith::extent(&mut c);
    let accepted = |tree: &Tree, extent| {
        let pattern = tree.pattern(extent);
        let pattern = crate::support::without_ambiguity_rejection(pattern);
        CheckedPattern::compile(&pattern, Limits::default())
            .ok()
            .map(|_| pattern)
    };
    let tree = smith::tree(&mut c, &config);
    let a = accepted(&tree, extent)?;
    // Mostly a small change of the first: nearly equal patterns are the hard
    // ones.
    let mut other = tree.clone();
    let b = match Choices::below(&mut c, 4) {
        0 => accepted(&smith::tree(&mut c, &config), smith::extent(&mut c))?,
        1 => accepted(&other, smith::extent(&mut c))?,
        _ => {
            let pick = Choices::below(&mut c, 4) as usize;
            smith::mutate(&mut c, &mut other, smith::MUTATIONS[pick]);
            accepted(&other, extent)?
        }
    };
    let mut structured = Structured::new(SEED ^ index);
    let longer = (0..4)
        .flat_map(|_| [structured.input(&a), structured.input(&b)])
        .collect();
    Some((a, b, longer))
}

const REGULAR: u32 = feature::LITERAL
    | feature::SET
    | feature::SEQ
    | feature::CHOICE
    | feature::REPEAT
    | feature::UNBOUNDED
    | feature::EMPTY
    | feature::TEXT_ANCHORS
    | feature::LINE_ANCHORS
    | feature::BREAKS
    | feature::WORD;

/// Brute force for `cases` pairs; returns (mismatches, cases run, stats).
fn brute(
    features: u32,
    longest: usize,
    cases: u64,
    rules: CompareRules,
    stop_at_first: bool,
) -> (u64, u64, [u64; 4]) {
    // Every letter the generator writes, and `d` for everything else.
    let mut alphabet = vec!['a', 'b', 'c', 'd'];
    if features & feature::BREAKS != 0 {
        alphabet.extend(['\n', '\r']);
    }
    if features & feature::WORD != 0 {
        // A space, and a character that no set names and no word holds.
        alphabet.extend([' ', '!']);
    }
    let every = &strings(&alphabet, longest);
    // The oracle is slow: share the cases among threads. Each case is seeded
    // by its index, so the result does not depend on the sharing.
    let part = move |from: u64| {
        let (mut wrong, mut run, mut stats) = (0, 0, [0; 4]);
        for index in (from..cases).step_by(THREADS as usize) {
            let Some((a, b, longer)) = pair(index, features) else {
                continue;
            };
            run += 1;
            if let Some(why) =
                against_brute_force((&a, &b), every, longest, &longer, rules, &mut stats)
            {
                assert!(!stop_at_first, "case {index}: {why}\n{a:?}\n{b:?}");
                wrong += 1;
            }
        }
        (wrong, run, stats)
    };
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..THREADS).map(|t| scope.spawn(move || part(t))).collect();
        parts
            .into_iter()
            .map(|p| p.join().expect("a case failed"))
            .fold((0, 0, [0; 4]), |(wrong, run, mut stats), (w, r, s)| {
                stats.iter_mut().zip(s).for_each(|(sum, s)| *sum += s);
                (wrong + w, run + r, stats)
            })
    })
}

#[test]
fn compare_agrees_with_brute_force_on_the_product() {
    let (_, run, stats) = brute(REGULAR, 3, 22_000, CompareRules::default(), true);
    println!(
        "compare product: {run} pairs; [complete, bounded, witnesses, out of budget] {stats:?}"
    );
    assert!(run >= 20_000, "{run}");
    assert!(stats[0] > run / 2, "{stats:?}");
    assert!(stats[2] > run / 4, "{stats:?}");
}

#[test]
fn compare_agrees_with_brute_force_by_enumeration() {
    let features = (REGULAR & !(feature::WORD | feature::LINE_ANCHORS))
        | feature::SCAN
        | feature::CONTEXT
        | feature::EQUAL;
    let (_, run, stats) = brute(features, 3, 1_500, CompareRules::default(), true);
    println!("compare enumeration: {run} pairs; {stats:?}");
    assert!(run > 800, "{run}");
    assert!(stats[2] > run / 4, "{stats:?}");
}

#[test]
fn negative_control_a_compare_that_drops_a_split_is_caught() {
    let broken = CompareRules {
        every_split: false,
        ..CompareRules::default()
    };
    let (wrong, run, _) = brute(REGULAR, 3, 2_000, broken, false);
    println!("control: {wrong} of {run} comparisons wrong");
    assert!(wrong > run / 20, "{wrong} of {run}");
}

fn whole(build: impl FnOnce(&mut Ir) -> crate::NodeId, extent: Extent) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = build(&mut ir);
    compiled(&ir.finish(root, extent))
}

#[test]
fn compare_answers_equivalent_only_when_every_text_was_decided() {
    // a(a)* and aa* written two ways.
    let one = whole(
        |ir| {
            let a = ir.literal("a");
            ir.repeat(a, 1, None)
        },
        Extent::WholeText,
    );
    let other = whole(
        |ir| {
            let a = ir.literal("a");
            let again = ir.literal("a");
            let rest = ir.repeat(again, 0, None);
            ir.seq(&[a, rest])
        },
        Extent::WholeText,
    );
    let found = compare(&one, &other, &GenerationLimits::default()).unwrap();
    assert!(found.is_equivalent(), "{found:?}");

    // a{1,40} against a+: they differ first at 41 characters.
    let bounded = whole(
        |ir| {
            let a = ir.literal("a");
            ir.repeat(a, 1, Some(40))
        },
        Extent::WholeText,
    );
    let found = compare(&one, &bounded, &GenerationLimits::default()).unwrap();
    assert_eq!(found.only_first, Some("a".repeat(41)));
    assert_eq!(found.only_second, None);
    assert_eq!(found.coverage, Coverage::Complete);
    let short = GenerationLimits {
        max_length: 40,
        ..GenerationLimits::default()
    };
    let found = compare(&one, &bounded, &short).unwrap();
    assert_eq!(found.coverage, Coverage::UpToLength(40));
    assert!(!found.is_equivalent());
    assert_eq!((found.only_first, found.only_second), (None, None));
}

#[test]
fn compare_reads_each_line_and_word_boundaries() {
    let line = whole(
        |ir| ir.literal("a"),
        Extent::EachLine(crate::ir::LineFamily::Safex),
    );
    let search = whole(|ir| ir.literal("a"), Extent::Search);
    let found = compare(&line, &search, &GenerationLimits::default()).unwrap();
    assert_eq!(found.only_first, None, "every line that is `a` holds `a`");
    assert_eq!(found.only_second.map(|t| t.chars().count()), Some(2));

    let word = whole(
        |ir| {
            let start = ir.position(crate::ir::PositionKind::WordBoundary);
            let a = ir.literal("a");
            ir.seq(&[start, a])
        },
        Extent::Search,
    );
    let found = compare(&word, &search, &GenerationLimits::default()).unwrap();
    assert_eq!(found.only_first, None);
    let witness = found.only_second.unwrap();
    assert!(witness.ends_with('a') && witness.len() == 2, "{witness:?}");
}

#[test]
fn every_budget_is_a_typed_error_and_never_a_quiet_answer() {
    let plain = whole(
        |ir| {
            let a = ir.set(&[('a', 'b')]);
            ir.repeat(a, 1, Some(30))
        },
        Extent::WholeText,
    );
    let tiny = |change: fn(&mut GenerationLimits)| {
        let mut limits = GenerationLimits::default();
        change(&mut limits);
        limits
    };
    let resource = |result: Result<Comparison, GenerateError>| match result {
        Err(GenerateError::Budget {
            resource,
            decided_length,
            ..
        }) => (resource, decided_length),
        other => panic!("{other:?}"),
    };
    let (what, decided) = resource(compare(&plain, &plain, &tiny(|l| l.max_states = 5)));
    assert_eq!(what, GenerateResource::States);
    assert!(decided.is_some_and(|n| n >= 1), "{decided:?}");
    let (what, _) = resource(compare(&plain, &plain, &tiny(|l| l.max_state_bytes = 700)));
    assert_eq!(what, GenerateResource::StateBytes);
    let (what, _) = resource(compare(&plain, &plain, &tiny(|l| l.max_work = 200)));
    assert_eq!(what, GenerateResource::Work);

    let mut ir = Ir::new();
    let a = ir.set(&[('a', 'b')]);
    let root = ir.repeat(a, 1, Some(30));
    let pattern = ir.finish(root, Extent::WholeText);
    let examples = |limits| {
        Generator::new(&pattern, Limits::default(), limits)
            .unwrap()
            .examples(&mut seeded(1))
    };
    for (limits, expected) in [
        (tiny(|l| l.max_work = 3), GenerateResource::Work),
        (tiny(|l| l.max_candidates = 1), GenerateResource::Candidates),
        (tiny(|l| l.max_vm_steps = 5), GenerateResource::VmSteps),
    ] {
        match examples(limits) {
            Err(GenerateError::Budget { resource, .. }) => assert_eq!(resource, expected),
            other => panic!("{expected:?}: {other:?}"),
        }
    }
    // A cap on results is not an error, and says so.
    let found = examples(tiny(|l| l.max_results = 1)).unwrap();
    assert!(found.truncated && found.examples.len() == 1);
    // A text past the byte cap is not written.
    let found = examples(tiny(|l| l.max_text_bytes = 2)).unwrap();
    assert!(found.examples.iter().all(|e| e.text.len() <= 2));
    assert!(!found.uncovered.is_empty());
}

// --- worst cases -------------------------------------------------------------

#[test]
fn worst_cases_stay_within_the_bound_and_beat_random_texts() {
    let limits = GenerationLimits {
        max_vm_steps: 50_000_000,
        ..GenerationLimits::default()
    };
    let (mut patterns, mut beaten) = (0_u64, 0_u64);
    for index in 0..400 {
        let pattern = pattern(index);
        let generator = Generator::new(&pattern, Limits::default(), limits).unwrap();
        let worst = generator
            .worst_case(12, Work::Find)
            .unwrap_or_else(|e| panic!("case {index}: {e}"));
        let n = worst.text.chars().count() as u64;
        assert!(n <= 12);
        assert_eq!(
            worst.bound,
            modelled_step_bound(generator.checked().weighted_size(), n)
        );
        assert!(Some(worst.steps) <= worst.bound, "case {index}: {worst:?}");
        // The measure is the VM's own.
        let usage = generator.checked().find_with_usage(&worst.text).unwrap().1;
        assert_eq!(usage.steps, worst.steps, "case {index}");
        let mut g = Gen::new(index);
        let random = (0..200)
            .map(|_| g.text())
            .map(|t| generator.checked().find_with_usage(&t).unwrap().1.steps)
            .max()
            .unwrap();
        patterns += 1;
        beaten += u64::from(worst.steps >= random);
    }
    println!("worst: at least as costly as 200 random texts for {beaten} of {patterns}");
    assert!(beaten * 10 >= patterns * 9, "{beaten} of {patterns}");

    // A search that keeps a thread for each of the last nine characters.
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let any = ir.set(&[('a', 'z')]);
    let eight = ir.repeat(any, 8, Some(8));
    let b = ir.literal("#");
    let root = ir.seq(&[a, eight, b]);
    let pattern = ir.finish(root, Extent::Search);
    let generator = Generator::new(&pattern, Limits::default(), limits).unwrap();
    let worst = generator.worst_case(400, Work::Find).unwrap();
    let dull = "z".repeat(400);
    let quiet = generator.checked().find_with_usage(&dull).unwrap().1.steps;
    println!(
        "worst a.{{8}}#: {} steps, dull {quiet}, bound {:?}",
        worst.steps, worst.bound
    );
    assert!(worst.steps > 3 * quiet, "{worst:?} {quiet}");
    let all = generator.worst_case(400, Work::FindAll).unwrap();
    assert!(Some(all.steps) <= all.bound);

    let fixed = whole(|ir| ir.literal("a"), Extent::WholeText);
    let mut ir = Ir::new();
    let root = ir.literal("a");
    let generator =
        Generator::new(&ir.finish(root, Extent::WholeText), fixed.limits(), limits).unwrap();
    assert!(matches!(
        generator.worst_case(4, Work::FindAll),
        Err(GenerateError::Match(MatchError::OperationNotAllowed { .. }))
    ));
}

#[test]
fn representatives_are_one_readable_character_per_class() {
    let sets = BTreeSet::from([vec![(48, 57)], vec![(48, 57), (97, 102)]]);
    let mut meter = Meter::new(GenerationLimits::default());
    let found = representatives(&sets, 1, &mut meter).unwrap();
    assert_eq!(found, ['a', 'g', '0']);
    let two = representatives(&sets, 2, &mut meter).unwrap();
    assert_eq!(two, ['a', 'b', 'g', 'h', '0', '1']);
    // The surrogates are in no class.
    let all = BTreeSet::from([vec![(0, 0xD7FF), (0xE000, 0x10_FFFF)]]);
    assert_eq!(representatives(&all, 1, &mut meter).unwrap(), ['a']);
}

// --- `covers` --------------------------------------------------------------

/// The targets of `example` that the oracle cannot find in it.
fn unused_targets(pattern: &Pattern, example: &Example) -> Vec<Target> {
    example
        .covers
        .iter()
        .copied()
        .filter(|target| {
            let aim = match target.variant {
                Variant::Branch(i) => Aim::Branch(i),
                Variant::Rounds(r) => Aim::Rounds(r),
                Variant::Character(c) => Aim::Character(c),
                Variant::Stop(i) => Aim::Stop(i),
                Variant::Depth(d) => Aim::Depth(d),
            };
            !uses(pattern, &example.text, target.node, aim)
        })
        .collect()
}

#[test]
fn every_covered_target_is_in_its_example() {
    let (mut checked, mut wrong) = (0_u64, Vec::new());
    for index in 0..CASES {
        let pattern = pattern(index);
        let found = generator(&pattern)
            .examples(&mut seeded(index))
            .expect("within budget");
        for example in &found.examples {
            checked += example.covers.len() as u64;
            for target in unused_targets(&pattern, example) {
                wrong.push((index, target, example.text.clone()));
            }
        }
    }
    println!("covers: {checked} claims, {} false", wrong.len());
    assert!(wrong.is_empty(), "{:?}", &wrong[..wrong.len().min(8)]);
    assert!(checked > CASES, "{checked}");
}

#[test]
fn nested_content_is_covered_only_where_it_appears() {
    for (low, high) in [('x', 'z'), ('(', '*')] {
        let mut ir = Ir::new();
        let content = ir.set(&[(low, high)]);
        let root = ir.nested('(', ')', 2, content);
        let pattern = ir.finish(root, Extent::WholeText);
        let found = generator(&pattern).examples(&mut seeded(1)).unwrap();
        for example in &found.examples {
            assert_eq!(unused_targets(&pattern, example), [], "{example:?}");
        }
        // `(` can never be content, and is the only target that cannot be met.
        let delimiter = Target {
            node: content.0,
            variant: Variant::Character('('),
        };
        let expected: &[Target] = if low == '(' { &[delimiter] } else { &[] };
        assert_eq!(found.uncovered, expected);
    }
}

// --- Budgets -----------------------------------------------------------------

fn checked_under(pattern: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(pattern, Limits::default()).expect("compiles")
}

fn reporting(ir: Ir, root: crate::NodeId, extent: Extent) -> CheckedPattern {
    let pattern = ir.finish(root, extent);
    checked_under(&crate::support::without_ambiguity_rejection(pattern))
}

#[test]
fn an_empty_text_that_was_not_judged_is_not_decided() {
    let scan = |optional: bool| {
        let mut ir = Ir::new();
        let mut root = ir.scan_up_to(&["x"], true);
        if optional {
            root = ir.repeat(root, 0, Some(1));
        }
        reporting(ir, root, Extent::WholeText)
    };
    // They differ on the empty text, so "no difference up to 0" is never true.
    let (a, b) = (scan(true), scan(false));
    for max_work in 0..200 {
        let limits = GenerationLimits {
            max_work,
            ..GenerationLimits::default()
        };
        if let Err(GenerateError::Budget { decided_length, .. }) = compare(&a, &b, &limits) {
            assert_eq!(decided_length, None, "max_work {max_work}");
        }
    }
}

#[test]
fn a_product_that_runs_out_keeps_what_it_found() {
    // "a", then thirty of [ab]: the states double with each character.
    let many = || {
        let mut ir = Ir::new();
        let ab = ir.set(&[('a', 'b')]);
        let a = ir.literal("a");
        let rest = ir.repeat(ab, 30, Some(30));
        let root = ir.seq(&[a, rest]);
        reporting(ir, root, Extent::Search)
    };
    let mut ir = Ir::new();
    let root = ir.seq(&[]);
    let empty = reporting(ir, root, Extent::Search);
    let many_again = many();
    let many = many();
    for max_work in (99_900..100_100).chain([1_000_000]) {
        let limits = GenerationLimits {
            max_work,
            ..GenerationLimits::default()
        };
        // A witness in hand is returned, with the length that was decided.
        let found = compare(&many, &empty, &limits)
            .unwrap_or_else(|e| panic!("max_work {max_work}: {e:?}"));
        assert_eq!(found.only_second.as_deref(), Some(""));
        assert!(matches!(found.coverage, Coverage::UpToLength(_)));
        // With none, the error says how far the search got.
        let error = compare(&many, &many_again, &limits).unwrap_err();
        assert!(
            matches!(
                error,
                GenerateError::Budget {
                    decided_length: Some(_),
                    ..
                }
            ),
            "max_work {max_work}: {error:?}"
        );
    }
}

#[test]
fn a_worst_case_run_is_held_to_what_is_left_of_the_steps() {
    let mut ir = Ir::new();
    let a = ir.set(&[('a', 'a')]);
    let run = ir.repeat(a, 0, None);
    let b = ir.literal("b");
    let root = ir.seq(&[run, b]);
    let pattern = ir.finish(root, Extent::Search);
    let limits = Limits {
        max_match_steps: 1_000,
        max_iteration_steps: 1_000,
        ..Limits::default()
    };
    let spending = GenerationLimits {
        max_vm_steps: 100,
        ..GenerationLimits::default()
    };
    let generator = Generator::new(&pattern, limits, spending).unwrap();
    // A run that would cost over 1,000 steps, with 100 left to the call: it
    // must stop at the call's budget, not go on to the pattern's.
    let text = "a".repeat(4_000);
    for work in [Work::Find, Work::FindAll] {
        let meter = &mut Meter::new(spending);
        let error = generator.cost(&text, work, meter).unwrap_err();
        assert_eq!(
            error,
            Meter::exceeded(GenerateResource::VmSteps, 100),
            "{work:?}"
        );
    }
}

#[test]
fn a_worst_case_counts_its_candidates() {
    let mut ir = Ir::new();
    let root = ir.literal("ab");
    let pattern = ir.finish(root, Extent::Search);
    let few = GenerationLimits {
        max_candidates: 3,
        ..GenerationLimits::default()
    };
    let generator = Generator::new(&pattern, Limits::default(), few).unwrap();
    assert_eq!(
        generator.worst_case(16, Work::Find),
        Err(Meter::exceeded(GenerateResource::Candidates, 3))
    );
}

#[test]
fn near_misses_that_run_out_keep_what_they_found() {
    let mut ir = Ir::new();
    let root = ir.literal("abcdef");
    let pattern = ir.finish(root, Extent::WholeText);
    let examples = generator(&pattern).examples(&mut seeded(1)).unwrap();
    let few = GenerationLimits {
        max_candidates: 5,
        ..GenerationLimits::default()
    };
    let generator = Generator::new(&pattern, Limits::default(), few).unwrap();
    let found = generator.near_misses(&examples).expect("partial results");
    assert_eq!(found.misses.len(), 5);
    assert!(found.truncated);
    assert_eq!(
        found.stopped,
        Some(Meter::exceeded(GenerateResource::Candidates, 5))
    );
}

// --- What is charged ---------------------------------------------------------

fn working(max_work: u64) -> Meter {
    Meter::new(GenerationLimits {
        max_work,
        ..GenerationLimits::default()
    })
}

#[test]
fn a_window_is_charged_for_what_it_copies_and_compiles() {
    let out_of_work = |max_work| Some(Meter::exceeded(GenerateResource::Work, max_work));
    // A set of 2,000 ranges inside the window; then one letter.
    let wide: Vec<(char, char)> = (0..2_000)
        .map(|i| char::from_u32(0x1000 + 2 * i).unwrap())
        .map(|c| (c, c))
        .collect();
    for (ranges, max_work) in [(wide, 2_000), (vec![('a', 'a')], 100)] {
        let mut ir = Ir::new();
        let set = ir.set(&ranges);
        let root = ir.context(true, false, set);
        let pattern = ir.finish(root, Extent::Search);
        let meter = &mut working(max_work);
        let compiled = window(&pattern, root.0, Limits::default(), meter);
        assert_eq!(compiled.err(), out_of_work(max_work), "{}", ranges.len());
    }
}

#[test]
fn a_stop_search_is_charged_for_the_bytes_it_compares() {
    let mut ir = Ir::new();
    let root = ir.scan_up_to(&[&format!("{}b", "a".repeat(1_000))], true);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let generator = generator(&pattern);
    let meter = &mut working(100_000);
    let found = generator.first_stop(root.0, &"a".repeat(2_000), 0, &[], meter);
    assert_eq!(found, Err(Meter::exceeded(GenerateResource::Work, 100_000)));
}

#[test]
fn character_classes_are_charged_for_the_scan_and_the_renaming() {
    let ranges: Vec<(u32, u32)> = (0..1_000)
        .map(|i| (0x1000 + 2 * i, 0x1000 + 2 * i))
        .collect();
    let sets = BTreeSet::from([ranges]);
    assert_eq!(
        representatives(&sets, 1, &mut working(20_000)),
        Err(Meter::exceeded(GenerateResource::Work, 20_000))
    );
    let meter = &mut Meter::new(GenerationLimits {
        max_state_bytes: 30_000,
        ..GenerationLimits::default()
    });
    assert_eq!(
        representatives(&sets, 1, meter),
        Err(Meter::exceeded(GenerateResource::StateBytes, 30_000))
    );
}

#[test]
fn a_line_is_read_once_however_many_stops_are_pending() {
    // Stops that all wait at the same place, at the head of one long line.
    let mut ir = Ir::new();
    let mut steps: Vec<_> = (0..500).map(|_| ir.scan_up_to(&["x"], false)).collect();
    steps.push(ir.literal(&format!("x{}", "a".repeat(4_000))));
    let root = ir.seq(&steps);
    let mut pattern = ir.finish(root, Extent::EachLine(LineFamily::Safex));
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let generator = generator(&pattern);
    let shape = Shape::new(&pattern);
    let meter = &mut Meter::new(GenerationLimits::default());
    let plan = std::collections::BTreeMap::new();
    let walk = write(&pattern, &shape, root.0, (&plan, None), None, 8_192, meter)
        .unwrap()
        .expect("fits");
    let parses = generator.holds(&walk, &walk.text, 0, &mut Windows::new(), meter);
    assert_eq!(parses, Ok(true));
    let length = walk.text.len() as u64;
    // Exactly once: less would mean a line was searched somewhere that does
    // not count what it reads. Every line search must go through
    // `line_breaks`.
    assert_eq!(meter.scanned, length, "bytes read of the line");
}

#[test]
fn a_long_stop_that_differs_at_once_is_charged_a_byte() {
    let stop = "a".repeat(10_000);
    let mut ir = Ir::new();
    let root = ir.scan_up_to(&[&stop], true);
    let mut pattern = ir.finish(root, Extent::Search);
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    let generator = generator(&pattern);
    let text = format!("{}{stop}", "b".repeat(5_000));
    let found = generator.first_stop(root.0, &text, 0, &[], &mut working(100_000));
    assert_eq!(found, Ok(Some((5_000, 0))));
}

/// The same for generation's work count: once every unit is spent, no more.
#[test]
fn spent_work_of_every_u64_refuses_another_unit() {
    let meter = &mut working(u64::MAX);
    meter.work(u64::MAX).unwrap();
    assert!(meter.work(1).is_err());
}

/// A refused charge spends the budget for good, a charge of nothing included.
/// An overflowing charge used to leave the count at `u64::MAX`, which a limit
/// of `u64::MAX` still admits with nothing added.
#[test]
fn spent_work_of_every_u64_refuses_a_charge_of_nothing() {
    let meter = &mut working(u64::MAX);
    meter.work(u64::MAX).unwrap();
    assert!(meter.work(1).is_err());
    assert!(meter.work(0).is_err());
}

/// A call may spend exactly `max_work`; the next unit is refused.
#[test]
fn the_work_budget_is_exact() {
    let meter = &mut working(10);
    meter.work(10).unwrap();
    assert_eq!(
        meter.work(1),
        Err(Meter::exceeded(GenerateResource::Work, 10))
    );
    assert_eq!(
        working(10).work(11),
        Err(Meter::exceeded(GenerateResource::Work, 10))
    );
}

/// `compare` keeps exactly `max_states` states. Comparing `ab` with `ab` as
/// whole texts meets six: three where both sides are still alive (the start,
/// after `a`, after `ab`, each side waiting at one instruction) and three
/// where both have failed (after a word character, a line break or another
/// character, waiting at none).
#[test]
fn the_state_budget_of_compare_is_exact() {
    let ab = whole(|ir| ir.literal("ab"), Extent::WholeText);
    let held = |max_states| {
        let limits = GenerationLimits {
            max_states,
            ..GenerationLimits::default()
        };
        compare(&ab, &ab, &limits)
    };
    assert!(held(6).unwrap().is_equivalent());
    // The sixth is met while texts of one length are still being read.
    assert_eq!(
        held(5),
        Err(GenerateError::Budget {
            resource: GenerateResource::States,
            limit: 5,
            decided_length: Some(1),
        })
    );
}

/// `compare` charges each state before it keeps it, so the six states above
/// cost exactly their sum: not a byte less will do.
#[test]
fn the_state_byte_budget_of_compare_is_exact() {
    let ab = whole(|ir| ir.literal("ab"), Extent::WholeText);
    let need = 3 * state_charge(2) as u64 + 3 * state_charge(0) as u64;
    // Written out too, so that a change of the charge's formula, or of the
    // size of what it charges for, is noticed rather than followed.
    #[cfg(target_pointer_width = "64")]
    assert_eq!(need, 2712);
    let held = |max_state_bytes| {
        let limits = GenerationLimits {
            max_state_bytes,
            ..GenerationLimits::default()
        };
        compare(&ab, &ab, &limits)
    };
    assert!(held(need).unwrap().is_equivalent());
    assert!(matches!(
        held(need - 1),
        Err(GenerateError::Budget {
            resource: GenerateResource::StateBytes,
            limit,
            ..
        }) if limit == need - 1
    ));
}
