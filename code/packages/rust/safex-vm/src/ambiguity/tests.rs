//! # Tests of the ambiguity check
//!
//! The main one is differential. Random patterns are judged twice: by the
//! product construction, and by brute force (`tests/support/oracle.rs`), which
//! lists every parse of **every** string up to a length and looks for two
//! results. Three negative controls break the construction on purpose, through
//! [`Rules`], and require the same comparison to notice.
//!
//! They live inside the crate so that nothing public can switch a rule off.

#[path = "../../tests/support/mod.rs"]
mod support;

use super::search::{holds, After, Before};
use super::*;
use crate::ir::{AmbiguityPolicy, LineFamily, PositionKind};
use crate::lower::lower;
use crate::program::Assertion;
use crate::validate::validate;
use crate::{CheckedPattern, Extent, Ir};
use support::generate::Gen;
use support::oracle::{conflict, whole_parses};

fn parts(pattern: &Pattern) -> (Program, Layout) {
    let facts = validate(pattern, &Limits::default()).expect("valid");
    lower(pattern, &facts).expect("lowers")
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn compile(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Result<(), CompileError> {
    CheckedPattern::compile(&pattern(extent, f), Limits::default()).map(|_| ())
}

/// The ambiguity a pattern is refused with.
fn refused(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Box<Ambiguity> {
    let error = compile(extent, f).expect_err("must be ambiguous");
    let found = error.ambiguity.clone().expect("carries the witness");
    assert_eq!(error.id, found.id);
    assert_eq!(error.path, found.steps[0].path);
    // The witness is data; it is never printed (error.rs).
    assert!(!error.to_string().contains(&format!("{:?}", found.witness)));
    found
}

fn digits(ir: &mut Ir) -> NodeId {
    let digit = ir.set(&[('0', '9')]);
    ir.repeat(digit, 1, None)
}

fn optional(ir: &mut Ir, text: &str) -> NodeId {
    let x = ir.literal(text);
    ir.repeat(x, 0, Some(1))
}

fn nodes(found: &Ambiguity) -> [usize; 2] {
    [found.steps[0].node.0, found.steps[1].node.0]
}

#[test]
fn overlapping_branches_are_ambig_002() {
    for extent in [
        Extent::WholeText,
        Extent::AtStart,
        Extent::Search,
        Extent::EachLine(LineFamily::Safex),
    ] {
        // either "a" or "a"
        let found = refused(extent, |ir| {
            let x = ir.literal("a");
            let y = ir.literal("a");
            ir.choice(&[x, y])
        });
        assert_eq!(found.id.as_str(), "SFX-AMBIG-002");
        assert_eq!(found.witness, "a");
        assert_eq!(nodes(&found), [0, 1]);
        assert_eq!([&found.steps[0].path, &found.steps[1].path], [&[0], &[1]]);
    }
    // either digits or "1"
    let found = refused(Extent::Search, |ir| {
        let d = digits(ir);
        let one = ir.literal("1");
        ir.choice(&[d, one])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-002", "1")
    );
    // Both branches match nothing.
    let found = refused(Extent::Search, |ir| {
        let x = optional(ir, "a");
        let y = optional(ir, "b");
        ir.choice(&[x, y])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-002", "")
    );
    // Under a repetition: (a|a)*
    let found = refused(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let y = ir.literal("a");
        let c = ir.choice(&[x, y]);
        ir.repeat(c, 0, None)
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-002", "a")
    );
    // The overlap is in the middle, after a prefix and before a suffix.
    let found = refused(Extent::Search, |ir| {
        let p = ir.literal("<");
        let x = ir.literal("bc");
        let b = ir.literal("b");
        let c = ir.literal("c");
        let y = ir.seq(&[b, c]);
        let either = ir.choice(&[x, y]);
        let q = ir.literal(">");
        ir.seq(&[p, either, q])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-002", "<bc>")
    );
}

#[test]
fn neighbouring_steps_are_ambig_001() {
    // x? x?, each captured
    let found = refused(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let x = ir.capture("x", x);
        let x = ir.repeat(x, 0, Some(1));
        let y = ir.literal("a");
        let y = ir.capture("y", y);
        let y = ir.repeat(y, 0, Some(1));
        ir.seq(&[x, y])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-001", "a")
    );
    let mut readings = found.readings.to_vec();
    readings.sort_by_key(|r| r[0].is_none());
    assert_eq!(readings, [[Some(0..1), None], [None, Some(0..1)]]);

    // capture n: digits, capture m: optional digits
    let found = refused(Extent::Search, |ir| {
        let n = digits(ir);
        let n = ir.capture("n", n);
        let m = digits(ir);
        let m = ir.repeat(m, 0, Some(1));
        let m = ir.capture("m", m);
        ir.seq(&[n, m])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-001", "00")
    );
    // The two steps are the two digit sets.
    let mut steps = nodes(&found);
    steps.sort_unstable();
    assert_eq!(steps, [0, 3]);

    // (a|ab)(c|bc), captured
    let found = refused(Extent::Search, |ir| {
        let (a, ab) = (ir.literal("a"), ir.literal("ab"));
        let x = ir.choice(&[a, ab]);
        let x = ir.capture("x", x);
        let (c, bc) = (ir.literal("c"), ir.literal("bc"));
        let y = ir.choice(&[c, bc]);
        let y = ir.capture("y", y);
        ir.seq(&[x, y])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-001", "abc")
    );

    // Line context: `capture x: "a"?` then an optional "a" at a line's end.
    let found = refused(Extent::EachLine(LineFamily::Safex), |ir| {
        let x = optional(ir, "a");
        let x = ir.capture("x", x);
        let y = optional(ir, "a");
        let end = ir.position(PositionKind::EndOfLine(LineFamily::Safex));
        ir.seq(&[x, y, end])
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-001", "a")
    );
}

#[test]
fn a_step_that_matches_its_own_text_twice_is_ambig_003() {
    // optional (capture x: nothing): absent, or present and empty.
    let found = refused(Extent::Search, |ir| {
        let nothing = ir.seq(&[]);
        let x = ir.capture("x", nothing);
        ir.repeat(x, 0, Some(1))
    });
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-003", "")
    );
    assert_ne!(found.readings[0], found.readings[1]);
}

/// SAFEX20 §7.2: an ambiguity is an error only when the readings give
/// different results. These shapes (the spec's own examples of 001, 003 and
/// 004, without captures) divide text in several ways that nothing can see.
/// The spec calls for a `-W` warning; M2 does not report warnings.
#[test]
fn splits_that_cannot_change_a_result_are_accepted() {
    // any number of (optional "a")
    assert_eq!(
        compile(Extent::WholeText, |ir| {
            let x = optional(ir, "a");
            ir.repeat(x, 0, None)
        }),
        Ok(())
    );
    // at least 1 of (digits)
    assert_eq!(
        compile(Extent::WholeText, |ir| {
            let d = digits(ir);
            ir.repeat(d, 1, None)
        }),
        Ok(())
    );
    // items of letters and "-", separated by optional "-"
    assert_eq!(
        compile(Extent::WholeText, |ir| {
            let item = ir.set(&[('-', '-'), ('a', 'z')]);
            let item = ir.repeat(item, 1, None);
            let dash = optional(ir, "-");
            let again = ir.set(&[('-', '-'), ('a', 'z')]);
            let again = ir.repeat(again, 1, None);
            let more = ir.seq(&[dash, again]);
            let more = ir.repeat(more, 0, None);
            ir.seq(&[item, more])
        }),
        Ok(())
    );
    // (a|ab)(c|bc) with no captures: no branch overlaps another.
    assert_eq!(
        compile(Extent::Search, |ir| {
            let (a, ab) = (ir.literal("a"), ir.literal("ab"));
            let x = ir.choice(&[a, ab]);
            let (c, bc) = (ir.literal("c"), ir.literal("bc"));
            let y = ir.choice(&[c, bc]);
            ir.seq(&[x, y])
        }),
        Ok(())
    );
    // One capture around the whole split sees only the outer span.
    assert_eq!(
        compile(Extent::Search, |ir| {
            let (a, b) = (optional(ir, "a"), optional(ir, "a"));
            let both = ir.seq(&[a, b]);
            ir.capture("x", both)
        }),
        Ok(())
    );
    // Branches that a position test keeps apart: end-of-text, or "a".
    assert_eq!(
        compile(Extent::Search, |ir| {
            let end = ir.position(PositionKind::EndOfText);
            let a = ir.literal("a");
            ir.choice(&[end, a])
        }),
        Ok(())
    );
}

/// `ambiguity: report` accepts, and says what was found.
#[test]
fn report_records_the_ambiguity() {
    let mut p = pattern(Extent::Search, |ir| {
        let x = ir.literal("a");
        let y = ir.literal("a");
        ir.choice(&[x, y])
    });
    p.policies.ambiguity = AmbiguityPolicy::Report;
    let checked = CheckedPattern::compile(&p, Limits::default()).expect("report accepts");
    let AmbiguityAnalysis::Ambiguous(found) = checked.ambiguity_analysis() else {
        panic!("{:?}", checked.ambiguity_analysis());
    };
    assert_eq!(found.witness, "a");
}

#[test]
fn running_out_of_budget_is_not_analysed_and_refuses() {
    let unambiguous = pattern(Extent::Search, |ir| {
        let d = digits(ir);
        ir.capture("x", d)
    });
    let ambiguous = pattern(Extent::Search, |ir| {
        let x = ir.literal("ab");
        let y = ir.literal("ab");
        ir.choice(&[x, y])
    });
    for p in [unambiguous, ambiguous] {
        let full = CheckedPattern::compile(&p, Limits::default()).map(|_| ());
        let mut exhausted = 0;
        // Every budget from nothing to plenty: refused as not analysed, or
        // exactly the full answer. There is no third outcome.
        for steps in 0..2_000 {
            let limits = Limits {
                max_ambiguity_check_steps: steps,
                ..Limits::default()
            };
            let got = CheckedPattern::compile(&p, limits).map(|_| ());
            match &got {
                Err(e) if e.id == DiagnosticId::AmbiguityCheckLimit => {
                    assert_eq!(e.id.as_str(), "SFX-LIM-007");
                    assert!(e.ambiguity.is_none());
                    exhausted += 1;
                }
                _ => assert_eq!(got, full, "budget {steps}"),
            }
            if steps == 0 {
                assert!(got.is_err());
            }
        }
        assert!((1..2_000).contains(&exhausted), "{exhausted}");
    }

    // Under `report` the pattern compiles and says it was not analysed.
    let mut p = pattern(Extent::Search, |ir| ir.literal("a"));
    p.policies.ambiguity = AmbiguityPolicy::Report;
    let limits = Limits {
        max_ambiguity_check_steps: 1,
        ..Limits::default()
    };
    let checked = CheckedPattern::compile(&p, limits).expect("report accepts");
    assert_eq!(
        checked.ambiguity_analysis(),
        &AmbiguityAnalysis::NotAnalysed
    );

    // A real blow-up under the default budget: a{0,2000} a{0,2000}.
    let error = compile(Extent::WholeText, |ir| {
        let a = ir.literal("a");
        let x = ir.repeat(a, 0, Some(2_000));
        let b = ir.literal("a");
        let y = ir.repeat(b, 0, Some(2_000));
        ir.seq(&[x, y])
    })
    .expect_err("fails closed");
    assert_eq!(error.id, DiagnosticId::AmbiguityCheckLimit);
}

/// The modelled bound of `search`: at most `P²` pairs, 4 values of "read
/// last" and 2 free modes, plus 4 per pair of instructions in two branches.
fn state_bound(program: &Program, layout: &Layout) -> usize {
    let p = program.insts.len();
    let armed: usize = layout
        .sites
        .iter()
        .map(|s| {
            let n = s.entries.len();
            let width = s.end - s.start;
            4 * width * width * n * (n - 1) / 2
        })
        .sum();
    8 * p * p + armed
}

#[test]
fn the_search_stays_within_its_quadratic_bound() {
    let mut largest = Vec::new();
    for n in [4_u32, 8, 16, 32] {
        // (a? a? ... ) b: every pair of positions is reachable.
        let p = pattern(Extent::WholeText, |ir| {
            let mut steps: Vec<NodeId> = (0..n).map(|_| optional(ir, "a")).collect();
            steps.push(ir.literal("b"));
            ir.seq(&steps)
        });
        let (program, layout) = parts(&p);
        let (analysis, size) =
            analyse_with(&p, &program, &layout, &Limits::default(), Rules::default()).unwrap();
        assert_eq!(analysis, AmbiguityAnalysis::Unambiguous);
        assert!(size.states <= state_bound(&program, &layout), "{size:?}");
        largest.push(size.states);
    }
    // Quadratic growth, and no worse: 2x the pattern is under 5x the states.
    assert!(
        largest[3] > 3 * largest[2] && largest[3] < 5 * largest[2],
        "{largest:?}"
    );
}

#[test]
fn class_positions_agree_with_the_vm() {
    let befores = [
        ("", Before::Start),
        ("x", Before::Other),
        ("\r", Before::Cr),
        ("\n", Before::Lf),
    ];
    let afters = [
        ("", After::End),
        ("y", After::Other),
        ("\r", After::Cr),
        ("\n", After::Lf),
    ];
    for assertion in [
        Assertion::StartOfText,
        Assertion::EndOfText,
        Assertion::StartOfLine,
        Assertion::EndOfLine,
    ] {
        for (left, before) in befores {
            for (right, after) in afters {
                let text = format!("{left}{right}");
                assert_eq!(
                    holds(assertion, before, after),
                    crate::vm::holds(assertion, &text, left.len()),
                    "{assertion:?} {before:?} {after:?}"
                );
            }
        }
    }
}

// --- The differential property test ------------------------------------------

const SEED: u64 = 0x5AFE_2100_0003;
const CASES: u64 = 20_000;

/// The shortest string over `alphabet`, up to the longest length tried, with
/// two results.
fn brute_force(pattern: &Pattern, alphabet: &[char]) -> Option<String> {
    let longest = if alphabet.len() > 2 { 6 } else { 7 };
    let mut level = vec![String::new()];
    for length in 0..=longest {
        for text in &level {
            if conflict(pattern, text) {
                return Some(text.clone());
            }
        }
        if length < longest {
            level = level
                .iter()
                .flat_map(|t| alphabet.iter().map(move |&c| format!("{t}{c}")))
                .collect();
        }
    }
    None
}

struct Case {
    pattern: Pattern,
    program: Program,
    layout: Layout,
    alphabet: &'static [char],
    brute: Option<String>,
}

fn case(index: u64) -> Case {
    let mut g = Gen::small(SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let pattern = g.pattern();
    let alphabet = g.alphabet();
    let (program, layout) = parts(&pattern);
    let brute = brute_force(&pattern, alphabet);
    Case {
        pattern,
        program,
        layout,
        alphabet,
        brute,
    }
}

#[derive(Default, Debug)]
struct Stats {
    unambiguous: u64,
    ambiguous: u64,
    not_analysed: u64,
    captures_differ: u64,
    beyond_brute_force: u64,
    kinds: [u64; 3],
}

/// One comparison. `Err` is a disagreement between checker and brute force.
fn judge(case: &Case, rules: Rules, stats: &mut Stats) -> Result<(), String> {
    let (analysis, size) = analyse_with(
        &case.pattern,
        &case.program,
        &case.layout,
        &Limits::default(),
        rules,
    )
    .map_err(|e| e.to_string())?;
    if size.states > state_bound(&case.program, &case.layout) {
        return Err(format!("{size:?} exceeds the modelled bound"));
    }
    match analysis {
        AmbiguityAnalysis::NotAnalysed => stats.not_analysed += 1,
        AmbiguityAnalysis::Unambiguous => {
            stats.unambiguous += 1;
            if let Some(text) = &case.brute {
                return Err(format!("said unambiguous, but {text:?} has two results"));
            }
        }
        AmbiguityAnalysis::Ambiguous(found) => {
            stats.ambiguous += 1;
            let witness = found.witness.as_str();
            if !conflict(&case.pattern, witness) {
                return Err(format!("witness {witness:?} has one result"));
            }
            let parses = whole_parses(&case.pattern, witness);
            for reading in &found.readings {
                let reading: Vec<_> = reading
                    .iter()
                    .map(|c| c.as_ref().map(|r| (r.start, r.end)))
                    .collect();
                if !parses.contains(&reading) {
                    return Err(format!("{reading:?} is not a parse of {witness:?}"));
                }
            }
            stats.captures_differ += u64::from(found.readings[0] != found.readings[1]);
            stats.kinds[match found.id {
                DiagnosticId::AmbiguousSteps => 0,
                DiagnosticId::AmbiguousChoice => 1,
                DiagnosticId::AmbiguousRepetition => 2,
                other => return Err(format!("unexpected id {other:?}")),
            }] += 1;
            let length = witness.chars().count();
            match &case.brute {
                Some(shortest) if length > shortest.chars().count() => {
                    return Err(format!("witness {witness:?} is longer than {shortest:?}"));
                }
                Some(_) => {}
                None => {
                    // Right (the oracle just agreed), but outside what the
                    // brute force enumerated: it must be too long, or else
                    // the brute force is broken.
                    let longest = if case.alphabet.len() > 2 { 6 } else { 7 };
                    if length <= longest && witness.chars().all(|c| case.alphabet.contains(&c)) {
                        return Err(format!("brute force missed {witness:?}"));
                    }
                    stats.beyond_brute_force += 1;
                }
            }
        }
    }
    Ok(())
}

#[test]
fn checker_agrees_with_brute_force() {
    let mut stats = Stats::default();
    for index in 0..CASES {
        let case = case(index);
        if let Err(why) = judge(&case, Rules::default(), &mut stats) {
            panic!(
                "seed {SEED:#x} case {index}: {why}\n{:?} {:#?}",
                case.pattern.extent, case.pattern.nodes
            );
        }
    }
    println!("seed {SEED:#x}, {CASES} cases: {stats:?}");
    // Guard against a generator that makes the comparison vacuous.
    assert!(stats.unambiguous > CASES / 5, "{stats:?}");
    assert!(stats.ambiguous > CASES / 10, "{stats:?}");
    assert!(stats.captures_differ > CASES / 100, "{stats:?}");
    assert!(stats.kinds[0] > 0 && stats.kinds[1] > 0 && stats.kinds[2] > 0);
    assert!(stats.not_analysed < CASES / 1_000, "{stats:?}");
}

/// A comparison that cannot fail proves nothing. Each broken checker must be
/// caught on the same cases.
#[test]
fn negative_controls_broken_checkers_are_caught() {
    let all = Rules::default();
    let mutants = [
        (
            "ignores capture tags",
            Rules {
                capture_tags: false,
                ..all
            },
        ),
        (
            "stops at the first branch",
            Rules {
                every_split: false,
                ..all
            },
        ),
        (
            "ignores branch overlap",
            Rules {
                branch_overlap: false,
                ..all
            },
        ),
    ];
    let mut caught = [0_u64; 3];
    for index in 0..2_000 {
        let case = case(index);
        for (count, (_, rules)) in caught.iter_mut().zip(mutants) {
            *count += u64::from(judge(&case, rules, &mut Stats::default()).is_err());
        }
    }
    for (count, (name, _)) in caught.iter().zip(mutants) {
        println!("mutant that {name}: caught on {count} of 2000 cases");
        assert!(*count > 10, "the harness missed a checker that {name}");
    }
}
