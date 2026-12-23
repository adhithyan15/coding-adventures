//! # Metamorphic and differential tests over SafeX-smith output
//!
//! A metamorphic test needs no expected answer. It changes the question in a
//! way that must not change the answer, and compares the two answers:
//!
//! | Property | Change |
//! |---|---|
//! | never branch | `P` becomes `P or (end of text, "a")` |
//! | re-association | `a b c` becomes `(a b) c` |
//! | renaming | captures get new names |
//! | optional empty | `optional nothing` is added as a step |
//! | each line | one `each line` run, or `whole text` on every line |
//! | split then join | pieces and matches rebuild the input |
//! | identity replace | every match is replaced by itself |
//!
//! Each property takes its transformation as a parameter. The real one must
//! never differ; a deliberately broken one (the negative control) must be
//! caught, or the property is not looking.
//!
//! ## What counts as "caught"
//!
//! Only a **difference in results**. A broken rewrite that the crate refuses
//! to compile has shown nothing about the comparison, so refusals are a
//! separate [`Outcome`] and are never counted. The comparison itself is also
//! a parameter: with a comparison that says "equal" to everything, every
//! control must catch nothing
//! ([`a_blind_comparison_makes_every_control_fail`]).
//!
//! Every case is derived from a fixed seed and its index, printed on failure.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{LineFamily, PositionKind};
use safex_vm::{CheckedPattern, CompileError, Extent, Limits, Match, TemplatePart};
use support::oracle::{all_matches, conflict, Policy, Winner};
use support::smith::{self, feature, Choices, Config, Mutation, Tree};
use support::structured::Structured;

const SEED: u64 = 0x5AFE_2100_0004;
const CASES: u64 = 20_000;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn seeded(index: u64) -> Seeded {
    Seeded(SplitMix64::new(
        SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    ))
}

/// A tree, an extent and some inputs, with swarm mode on three in four.
fn case(index: u64, allowed: u32) -> (Tree, Extent, Vec<String>) {
    let mut c = seeded(index);
    let mut config = Config {
        features: allowed,
        ..Config::default()
    };
    if c.below(4) != 0 {
        config = config.swarm(&mut c);
    }
    let tree = smith::tree(&mut c, &config);
    let extent = smith::extent(&mut c);
    // The inputs use every letter, whatever the pattern was allowed.
    let inputs = Config::default();
    let mut texts: Vec<String> = (0..4).map(|_| smith::text(&mut c, &inputs, 10)).collect();
    // And one derived from the tree, which reaches its deeper parts.
    let pattern = tree.pattern(extent);
    let mut structured = Structured::new(SEED ^ index);
    texts.push(structured.input(&pattern));
    (tree, extent, texts)
}

fn compile(tree: &Tree, extent: Extent) -> Result<CheckedPattern, CompileError> {
    CheckedPattern::compile(&tree.pattern(extent), Limits::default())
}

/// The only refusals a smith pattern may meet.
fn allowed_refusal(e: &CompileError) -> bool {
    let id = e.id.as_str();
    id.starts_with("SFX-AMBIG-") || id.starts_with("SFX-LIM-")
}

fn every_match(p: &CheckedPattern, text: &str) -> Vec<Match> {
    if p.allowed_operations().allows(safex_vm::Operation::FindAll) {
        p.find_all(text).expect("within budget")
    } else {
        p.find(text).expect("within budget").into_iter().collect()
    }
}

/// A rewrite of a tree.
type Transform = fn(&Tree) -> Tree;

/// "Are these the same result?" Injected, so that a test can blind it.
type Same<T> = fn(&T, &T) -> bool;

fn exact<T: PartialEq + ?Sized>(a: &T, b: &T) -> bool {
    a == b
}

/// Broken on purpose: nothing ever differs.
fn blind<T: ?Sized>(_: &T, _: &T) -> bool {
    true
}

/// Every comparison a property makes.
#[derive(Clone, Copy)]
struct Judges {
    matches: Same<[Match]>,
    text: Same<str>,
    oracle: fn(&[Match], &[Winner]) -> bool,
}

const EXACT: Judges = Judges {
    matches: exact::<[Match]>,
    text: exact::<str>,
    oracle: agrees,
};

/// What one rewrite did to one case.
#[derive(Debug)]
enum Outcome {
    /// The original was refused, or the rewrite ran out of checker budget.
    NotCompared,
    Same,
    /// The crate refused the rewritten pattern.
    Refused(String),
    Differs(String),
}

