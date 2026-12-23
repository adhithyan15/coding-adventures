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
//! Every case is derived from a fixed seed and its index, printed on failure.

mod support;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{LineFamily, PositionKind};
use safex_vm::{CheckedPattern, CompileError, Extent, Limits, Match, TemplatePart};
use support::oracle::{all_matches, conflict, Policy};
use support::smith::{self, feature, Choices, Config, Mutation, Tree};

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
    let texts = (0..4).map(|_| smith::text(&mut c, &inputs, 10)).collect();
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

/// Compile both, and compare every result on every input. `Ok(false)` means
/// the original was refused, so there was nothing to compare.
fn same_results(
    index: u64,
    (tree, extent, texts): &(Tree, Extent, Vec<String>),
    transform: Transform,
) -> Result<bool, String> {
    let mut other = transform(tree);
    let original = match compile(tree, *extent) {
        Ok(p) => p,
        Err(e) => {
            assert!(allowed_refusal(&e), "seed {SEED:#x} case {index}: {e}");
            return Ok(false);
        }
    };
    let changed = match compile(&other, *extent) {
        Ok(p) => p,
        // Running out of checker budget is possible for a larger tree; a new
        // ambiguity would be a changed answer.
        Err(e) if e.id.as_str() == "SFX-LIM-007" => return Ok(false),
        Err(e) => return Err(format!("the rewrite was refused: {e}: {other:?}")),
    };
    other.sanitize();
    for text in texts {
        let (a, b) = (every_match(&original, text), every_match(&changed, text));
        if a != b {
            return Err(format!("{text:?}: {a:?} became {b:?} from {other:?}"));
        }
    }
    Ok(true)
}

