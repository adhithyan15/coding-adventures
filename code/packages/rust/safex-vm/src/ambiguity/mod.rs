//! # The ambiguity check (SAFEX20 §7)
//!
//! A pattern is ambiguous when some text has **two readings with different
//! results**. A reading's result is its captures, and also **which branch of
//! a choice matched a piece of text** (SAFEX20 §7.2, `SFX-AMBIG-002`: "which
//! branch matched is part of the result"). So two things are errors:
//!
//! 1. two readings of one span set a capture differently, or one sets it and
//!    the other does not;
//! 2. two branches of one choice can match the same text at the same place.
//!
//! Readings that differ only in some other way (`a*a*` splitting `"aaa"` with
//! no captures to see it) give the same result and are accepted.
//!
//! ## Why only whole inputs need to be searched
//!
//! SafeX asks about every input, start and span. But every position test in
//! the instruction set only gets *more* true when the text around a span is
//! cut away: the span's start becomes the start of the text and of a line, and
//! its end the end of both. So if a span inside a long input has two readings,
//! the span **on its own** has them too. The search therefore looks for one
//! string `w` whose two readings both cover all of it. That also makes `w`
//! the match `find` returns on `w`, in every extent. (`each line` adds one
//! restriction: `w` is a single line, so it has no break characters.)
//!
//! ## `except`
//!
//! The program holds an `except` as its product ([`crate::product`]), whose
//! choices are no longer those of the tree. The block is one recogniser to the
//! search above, and each of its two sides is checked **on its own**, as a
//! whole-text pattern, for branches that match the same text. All those
//! searches draw on the one pair of budgets.
//!
//! ## The parts
//!
//! | Module | Job |
//! |---|---|
//! | `graph` | merges the literal branches of each choice into a trie |
//! | `search` | runs two readings side by side, breadth first, and finds the shortest `w` |
//! | `confirm` | replays `w` by a different method and produces the two readings |
//! | this one | turns the result into an [`AmbiguityAnalysis`] |
//!
//! Every step of work in the first two is charged to
//! [`Limits::max_ambiguity_check_steps`], and the memory they keep to
//! [`Limits::max_ambiguity_check_bytes`]. Running out of either gives
//! [`AmbiguityAnalysis::NotAnalysed`], which is **not** "no ambiguity".

mod confirm;
mod derivation;
mod graph;
mod search;
#[cfg(test)]
mod tests;

use crate::error::{CompileError, DiagnosticId};
use crate::ir::{Extent, NodeKind, Pattern, Span};
use crate::limits::Limits;
use crate::lower::Layout;
use crate::program::{Inst, Program};
use crate::trie::Sharing;
use crate::NodeId;
pub(crate) use search::{holds, After, Before};
use search::{Rules, Verdict};
use std::ops::Range;

/// One reading's captures, as byte ranges into the witness, in
/// [`crate::CheckedPattern::capture_names`] order.
pub type Captures = Vec<Option<Range<usize>>>;

/// What the ambiguity check concluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AmbiguityAnalysis {
    /// The whole search finished and found no two results for any input.
    Unambiguous,
    /// Two results exist, and here is a shortest text that shows it.
    Ambiguous(Box<Ambiguity>),
    /// The budget ran out. This is not the same as "no ambiguity found".
    NotAnalysed,
    /// Under `leftmost-first` the question does not arise: the first
    /// alternative, and the longer repetition, win by definition.
    NotApplicable,
}

/// A step of the pattern involved in an ambiguity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmbiguousStep {
    /// The IR node.
    pub node: NodeId,
    /// Child indices from the root to it.
    pub path: Vec<usize>,
    /// The front end's span for it.
    pub span: Span,
}

/// A confirmed ambiguity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ambiguity {
    /// `SFX-AMBIG-001`, `-002` or `-003`.
    pub id: DiagnosticId,
    /// A shortest text with two results. Both readings match the same part of
    /// it: all of it, except that a `text up to` may need the stop it found to
    /// lie just after the match.
    pub witness: String,
    /// The two readings' captures. For two overlapping branches they can be
    /// equal: the results then differ in which branch matched.
    pub readings: [Captures; 2],
    /// The step each reading used where they part.
    pub steps: [AmbiguousStep; 2],
}

/// The fixed sentence for an ambiguity kind, with a suggested rewrite.
fn explanation(id: DiagnosticId) -> &'static str {
    match id {
        DiagnosticId::AmbiguousChoice => {
            "two branches can match the same text; make them exclude each other or merge them"
        }
        DiagnosticId::AmbiguousRepetition => {
            "a repeated step can match the same text two ways; let it match nothing in only one way"
        }
        _ => {
            "neighbouring steps can divide the same text two ways; require a separator between them"
        }
    }
}