/// A control must catch a difference on more than one case in a hundred.
fn enough(caught: u64, cases: u64) -> bool {
    caught > cases / 100
}

/// How many cases a property compared, and on how many its control showed a
/// difference.
#[derive(Clone, Copy, Debug)]
struct Counts {
    compared: u64,
    caught: u64,
}

impl Counts {
    fn check(self, name: &str, cases: u64) {
        let Self { compared, caught } = self;
        println!("{name}: {compared} of {cases} cases compared, control caught {caught}");
        assert!(compared > cases / 3, "{name} compared only {compared}");
        assert!(
            enough(caught, cases),
            "{name}: control caught only {caught}"
        );
    }
}

/// Compile both, and compare every result on every input.
fn same_results(
    index: u64,
    (tree, extent, texts): &(Tree, Extent, Vec<String>),
    transform: Transform,
    same: Same<[Match]>,
) -> Outcome {
    let other = transform(tree);
    let original = match compile(tree, *extent) {
        Ok(p) => p,
        Err(e) => {
            assert!(allowed_refusal(&e), "seed {SEED:#x} case {index}: {e}");
            return Outcome::NotCompared;
        }
    };
    let changed = match compile(&other, *extent) {
        Ok(p) => p,
        // Running out of checker budget is possible for a larger tree; a new
        // ambiguity would be a changed answer.
        Err(e) if e.id.as_str() == "SFX-LIM-007" => return Outcome::NotCompared,
        Err(e) => return Outcome::Refused(format!("the rewrite was refused: {e}: {other:?}")),
    };
    for text in texts {
        let (a, b) = (every_match(&original, text), every_match(&changed, text));
        if !same(&a, &b) {
            return Outcome::Differs(format!("{text:?}: {a:?} became {b:?} from {other:?}"));
        }
    }
    Outcome::Same
}

/// Run a property over `cases` seeded cases, and its control beside it.
fn property(
    cases: u64,
    allowed: u32,
    good: Transform,
    broken: Transform,
    judges: Judges,
) -> Counts {
    let mut counts = Counts {
        compared: 0,
        caught: 0,
    };
    for index in 0..cases {
        let case = case(index, allowed);
        match same_results(index, &case, good, judges.matches) {
            Outcome::NotCompared => {}
            Outcome::Same => counts.compared += 1,
            Outcome::Refused(why) | Outcome::Differs(why) => {
                panic!("seed {SEED:#x} case {index}: {why}\nfrom {case:?}")
            }
        }
        counts.caught += u64::from(matches!(
            same_results(index, &case, broken, judges.matches),
            Outcome::Differs(_)
        ));
    }
    counts
}

fn never_branch(tree: &Tree) -> Tree {
    let never = Tree::Seq(vec![
        Tree::Position(PositionKind::EndOfText),
        Tree::Literal("a".into()),
    ]);
    Tree::Choice(vec![tree.clone(), never])
}

/// Broken: the added branch can match.
fn matching_branch(tree: &Tree) -> Tree {
    Tree::Choice(vec![tree.clone(), Tree::Literal("cc".into())])
}

fn never_branches(cases: u64, judges: Judges) -> Counts {
    property(cases, feature::ALL, never_branch, matching_branch, judges)
}

#[test]
fn a_never_matching_branch_changes_nothing() {
    never_branches(CASES, EXACT).check("never branch", CASES);
}

/// `a b c d` to `(a b) (c d)`-style nesting, and a lone step to `(() step)`.
fn reassociate(tree: &Tree) -> Tree {
    let mut out = tree.clone();
    for child in out.children_mut() {
        *child = reassociate(child);
    }
    match out {
        Tree::Seq(children) if children.len() >= 3 => {
            let mut rest = children;
            let tail = rest.split_off(2);
            let head = Tree::Seq(rest);
            Tree::Seq(vec![head, reassociate(&Tree::Seq(tail))])
        }
        Tree::Seq(mut children) => {
            if let Some(last) = children.pop() {
                children.push(Tree::Seq(vec![Tree::Seq(Vec::new()), last]));
            }
            Tree::Seq(children)
        }
        other => Tree::Seq(vec![other]),
    }
}

/// Broken: order matters in a sequence.
fn reorder(tree: &Tree) -> Tree {
    let mut out = tree.clone();
    for child in out.children_mut() {
        *child = reorder(child);
    }
    if let Tree::Seq(children) = &mut out {
        children.reverse();
    }
    out.sanitize();
    out
}