/// Run a property over `CASES` seeded cases; then its control, which must
/// be caught at least `least` times.
fn property(name: &str, allowed: u32, good: Transform, broken: Transform) {
    let (mut compared, mut caught) = (0, 0);
    for index in 0..CASES {
        let case = case(index, allowed);
        match same_results(index, &case, good) {
            Ok(ran) => compared += u64::from(ran),
            Err(why) => panic!("seed {SEED:#x} case {index}: {why}\nfrom {case:?}"),
        }
        caught += u64::from(same_results(index, &case, broken).is_err());
    }
    println!("{name}: {compared} of {CASES} cases compared, control caught {caught}");
    assert!(compared > CASES / 3, "{name} compared only {compared}");
    assert!(caught > CASES / 100, "{name}: control caught only {caught}");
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

#[test]
fn a_never_matching_branch_changes_nothing() {
    property("never branch", feature::ALL, never_branch, matching_branch);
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

#[test]
fn reassociating_sequences_changes_nothing() {
    property("re-association", feature::ALL, reassociate, reorder);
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

#[test]
fn renaming_captures_changes_no_span() {
    property("renaming", feature::ALL, rename, widen_capture);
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

#[test]
fn an_optional_empty_step_changes_nothing() {
    property(
        "optional empty",
        feature::ALL,
        optional_empty,
        optional_letter,
    );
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

#[test]
fn each_line_is_whole_text_on_every_line() {
    // `start of text` means the whole input in an `each line` run, so it is
    // the one thing that must be left out.
    let allowed = feature::ALL & !feature::TEXT_ANCHORS;
    let (mut compared, mut caught) = (0, 0);
    for index in 0..CASES {
        let (tree, _, texts) = case(index, allowed);
        let (Ok(by_line), Ok(whole)) = (
            compile(&tree, Extent::EachLine(LineFamily::Safex)),
            compile(&tree, Extent::WholeText),
        ) else {
            continue;
        };
        compared += 1;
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
            assert_eq!(
                together,
                separately(lines),
                "seed {SEED:#x} case {index} {text:?} {tree:?}"
            );
            caught += u64::from(together != separately(lf_lines));
        }
    }
    println!("each line: {compared} of {CASES} cases compared, control caught {caught}");
    assert!(compared > CASES / 3 && caught > CASES / 100);
}

// --- Split, join and replace ------------------------------------------------

#[test]
fn split_and_matches_rebuild_the_input() {
    let (mut compared, mut caught) = (0, 0);
    for index in 0..CASES {
        let (tree, _, texts) = case(index, feature::ALL);
        let extent = if index % 3 == 0 {
            Extent::EachLine(LineFamily::Safex)
        } else {
            Extent::Search
        };
        let Ok(p) = compile(&tree, extent) else {
            continue;
        };
        compared += 1;
        for text in &texts {
            let found = p.find_all(text).expect("within budget");
            let pieces = p.split(text).expect("within budget");
            let context = format!("seed {SEED:#x} case {index} {text:?} {tree:?}");
            assert_eq!(pieces.len(), found.len() + 1, "{context}");
            let join = |skip: usize| {
                let mut out = String::from(pieces[0]);
                for (m, piece) in found.iter().zip(&pieces[1..]).skip(skip) {
                    out.push_str(&text[m.span.clone()]);
                    out.push_str(piece);
                }
                out
            };
            assert_eq!(&join(0), text, "{context}");
            // Broken: one match is forgotten.
            caught += u64::from(join(1) != *text);
        }
    }
    println!("split/join: {compared} of {CASES} cases compared, control caught {caught}");
    assert!(compared > CASES / 3 && caught > CASES / 100);
}

#[test]
fn replacing_every_match_with_itself_changes_nothing() {
    let (mut compared, mut caught) = (0, 0);
    for index in 0..CASES {
        let (tree, _, texts) = case(index, feature::ALL);
        let extent = if index % 3 == 0 {
            Extent::EachLine(LineFamily::Safex)
        } else {
            Extent::Search
        };
        let whole = Tree::Capture("whole".into(), Box::new(tree));
        let Ok(p) = compile(&whole, extent) else {
            continue;
        };
        compared += 1;
        for text in &texts {
            let name = vec!["whole".to_string()];
            let same = p
                .replace(text, &[TemplatePart::Capture(name.clone())])
                .expect("within budget");
            assert_eq!(&same, text, "seed {SEED:#x} case {index} {whole:?}");
            // Broken: the template drops the match.
            let dropped = p.replace(text, &[]).expect("within budget");
            caught += u64::from(dropped != *text);
        }
    }
    println!("replace: {compared} of {CASES} cases compared, control caught {caught}");
    assert!(compared > CASES / 3 && caught > CASES / 100);
}

// --- Differential against the oracle ----------------------------------------

/// The VM's answers against the oracle's, under `policy` for the oracle.
fn differs(p: &CheckedPattern, tree: &Tree, extent: Extent, text: &str, policy: Policy) -> bool {
    let pattern = tree.pattern(extent);
    let expected = all_matches(&pattern, text, policy);
    let got = every_match(p, text);
    got.len() != expected.len()
        || got.iter().zip(&expected).any(|(m, w)| {
            let captures: Vec<_> = m
                .captures
                .iter()
                .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                .collect();
            (m.span.start, m.span.end) != (w.start, w.end) || !w.captures.contains(&captures)
        })
}

#[derive(Default, Debug)]
struct Tally {
    checked: u64,
    ambiguous: u64,
    over_budget: u64,
    control: u64,
}

fn differential(index: u64, tree: &Tree, extent: Extent, texts: &[String], tally: &mut Tally) {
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
            !differs(&p, tree, extent, text, Policy::LeftmostLongest),
            "VM and oracle differ: {context}"
        );
        assert!(
            !conflict(&tree.pattern(extent), text),
            "accepted, but ambiguous: {context}"
        );
        tally.control += u64::from(differs(&p, tree, extent, text, Policy::LeftmostFirst));
    }
}

#[test]
fn smith_patterns_agree_with_the_oracle() {
    let mut tally = Tally::default();
    for index in 0..CASES {
        let (tree, extent, texts) = case(index, feature::ALL);
        differential(index, &tree, extent, &texts, &mut tally);
    }
    println!("differential: {CASES} cases, {tally:?}");
    assert!(tally.checked > CASES / 2 && tally.control > CASES / 100);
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
            differential(index, &tree, extent, &texts, &mut tally);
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