/// A lowered program and where its instructions came from.
pub(crate) type Lowered<'a> = (&'a Program, &'a Layout);

/// Run the check on a validated program. The search reads `checked`; a
/// witness is confirmed against `run`, the program the VM's semantics are
/// written in. They differ only for `text up to` ([`crate::lower::Form`]).
///
/// # Errors
///
/// Only `SFX-INT-001`: the search reported a witness that the replay could
/// not confirm. An unconfirmed witness is never shown to anyone.
pub(crate) fn analyse(
    pattern: &Pattern,
    checked: Lowered<'_>,
    run: Lowered<'_>,
    limits: &Limits,
) -> Result<AmbiguityAnalysis, CompileError> {
    analyse_forms(pattern, checked, run, limits, Rules::default()).map(|(a, _)| a)
}

/// [`analyse`] with the search's rules injected (tests break them on purpose)
/// and the search's size reported, for a program both forms of which are the
/// same.
#[cfg(test)]
fn analyse_with(
    pattern: &Pattern,
    program: &Program,
    layout: &Layout,
    limits: &Limits,
    rules: Rules,
) -> Result<(AmbiguityAnalysis, search::Size), CompileError> {
    analyse_forms(pattern, (program, layout), (program, layout), limits, rules)
}

fn analyse_forms(
    pattern: &Pattern,
    (program, layout): Lowered<'_>,
    (run, run_layout): Lowered<'_>,
    limits: &Limits,
    rules: Rules,
) -> Result<(AmbiguityAnalysis, search::Size), CompileError> {
    let mut budget = search::Budget::new(
        limits.max_ambiguity_check_steps,
        limits.max_ambiguity_check_bytes,
    );
    for node in &pattern.nodes {
        let NodeKind::Except { child, excluded } = node.kind else {
            continue;
        };
        for side in [child, excluded] {
            let found = side_alone(pattern, side.0, limits, &mut budget)?;
            if found != AmbiguityAnalysis::Unambiguous {
                return Ok((found, search::Size::default()));
            }
        }
    }
    let (verdict, size) = search::search(program, layout, &mut budget, rules);
    let run = (run, run_layout);
    let analysis = judge(pattern, verdict, run, &mut budget)?;
    Ok((analysis, size))
}

/// One side of an `except`, checked as a pattern over the whole text. What it
/// finds is told in terms of the whole pattern's nodes.
///
/// The check does not see what surrounds the block, so it cannot judge a
/// position test: `\B` before `a` never holds in the side on its own, and
/// holds after `x`. Every position test is therefore **taken to pass** (it is
/// replaced by the empty sequence), which only adds paths. A side found
/// unambiguous that way is unambiguous. Anything else found may be an artefact
/// of the dropped tests, so it is **not analysed**.
fn side_alone(
    pattern: &Pattern,
    root: usize,
    limits: &Limits,
    budget: &mut search::Budget,
) -> Result<AmbiguityAnalysis, CompileError> {
    let (mut alone, old) = crate::product::subtree(pattern, &[root], Extent::WholeText);
    let mut assumed = false;
    for node in &mut alone.nodes {
        if matches!(node.kind, NodeKind::Position(_)) {
            node.kind = NodeKind::Seq(Vec::new());
            assumed = true;
        }
    }
    let facts = crate::validate::validate(&alone, limits)?;
    let (program, layout) = crate::lower::lower(&alone, &facts, Sharing::Off)
        .ok_or_else(|| CompileError::global(DiagnosticId::CompilerInvariant, "lowering failed"))?;
    program.validate(limits)?;
    let (verdict, _) = search::search(&program, &layout, budget, Rules::default());
    let mut analysis = judge(&alone, verdict, (&program, &layout), budget)?;
    if assumed && analysis != AmbiguityAnalysis::Unambiguous {
        return Ok(AmbiguityAnalysis::NotAnalysed);
    }
    if let AmbiguityAnalysis::Ambiguous(found) = &mut analysis {
        for step in &mut found.steps {
            let span = step.span;
            *step = confirm::step_of(pattern, old[step.node.0]);
            step.span = span;
        }
    }
    Ok(analysis)
}