fn reassociations(cases: u64, judges: Judges) -> Counts {
    property(cases, feature::ALL, reassociate, reorder, judges)
}

#[test]
fn reassociating_sequences_changes_nothing() {
    reassociations(CASES, EXACT).check("re-association", CASES);
}

fn rename(tree: &Tree) -> Tree {
    let mut out = tree.clone();
    if let Tree::Capture(name, _) = &mut out {
        *name = format!("renamed_{name}");
    }
    for child in out.children_mut() {
        *child = rename(child);
    }
    out
}

/// Broken: the capture moves to cover one scalar more.
fn widen_capture(tree: &Tree) -> Tree {
    let mut out = tree.clone();
    for child in out.children_mut() {
        *child = widen_capture(child);
    }
    match out {
        Tree::Capture(name, child) => Tree::Capture(
            name,
            Box::new(Tree::Seq(vec![*child, Tree::Set(vec![(97, 99)])])),
        ),
        other => other,
    }
}

fn renamings(cases: u64, judges: Judges) -> Counts {
    property(cases, feature::ALL, rename, widen_capture, judges)
}

#[test]
fn renaming_captures_changes_no_span() {
    renamings(CASES, EXACT).check("renaming", CASES);
}

fn optional_empty(tree: &Tree) -> Tree {
    let empty = Tree::Repeat(Box::new(Tree::Seq(Vec::new())), 0, Some(1));
    Tree::Seq(vec![empty.clone(), tree.clone(), empty])
}

/// Broken: the optional step consumes.
fn optional_letter(tree: &Tree) -> Tree {
    let letter = Tree::Repeat(Box::new(Tree::Literal("c".into())), 0, Some(1));
    Tree::Seq(vec![tree.clone(), letter])
}

fn optional_empties(cases: u64, judges: Judges) -> Counts {
    property(cases, feature::ALL, optional_empty, optional_letter, judges)
}

#[test]
fn an_optional_empty_step_changes_nothing() {
    optional_empties(CASES, EXACT).check("optional empty", CASES);
}

// --- Each line against line by line -----------------------------------------

/// The lines of a text and where each starts.
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let width = match (bytes[i], bytes.get(i + 1)) {
            (b'\r', Some(b'\n')) => 2,
            (b'\r' | b'\n', _) => 1,
            _ => {
                i += 1;
                continue;
            }
        };
        out.push((start, &text[start..i]));
        i += width;
        start = i;
    }
    out.push((start, &text[start..]));
    out
}

/// Broken: CR is not treated as a break.
fn lf_lines(text: &str) -> Vec<(usize, &str)> {
    let mut at = 0;
    text.split('\n')
        .map(|line| {
            let start = at;
            at += line.len() + 1;
            (start, line)
        })
        .collect()
}

fn each_lines(cases: u64, judges: Judges) -> Counts {
    // `start of text` means the whole input in an `each line` run, so it is
    // the one thing that must be left out.
    let allowed = feature::ALL & !feature::TEXT_ANCHORS;
    let mut counts = Counts {
        compared: 0,
        caught: 0,
    };
    for index in 0..cases {
        let (tree, _, texts) = case(index, allowed);
        let (Ok(by_line), Ok(whole)) = (
            compile(&tree, Extent::EachLine(LineFamily::Safex)),
            compile(&tree, Extent::WholeText),
        ) else {
            continue;
        };
        counts.compared += 1;
        let mut caught = false;
        for text in &texts {
            let together = by_line.find_all(text).expect("within budget");
            let separately = |split: fn(&str) -> Vec<(usize, &str)>| -> Vec<Match> {
                split(text)
                    .into_iter()
                    .filter_map(|(start, line)| {
                        let mut m = whole.find(line).expect("within budget")?;
                        m.span = m.span.start + start..m.span.end + start;
                        for c in m.captures.iter_mut().flatten() {
                            *c = c.start + start..c.end + start;
                        }
                        Some(m)
                    })
                    .collect()
            };
            assert!(
                (judges.matches)(&together, &separately(lines)),
                "seed {SEED:#x} case {index} {text:?} {tree:?}"
            );
            caught |= !(judges.matches)(&together, &separately(lf_lines));
        }
        counts.caught += u64::from(caught);
    }
    counts
}

