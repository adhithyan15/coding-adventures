//! # Tests of the ambiguity check
//!
//! The main one is differential. Random patterns are judged twice: by the
//! product construction, and by brute force (`tests/support/oracle.rs`), which
//! lists every parse of **every** string up to a length and looks for two
//! results. Three negative controls break the construction on purpose, through
//! [`Rules`], and require the same comparison to notice.
//!
//! They live inside the crate so that nothing public can switch a rule off.

use super::graph;
use super::search::{holds, After, Before};
use super::*;
use crate::ir::{AmbiguityPolicy, LineFamily, PositionKind};
use crate::lower::lower;
use crate::program::Assertion;
use crate::support;
use crate::trie::Sharing;
use crate::validate::validate;
use crate::{CheckedPattern, Extent, Ir};
use support::generate::Gen;
use support::oracle::{conflict, whole_parses};

fn parts(pattern: &Pattern) -> (Program, Layout) {
    let facts = validate(pattern, &Limits::default()).expect("valid");
    lower(pattern, &facts, Sharing::Off).expect("lowers")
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
fn reject_passes_only_a_proof_of_no_ambiguity() {
    assert!(reject(&AmbiguityAnalysis::Unambiguous).is_ok());
    for (analysis, id) in [
        (
            AmbiguityAnalysis::NotApplicable,
            DiagnosticId::InconsistentPolicies,
        ),
        (
            AmbiguityAnalysis::NotAnalysed,
            DiagnosticId::AmbiguityCheckLimit,
        ),
    ] {
        assert_eq!(reject(&analysis).map_err(|e| e.id), Err(id));
    }
}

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
        assert!(size.states <= size.bound, "{size:?}");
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
        ("x", Before::Word),
        ("-", Before::Other),
        ("\r", Before::Cr),
        ("\n", Before::Lf),
    ];
    let afters = [
        ("", After::End),
        ("y", After::Word),
        ("é", After::Other),
        ("\r", After::Cr),
        ("\n", After::Lf),
    ];
    for assertion in [
        Assertion::StartOfText,
        Assertion::EndOfText,
        Assertion::StartOfLine,
        Assertion::EndOfLine,
        Assertion::WordBoundary,
        Assertion::NotWordBoundary,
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
    case_from(SEED, index, Gen::pattern)
}

/// The same, from the generator of `one of` lists.
fn keyword_case(index: u64) -> Case {
    case_from(SEED ^ 0x004B_4559, index, Gen::keyword_pattern)
}