/// What the search's verdict means, once a witness has been replayed.
fn judge(
    pattern: &Pattern,
    verdict: Verdict,
    (run, run_layout): Lowered<'_>,
    budget: &mut search::Budget,
) -> Result<AmbiguityAnalysis, CompileError> {
    Ok(match verdict {
        Verdict::None => AmbiguityAnalysis::Unambiguous,
        Verdict::OutOfBudget => AmbiguityAnalysis::NotAnalysed,
        Verdict::Found(found) => {
            match confirm::confirm(pattern, run, run_layout, &found, budget) {
                Ok(ambiguity) => AmbiguityAnalysis::Ambiguous(Box::new(ambiguity)),
                Err(confirm::Failure::OutOfBudget) => AmbiguityAnalysis::NotAnalysed,
                // The search takes every window to pass, so what it finds may
                // not happen: the pattern was not analysed, and is refused.
                Err(confirm::Failure::Unconfirmed) if !run.looks.is_empty() => {
                    AmbiguityAnalysis::NotAnalysed
                }
                Err(confirm::Failure::Unconfirmed) => {
                    return Err(CompileError::global(
                        DiagnosticId::CompilerInvariant,
                        "the ambiguity check could not confirm its own witness",
                    ))
                }
            }
        }
    })
}

/// The checks of a pattern with `the same text as` (SAFEX20 §7.3), on the
/// check's program, in which each comparison is a copy of its capture's
/// sub-language. `saves` are the closing `Save` slots of the captures referred
/// to.
///
/// 1. `SFX-PRIM-006`: the paths from the start to each of those slots read
///    every text one way only ([`derivation`]).
/// 2. The pattern with the copies has no two results. It reads every text the
///    real pattern reads, so "none" holds for the real one too.
///
/// A two-results finding here is of the copy, which may read what the real
/// comparison would not. No witness is shown and nothing is claimed either
/// way: the pattern is **not analysed**, and refused whatever the policy.
///
/// # Errors
///
/// `SFX-PRIM-006`, or `SFX-LIM-007` for "not decided" and "out of budget".
pub(crate) fn analyse_equality(
    (program, layout): Lowered<'_>,
    saves: &[usize],
    limits: &Limits,
) -> Result<(), CompileError> {
    let limit = |why| CompileError::global(DiagnosticId::AmbiguityCheckLimit, why);
    let out_of_budget = "the ambiguity check ran out of budget, so the pattern was not analysed";
    // One budget for all the prefixes and the search after them: the check of
    // one pattern never spends more than the configured steps and bytes.
    let mut shared = search::Budget::new(
        limits.max_ambiguity_check_steps,
        limits.max_ambiguity_check_bytes,
    );
    for &slot in saves {
        let target = program.insts.iter().position(|&i| i == Inst::Save(slot));
        // A capture under `{0,0}` is never written out, nor is its reader.
        let Some(target) = target else {
            continue;
        };
        match derivation::unambiguous_up_to(program, target, &mut shared) {
            Ok(true) => {}
            Ok(false) => {
                return Err(CompileError::global(
                    DiagnosticId::AmbiguousBeforeCapture,
                    "everything up to a capture that the same text as reads \
                     must read a text one way only",
                ))
            }
            Err(search::Exhausted) => return Err(limit(out_of_budget)),
        }
    }
    match search::search(program, layout, &mut shared, Rules::default()).0 {
        Verdict::None => Ok(()),
        Verdict::OutOfBudget => Err(limit(out_of_budget)),
        Verdict::Found(_) => Err(limit(
            "with the same text as read as any text its capture allows, the pattern has \
             two results, so it was not decided",
        )),
    }
}

/// What `ambiguity: reject` does with an analysis: only "unambiguous" passes.
///
/// [`AmbiguityAnalysis::NotApplicable`] is refused too. The header check never
/// lets `leftmost-first` get here with `reject`; this does not rely on it.
pub(crate) fn reject(analysis: &AmbiguityAnalysis) -> Result<(), CompileError> {
    match analysis {
        AmbiguityAnalysis::Unambiguous => Ok(()),
        AmbiguityAnalysis::NotApplicable => Err(CompileError::global(
            DiagnosticId::InconsistentPolicies,
            "leftmost-first is not checked for ambiguity, so it needs ambiguity: report",
        )),
        AmbiguityAnalysis::NotAnalysed => Err(CompileError::global(
            DiagnosticId::AmbiguityCheckLimit,
            "the ambiguity check ran out of budget, so the pattern was not analysed",
        )),
        AmbiguityAnalysis::Ambiguous(found) => Err(CompileError {
            id: found.id,
            path: found.steps[0].path.clone(),
            span: Some(found.steps[0].span),
            explanation: explanation(found.id),
            ambiguity: Some(found.clone()),
        }),
    }
}