#[test]
fn each_line_is_whole_text_on_every_line() {
    each_lines(CASES, EXACT).check("each line", CASES);
}

// --- Split, join and replace ------------------------------------------------

/// The extent the iteration properties use for a case.
fn iteration_extent(index: u64) -> Extent {
    if index.is_multiple_of(3) {
        Extent::EachLine(LineFamily::Safex)
    } else {
        Extent::Search
    }
}

/// `split` of one pattern, rejoined with the matches `find_all` of the tree
/// reports, must give the input back. The control asks `split` of a
/// **different pattern**, so what it breaks is the crate's own answer.
fn split_joins(cases: u64, judges: Judges) -> Counts {
    let mut counts = Counts {
        compared: 0,
        caught: 0,
    };
    for index in 0..cases {
        let (tree, _, texts) = case(index, feature::ALL);
        let extent = iteration_extent(index);
        let Ok(p) = compile(&tree, extent) else {
            continue;
        };
        counts.compared += 1;
        let broken = compile(&optional_letter(&tree), extent).ok();
        let mut caught = false;
        for text in &texts {
            let found = p.find_all(text).expect("within budget");
            let rejoin = |splitter: &CheckedPattern| {
                let pieces = splitter.split(text).expect("within budget");
                let mut out = String::from(pieces[0]);
                for (m, piece) in found.iter().zip(&pieces[1..]) {
                    out.push_str(&text[m.span.clone()]);
                    out.push_str(piece);
                }
                (pieces.len(), out)
            };
            let context = format!("seed {SEED:#x} case {index} {text:?} {tree:?}");
            let (pieces, joined) = rejoin(&p);
            assert_eq!(pieces, found.len() + 1, "{context}");
            assert!((judges.text)(&joined, text), "{context}");
            if let Some(broken) = &broken {
                caught |= !(judges.text)(&rejoin(broken).1, text);
            }
        }
        counts.caught += u64::from(caught);
    }
    counts
}

#[test]
fn split_and_matches_rebuild_the_input() {
    split_joins(CASES, EXACT).check("split/join", CASES);
}

/// Replacing every match of `(whole: P)` by `whole` changes nothing. The
/// control compiles a pattern whose match reaches past the capture, so the
/// crate's own `replace` drops text.
fn identity_replaces(cases: u64, judges: Judges) -> Counts {
    let mut counts = Counts {
        compared: 0,
        caught: 0,
    };
    let template = [TemplatePart::Capture(vec!["whole".to_string()])];
    for index in 0..cases {
        let (tree, _, texts) = case(index, feature::ALL);
        let extent = iteration_extent(index);
        let whole = Tree::Capture("whole".into(), Box::new(tree));
        let Ok(p) = compile(&whole, extent) else {
            continue;
        };
        counts.compared += 1;
        let broken = compile(&optional_letter(&whole), extent).ok();
        let mut caught = false;
        for text in &texts {
            let same = p.replace(text, &template).expect("within budget");
            assert!(
                (judges.text)(&same, text),
                "seed {SEED:#x} case {index} {text:?} {whole:?}"
            );
            if let Some(broken) = &broken {
                let changed = broken.replace(text, &template).expect("within budget");
                caught |= !(judges.text)(&changed, text);
            }
        }
        counts.caught += u64::from(caught);
    }
    counts
}

#[test]
fn replacing_every_match_with_itself_changes_nothing() {
    identity_replaces(CASES, EXACT).check("replace", CASES);
}

// --- Differential against the oracle ----------------------------------------

/// The VM's matches are the oracle's: the same spans, and captures the
/// oracle allows.
fn agrees(got: &[Match], expected: &[Winner]) -> bool {
    got.len() == expected.len()
        && got.iter().zip(expected).all(|(m, w)| {
            let captures: Vec<_> = m
                .captures
                .iter()
                .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                .collect();
            (m.span.start, m.span.end) == (w.start, w.end) && w.captures.contains(&captures)
        })
}

/// The VM's answers against the oracle's, under `policy` for the oracle.
fn differs(
    p: &CheckedPattern,
    tree: &Tree,
    extent: Extent,
    text: &str,
    policy: Policy,
    judges: Judges,
) -> bool {
    let expected = all_matches(&tree.pattern(extent), text, policy);
    !(judges.oracle)(&every_match(p, text), &expected)
}