fn case_from(seed: u64, index: u64, generate: fn(&mut Gen) -> Pattern) -> Case {
    let mut g = Gen::small(seed.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let pattern = generate(&mut g);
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
    // Only a disagreement between the two judges is an `Err`. A checker that
    // errors, breaks its own bound or a brute force that is broken is a bug
    // in its own right and panics, so no negative control can count it.
    let (analysis, size) = analyse_with(
        &case.pattern,
        &case.program,
        &case.layout,
        &Limits::default(),
        rules,
    )
    .unwrap_or_else(|e| panic!("checker error: {e}: {:?}", case.pattern.nodes));
    assert!(
        size.states <= size.bound,
        "{size:?} exceeds the modelled bound"
    );
    match analysis {
        AmbiguityAnalysis::NotAnalysed => stats.not_analysed += 1,
        AmbiguityAnalysis::NotApplicable => panic!("these cases are leftmost-longest"),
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
                other => panic!("unexpected id {other:?}"),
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
                        panic!("brute force missed {witness:?}");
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

/// The same comparison on keyword lists, where the search walks a trie
/// instead of the branches.
#[test]
fn checker_agrees_with_brute_force_on_keyword_lists() {
    let mut stats = Stats::default();
    for index in 0..CASES {
        let case = keyword_case(index);
        if let Err(why) = judge(&case, Rules::default(), &mut stats) {
            panic!(
                "keyword case {index}: {why}\n{:?} {:#?}",
                case.pattern.extent, case.pattern.nodes
            );
        }
    }
    println!("keyword lists, {CASES} cases: {stats:?}");
    assert!(stats.unambiguous > CASES / 10, "{stats:?}");
    assert!(stats.ambiguous > CASES / 10, "{stats:?}");
    assert!(stats.captures_differ > CASES / 100, "{stats:?}");
    assert!(stats.kinds[0] > 0 && stats.kinds[1] > 0);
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
        (
            "merges duplicate keywords away",
            Rules {
                keep_duplicates: false,
                ..all
            },
        ),
        (
            "skips branches that match nothing",
            Rules {
                empty_pairs: false,
                ..all
            },
        ),
    ];
    let mut caught = [0_u64; 5];
    // Both generators: the first builds the shapes of the first three rules,
    // the second the shapes of the last two.
    for case in (0..2_000).map(case).chain((0..2_000).map(keyword_case)) {
        for (count, (_, rules)) in caught.iter_mut().zip(mutants) {
            *count += u64::from(judge(&case, rules, &mut Stats::default()).is_err());
        }
    }
    for (count, (name, _)) in caught.iter().zip(mutants) {
        println!("mutant that {name}: caught on {count} of 4000 cases");
        assert!(*count > 10, "the harness missed a checker that {name}");
    }
}

/// A checker that *errors* must not look like a checker that was caught.
/// Here the replay is handed a tree that does not match its program, which it
/// reports as `SFX-INT-001`.
#[test]
#[should_panic(expected = "checker error")]
fn a_checker_error_is_never_counted_as_caught() {
    let either = pattern(Extent::Search, |ir| {
        let x = ir.literal("a");
        let y = ir.literal("a");
        ir.choice(&[x, y])
    });
    let (program, layout) = parts(&either);
    let other = pattern(Extent::Search, |ir| {
        ir.literal("a");
        ir.literal("a");
        ir.literal("a")
    });
    let case = Case {
        pattern: other,
        program,
        layout,
        alphabet: &['a'],
        brute: None,
    };
    let _ = judge(&case, Rules::default(), &mut Stats::default());
}

// --- The check's own budgets -------------------------------------------------

fn analysis_under(p: &Pattern, limits: Limits) -> (AmbiguityAnalysis, usize) {
    let (program, layout) = parts(p);
    let (analysis, size) =
        analyse_with(p, &program, &layout, &limits, Rules::default()).expect("no internal error");
    (analysis, size.states)
}

/// Every step budget from nothing to plenty: the answer is "not analysed" or
/// the true one, never an internal error. In particular the VM run that
/// confirms a witness draws on the same budget, so running out there is "not
/// analysed" and not "the witness could not be confirmed".
#[test]
fn every_step_budget_gives_not_analysed_or_the_truth() {
    let p = pattern(Extent::Search, |ir| {
        let n = digits(ir);
        let n = ir.capture("n", n);
        let m = digits(ir);
        let m = ir.capture("m", m);
        ir.seq(&[n, m])
    });
    let (truth, _) = analysis_under(&p, Limits::default());
    assert!(matches!(truth, AmbiguityAnalysis::Ambiguous(_)));
    let mut needed = None;
    for steps in 0..2_000 {
        let limits = Limits {
            max_ambiguity_check_steps: steps,
            ..Limits::default()
        };
        let (analysis, _) = analysis_under(&p, limits);
        if analysis == AmbiguityAnalysis::NotAnalysed {
            assert_eq!(needed, None, "a bigger budget did worse at {steps}");
        } else {
            assert_eq!(analysis, truth);
            needed.get_or_insert(steps);
        }
    }
    assert!(needed.is_some());
}

/// The confirmation run is not free: its steps are charged, so a budget that
/// is just big enough for the search is not enough for the whole check.
#[test]
fn the_confirmation_run_draws_on_the_budget() {
    let p = pattern(Extent::Search, |ir| {
        let x = ir.literal("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let y = ir.literal("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        ir.choice(&[x, y])
    });
    let (program, layout) = parts(&p);
    let limits = Limits::default();
    let mut search_budget = search::Budget::new(u64::MAX, u64::MAX);
    let (verdict, _) = search::search(&program, &layout, &mut search_budget, Rules::default());
    let Verdict::Found(found) = verdict else {
        panic!("{verdict:?}");
    };
    let searching = u64::MAX - search_budget.left();
    // Enough to search and to start confirming, not enough to finish.
    for extra in [0, 70, 100] {
        let mut budget = search::Budget::new(extra, u64::MAX);
        assert!(
            matches!(
                confirm::confirm(&p, &program, &layout, &found, &mut budget),
                Err(confirm::Failure::OutOfBudget)
            ),
            "{extra}"
        );
        let short = Limits {
            max_ambiguity_check_steps: searching + extra,
            ..limits
        };
        assert_eq!(
            analysis_under(&p, short).0,
            AmbiguityAnalysis::NotAnalysed,
            "{extra}"
        );
    }
}

/// An outer-loop iteration with nothing to pair it with is still work: one
/// reader here reaches many instructions and the other reaches none.
#[test]
fn unpaired_leaves_are_charged() {
    let p = pattern(Extent::Search, |ir| ir.literal("a"));
    let (program, _) = parts(&p);
    let many = search::Closure {
        leaves: (0..1_000)
            .map(|_| (search::Leaf::Consume(0), Default::default()))
            .collect(),
        sites: Vec::new(),
        index: None,
    };
    let none = search::Closure {
        leaves: Vec::new(),
        sites: Vec::new(),
        index: None,
    };
    for (steps, enough) in [(999, false), (1_000, true)] {
        let mut budget = search::Budget::new(steps, u64::MAX);
        let paired = search::pair_alone(&program, &mut budget, (&many, &none));
        assert_eq!(paired, enough, "{steps}");
    }
}

/// Memory has its own budget, and running out of it is "not analysed".
#[test]
fn the_memory_budget_stops_the_check() {
    let p = pattern(Extent::Search, |ir| {
        let mut steps: Vec<NodeId> = (0..30).map(|_| optional(ir, "a")).collect();
        steps.push(ir.literal("b"));
        ir.seq(&steps)
    });
    let (truth, states) = analysis_under(&p, Limits::default());
    assert_eq!(truth, AmbiguityAnalysis::Unambiguous);
    for bytes in [0, 1_000, (states * search::STATE_BYTES) as u64] {
        let limits = Limits {
            max_ambiguity_check_bytes: bytes,
            ..Limits::default()
        };
        let (analysis, seen) = analysis_under(&p, limits);
        assert_eq!(analysis, AmbiguityAnalysis::NotAnalysed, "{bytes}");
        assert!(seen as u64 <= bytes / search::STATE_BYTES as u64, "{seen}");
    }
    let error = CheckedPattern::compile(
        &p,
        Limits {
            max_ambiguity_check_bytes: 1_000,
            ..Limits::default()
        },
    )
    .expect_err("fails closed");
    assert_eq!(error.id, DiagnosticId::AmbiguityCheckLimit);
}

/// Found by the differential fuzz target. `($ | $ | "\r"){0,2}` then "aa": on
/// "\raa" the first round can match nothing through either `$` and the second
/// consume the break. Every round is a step of the derivation, so the two
/// readings differ and the pattern is refused (SAFEX20 §6.1). The oracle
/// lists empty rounds too, and confirms the witness.
#[test]
fn overlapping_branches_in_an_empty_round_are_refused() {
    let build = |ir: &mut Ir| {
        let x = ir.position(PositionKind::EndOfLine(LineFamily::Safex));
        let y = ir.position(PositionKind::EndOfLine(LineFamily::Safex));
        let z = ir.literal("\r");
        let c = ir.choice(&[x, y, z]);
        let r = ir.repeat(c, 0, Some(2));
        let tail = ir.literal("aa");
        ir.seq(&[r, tail])
    };
    let found = refused(Extent::WholeText, build);
    assert_eq!(
        (found.id.as_str(), found.witness.as_str()),
        ("SFX-AMBIG-002", "\raa")
    );
    assert!(conflict(&pattern(Extent::WholeText, build), &found.witness));
    // The same with no maximum: one spare empty round is enough.
    let star = |ir: &mut Ir| {
        let x = ir.position(PositionKind::EndOfLine(LineFamily::Safex));
        let y = ir.position(PositionKind::EndOfLine(LineFamily::Safex));
        let z = ir.literal("\r");
        let c = ir.choice(&[x, y, z]);
        let r = ir.repeat(c, 0, None);
        let tail = ir.literal("aa");
        ir.seq(&[r, tail])
    };
    let found = refused(Extent::WholeText, star);
    assert!(conflict(&pattern(Extent::WholeText, star), &found.witness));
}

/// The run of the VM that confirms a witness gets the bytes that are left,
/// not an unlimited workspace.
#[test]
fn the_confirmation_run_draws_on_the_byte_budget() {
    let p = pattern(Extent::Search, |ir| {
        let x = ir.literal("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let y = ir.literal("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        ir.choice(&[x, y])
    });
    let (program, layout) = parts(&p);
    let mut search_budget = search::Budget::new(u64::MAX, u64::MAX);
    let (verdict, _) = search::search(&program, &layout, &mut search_budget, Rules::default());
    let Verdict::Found(found) = verdict else {
        panic!("{verdict:?}");
    };
    let confirm_with = |bytes| {
        let mut budget = search::Budget::new(u64::MAX, bytes);
        confirm::confirm(&p, &program, &layout, &found, &mut budget)
    };
    // Too little for the VM's workspace: out of budget, never "unconfirmed".
    for bytes in [0, 1_000, 4_000] {
        assert!(
            matches!(confirm_with(bytes), Err(confirm::Failure::OutOfBudget)),
            "{bytes}"
        );
    }
    assert!(confirm_with(1 << 20).is_ok());
}

/// Comparing two readers' slot sets costs what it reads.
#[test]
fn unequal_slot_sets_are_charged_by_their_length() {
    let p = pattern(Extent::Search, |ir| ir.literal("a"));
    let (program, _) = parts(&p);
    let closure = || {
        let slots = std::rc::Rc::new(search::Marks {
            slots: (0..100).collect(),
            ..Default::default()
        });
        search::Closure {
            leaves: vec![(search::Leaf::Exit, slots)],
            sites: Vec::new(),
            index: None,
        }
    };
    let one = closure();
    let other = closure();
    // Outer and inner step; then 100 words only when the `Rc`s differ.
    for (pair, needed) in [((&one, &one), 2), ((&one, &other), 102)] {
        for (steps, enough) in [(needed - 1, false), (needed, true)] {
            let mut budget = search::Budget::new(steps, u64::MAX);
            let paired = search::pair_alone(&program, &mut budget, pair);
            assert_eq!(paired, enough, "{needed} {steps}");
        }
    }
}

/// A keyword list costs its trie, not the square of its length: the states
/// grow with the number of words and stay under two per instruction.
#[test]
fn a_keyword_list_costs_its_trie() {
    for count in [50_u32, 100, 200, 400] {
        // Distinct words: the number written in base 26, three letters.
        let words: Vec<String> = (0..count)
            .map(|i| {
                [i / 676, i / 26 % 26, i % 26]
                    .iter()
                    .map(|&d| char::from(b'a' + d as u8))
                    .collect()
            })
            .collect();
        let p = pattern(Extent::Search, |ir| {
            let branches: Vec<NodeId> = words.iter().map(|w| ir.literal(w)).collect();
            ir.choice(&branches)
        });
        let (program, layout) = parts(&p);
        let (analysis, size) =
            analyse_with(&p, &program, &layout, &Limits::default(), Rules::default()).unwrap();
        assert_eq!(analysis, AmbiguityAnalysis::Unambiguous);
        assert!(
            size.states <= 2 * program.insts.len(),
            "{count} words: {size:?}"
        );
    }
}

// --- Fixes from the M2b review -----------------------------------------------

/// Naming the branches of an overlap walks the witness once, and pays for it.
/// It used to walk it again for every branch of the choice, uncharged.
#[test]
fn naming_an_overlap_charges_the_walk_over_the_witness() {
    let p = pattern(Extent::Search, |ir| {
        let mut words: Vec<NodeId> = ["aa", "ab", "ac"].iter().map(|w| ir.literal(w)).collect();
        // A branch that is not a literal keeps the choice a choice.
        words.push(ir.set(&[('z', 'z')]));
        ir.choice(&words)
    });
    let (program, layout) = parts(&p);
    let rules = Rules::default();
    let mut budget = search::Budget::new(u64::MAX, u64::MAX);
    let Ok(graph) = graph::Graph::build(&program, &layout, &mut budget, rules) else {
        panic!("within budget");
    };
    let witness = format!("{}ab", "x".repeat(10_000));
    let overlap = search::Overlap {
        site: 0,
        branches: (0, 0),
        from: 10_000,
        to: 10_002,
    };
    let named = |steps| {
        let mut budget = search::Budget::new(steps, u64::MAX);
        graph.original(&program, &layout, overlap, &witness, &mut budget)
    };
    assert!(named(10_000).is_err(), "the witness walk is charged");
    let Ok(Some(found)) = named(20_000) else {
        panic!("within budget");
    };
    assert_eq!(found.branches, (1, 1), "the trie reading spelled `ab`");
}

/// Choosing the diagnostic's kind walks both paths, and pays for them.
#[test]
fn classifying_a_witness_charges_the_paths() {
    let p = pattern(Extent::Search, |ir| ir.literal("a"));
    let (program, layout) = parts(&p);
    let path = vec![(0, 0); 100];
    for (steps, enough) in [(199, false), (200, true)] {
        let mut budget = search::Budget::new(steps, u64::MAX);
        let done = confirm::classify(&p, &program, &layout, &path, &path, &mut budget);
        assert_eq!(done.is_ok(), enough, "{steps}");
    }
}

/// One extra copy of a duplicate keyword is enough. With all 500 beside the
/// trie, pairing them ran out of budget instead of naming the ambiguity.
#[test]
fn hundreds_of_copies_of_one_keyword_are_ambiguous_not_unanalysed() {
    for other in [Some("b"), None] {
        let found = refused(Extent::Search, |ir| {
            let mut words: Vec<NodeId> = (0..500).map(|_| ir.literal("a")).collect();
            words.extend(other.map(|w| ir.literal(w)));
            ir.choice(&words)
        });
        assert_eq!(
            (found.id.as_str(), found.witness.as_str()),
            ("SFX-AMBIG-002", "a")
        );
        assert_ne!(found.steps[0].path, found.steps[1].path);
    }
}

/// A branch that reaches the same first character two ways is listed once.
#[test]
fn first_character_ranges_are_listed_once_per_branch() {
    let p = pattern(Extent::Search, |ir| {
        let x = ir.set(&[('a', 'a')]);
        let y = ir.set(&[('a', 'a')]);
        let either = ir.choice(&[x, y]);
        let z = ir.set(&[('b', 'b')]);
        ir.choice(&[either, z])
    });
    let (program, layout) = parts(&p);
    let outer = (0..layout.sites.len())
        .find(|&s| layout.sites[s].node == p.root.0)
        .expect("the outer choice");
    assert_eq!(
        search::first_ranges(&program, &layout, outer),
        [(97, 97, 0), (98, 98, 1)]
    );
}

/// The copy of the program the search walks can grow, so the copy is charged
/// with room to be reallocated.
#[test]
fn the_graph_charges_room_to_grow() {
    let p = pattern(Extent::Search, |ir| ir.literal("abcdefgh"));
    let (program, layout) = parts(&p);
    let exact = (program.insts.len() * std::mem::size_of::<crate::program::Inst>()) as u64;
    for (bytes, enough) in [
        (exact, false),
        (exact * search::GROWTH as u64 - 1, false),
        (exact * search::GROWTH as u64, true),
    ] {
        let mut budget = search::Budget::new(u64::MAX, bytes);
        let built = graph::Graph::build(&program, &layout, &mut budget, Rules::default());
        assert_eq!(built.is_ok(), enough, "{bytes}");
    }
}

/// Indexing a closure's leaves by character only skips pairs that cannot
/// step, so the whole analysis (witness, readings and steps included) is the
/// same with the index everywhere as with none. Its brute-force comparison
/// runs with the index everywhere too: the generators' closures are small and
/// would otherwise never reach it.
#[test]
fn indexing_the_leaves_changes_no_answer() {
    let every = Rules {
        indexed_above: 0,
        ..Rules::default()
    };
    let never = Rules {
        indexed_above: usize::MAX,
        ..Rules::default()
    };
    let mut stats = Stats::default();
    for case in (0..CASES / 4)
        .map(case)
        .chain((0..CASES / 4).map(keyword_case))
    {
        let analysis = |rules| {
            analyse_with(
                &case.pattern,
                &case.program,
                &case.layout,
                &Limits::default(),
                rules,
            )
            .expect("no internal error")
            .0
        };
        assert_eq!(analysis(every), analysis(never), "{:?}", case.pattern.nodes);
        judge(&case, every, &mut stats).unwrap_or_else(|why| panic!("{why}"));
    }
    println!("indexed: {stats:?}");
}

/// The check's sizes saturate, and a saturated size is over every budget: it
/// used to be charged against a budget of `u64::MAX`, and accepted.
#[test]
fn a_saturated_size_is_over_a_budget_of_every_u64() {
    let budget = || super::search::Budget::new(u64::MAX, u64::MAX);
    assert!(budget().keep(usize::MAX).is_err());
    assert!(budget().charge(u64::MAX).is_err());
    assert!(budget().keep(usize::MAX - 1).is_ok());
    assert!(budget().charge(u64::MAX - 1).is_ok());
}