#[derive(Default, Debug)]
struct Tally {
    checked: u64,
    ambiguous: u64,
    over_budget: u64,
    control: u64,
}

fn differential(
    index: u64,
    (tree, extent, texts): (&Tree, Extent, &[String]),
    tally: &mut Tally,
    judges: Judges,
) {
    let p = match compile(tree, extent) {
        Ok(p) => p,
        Err(e) => {
            assert!(allowed_refusal(&e), "seed {SEED:#x} case {index}: {e}");
            if e.id.as_str().starts_with("SFX-LIM-") {
                tally.over_budget += 1;
                return;
            }
            // The refusal must be true: its witness has two results.
            let witness = &e.ambiguity.as_ref().expect("a witness").witness;
            assert!(
                conflict(&tree.pattern(extent), witness),
                "seed {SEED:#x} case {index}: {witness:?} has one result: {tree:?}"
            );
            tally.ambiguous += 1;
            return;
        }
    };
    tally.checked += 1;
    for text in texts {
        let context = format!("seed {SEED:#x} case {index} {text:?} {extent:?} {tree:?}");
        assert!(
            !differs(&p, tree, extent, text, Policy::LeftmostLongest, judges),
            "VM and oracle differ: {context}"
        );
        assert!(
            !conflict(&tree.pattern(extent), text),
            "accepted, but ambiguous: {context}"
        );
        let control = differs(&p, tree, extent, text, Policy::LeftmostFirst, judges);
        tally.control += u64::from(control);
    }
}

fn smith_differential(cases: u64, judges: Judges) -> Tally {
    let mut tally = Tally::default();
    for index in 0..cases {
        let (tree, extent, texts) = case(index, feature::ALL);
        differential(index, (&tree, extent, &texts), &mut tally, judges);
    }
    tally
}

#[test]
fn smith_patterns_agree_with_the_oracle() {
    let tally = smith_differential(CASES, EXACT);
    println!("differential: {CASES} cases, {tally:?}");
    assert!(tally.checked > CASES / 2 && enough(tally.control, CASES));
}

// --- The controls' own control ----------------------------------------------

/// Blind every comparison: no property may then report a catch, so each
/// control assertion above would fail. A control that still "catches"
/// something is counting something other than a difference.
#[test]
fn a_blind_comparison_makes_every_control_fail() {
    const FEW: u64 = 2_000;
    let blinded = Judges {
        matches: blind::<[Match]>,
        text: blind::<str>,
        oracle: |_, _| true,
    };
    type Property = fn(u64, Judges) -> Counts;
    let properties: [(&str, Property); 7] = [
        ("never branch", never_branches),
        ("re-association", reassociations),
        ("renaming", renamings),
        ("optional empty", optional_empties),
        ("each line", each_lines),
        ("split/join", split_joins),
        ("replace", identity_replaces),
    ];
    for (name, run) in properties {
        let caught = run(FEW, blinded).caught;
        println!("blind {name}: control caught {caught}");
        assert_eq!(
            caught, 0,
            "{name} counts something that is not a difference"
        );
        assert!(!enough(caught, FEW));
    }
    let tally = smith_differential(FEW, blinded);
    assert_eq!(tally.control, 0, "{tally:?}");
}

#[test]
fn mutated_trees_agree_with_the_oracle() {
    for mutation in smith::MUTATIONS {
        let mut tally = Tally::default();
        let mut changed = 0;
        for index in 0..CASES {
            let (mut tree, extent, texts) = case(index, feature::ALL);
            let mut c = seeded(index ^ 0x00FF_0000);
            let before = tree.clone();
            // Up to three of the same mutation.
            for _ in 0..1 + c.below(3) {
                if tree.count() < 200 {
                    smith::mutate(&mut c, &mut tree, mutation);
                }
            }
            changed += u64::from(before != tree);
            differential(index, (&tree, extent, &texts), &mut tally, EXACT);
        }
        println!("mutation {mutation:?}: {changed} changed, {tally:?}");
        assert!(changed > CASES / 10, "{mutation:?} rarely applies");
        // A duplicated branch is ambiguous unless it can never match, so
        // most of those trees are rightly refused.
        if mutation == Mutation::DuplicateBranch {
            assert!(tally.ambiguous > CASES / 2, "{tally:?}");
            assert!(tally.checked > CASES / 40, "{tally:?}");
        } else {
            assert!(tally.checked > CASES / 2, "{mutation:?}: {tally:?}");
        }
    }
}
