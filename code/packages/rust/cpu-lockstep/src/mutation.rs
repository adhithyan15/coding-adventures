//! The gate-mutation hook.
//!
//! G6 and the sabotage controls of the quality ladder ask: *if one gate of the
//! design were wrong, would the lock-step harness notice?*  A harness that
//! cannot see a broken gate is not evidence of anything.  This module defines
//! the small interface a chip's netlist adapter implements so the harness can
//! ask that question; it contains **no netlist knowledge** itself.
//!
//! ```text
//!   GateMutable::mutation_count()   how many single-fault mutants exist
//!   GateMutable::set_mutation(Some(i))   switch mutant i on (None = healthy)
//!   GateMutable::active_mutation()   which one is on now (None = healthy)
//!   mutation_sweep(reference, mutant, program, bound)
//!        0. baseline: with no mutation, run lock step; if the healthy design
//!           already diverges, stop (BaselineDiverged) and run no mutant;
//!           if an extended field both oracles claim was not compared at every
//!           row, stop (ExtNotCompared) and run no mutant
//!        for each i: switch it on, check reset() kept it, run lock step against
//!        the healthy reference, record the first divergence step (killed) or
//!        none (survived)
//! ```
//!
//! ## Why the baseline matters
//!
//! "Killed" means "the mutant differs from the reference".  If the *healthy*
//! design already differs, every mutant differs too, and a sweep would report
//! 100% kills for a design that is simply wrong (or for mutants that change
//! nothing).  So the sweep first proves the healthy design agrees.
//!
//! The Ingot-4 netlist adapter (issue #20797) will implement [`GateMutable`] by
//! forcing a gate output to a constant or inverting it (a stuck-at / flip
//! fault).  Survivors are not automatically bugs: a fault on logic the program
//! never exercises, or an equivalent mutant, survives.  The sweep reports them;
//! the caller decides.  This crate's own tests drive the interface with a
//! deliberately faulty mock oracle.

use crate::oracle::{Oracle, OracleError};
use crate::runner::{run_lockstep, LockstepError, Verdict};

/// The most mutants one sweep accepts.
///
/// A single-fault list is roughly two stuck-at faults per cell: a 1,500-cell
/// netlist gives about 3,000.  100,000 leaves a wide margin for a much larger
/// chip while still bounding total work to `MAX_MUTANTS * max_steps` rather
/// than whatever a caller-supplied `mutation_count()` claims.
pub const MAX_MUTANTS: usize = 100_000;

/// The most lock-step steps one sweep may ask for, counting the healthy
/// baseline run: `(mutants + 1) * max_steps` must not exceed this.
///
/// [`MAX_MUTANTS`] and [`MAX_STEP_BOUND`](crate::MAX_STEP_BOUND) each bound
/// one factor, but their product (10^11 steps) is hours of CPU.  The need is
/// far smaller: Ingot-4's single-fault list is about 3,000 mutants and its
/// golden programs halt within about 10,000 steps, so a full sweep is about
/// 3 * 10^7 steps.  10^8 leaves a margin of three and refuses the rest
/// before any oracle runs.
///
/// ```text
///   mutants   max_steps   (mutants + 1) * max_steps   verdict
///   3,000     10,000      30,010,000                  runs
///   100,000   10          1,000,010                   runs (the MAX_MUTANTS edge)
///   100,000   1,000,000   100,001,000,000             refused: SweepTooLarge
/// ```
pub const MAX_SWEEP_STEPS: u64 = 100_000_000;

/// An oracle that can have exactly one injected fault at a time.
///
/// ## Contract: `reset()` must keep the active mutation
///
/// The runner calls `reset()` before every run (see [`Oracle`]).  The mutation
/// is a property of the *design*, not of the machine state, so `reset()` must
/// leave it switched on; otherwise every "mutant" run would execute the healthy
/// design and report a survivor.  The sweep checks this: after
/// `set_mutation(Some(i))` and `reset()` it asks
/// [`active_mutation`](GateMutable::active_mutation) and refuses with
/// [`LockstepError::MutationLostOnReset`] if the answer is not `Some(i)`.
///
/// What the check cannot see: an oracle whose `active_mutation()` lies (says
/// `Some(i)` while running healthy).  That is a bug in trusted adapter code,
/// and the baseline run plus the survivors list are the remaining defence.
pub trait GateMutable: Oracle {
    /// Number of distinct single-fault mutants.
    fn mutation_count(&self) -> usize;
    /// Human-readable label of mutant `index`, `None` if out of range.
    fn mutation_label(&self, index: usize) -> Option<String>;
    /// Activate mutant `index`, or restore the healthy design with `None`.
    /// An out-of-range index is an error, never a panic.
    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError>;
    /// The mutant currently switched on, `None` if the design is healthy.
    /// Must be a pure read and must survive [`Oracle::reset`].
    fn active_mutation(&self) -> Option<usize>;
}

/// What one mutant did to the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationOutcome {
    /// Mutant index.
    pub index: usize,
    /// Its label.
    pub label: String,
    /// Step of the first divergence from the healthy reference, or `None` if the
    /// mutant survived this program.
    pub first_divergence_step: Option<u64>,
}

impl MutationOutcome {
    /// True if the harness noticed the fault.
    pub fn killed(&self) -> bool {
        self.first_divergence_step.is_some()
    }
}

/// Run every single-fault mutant of `mutant` against `reference`.
///
/// The healthy design is restored before returning, also on error.  Before any
/// mutant runs, the healthy design is run against `reference`; if it does not
/// agree the sweep returns [`LockstepError::BaselineDiverged`].  Every extended
/// field that *both* oracles claim ([`Oracle::ext_claims`]) must also have been
/// compared at every row of that run, else [`LockstepError::ExtNotCompared`]:
/// a sweep that silently stopped looking at RAM would report false survivors
/// and prove nothing about it.  The number of
/// mutants is the oracle's own but capped at [`MAX_MUTANTS`], and each run is
/// bounded by `max_steps`; the whole sweep, baseline included, is refused
/// up front unless `(mutants + 1) * max_steps` is at most [`MAX_SWEEP_STEPS`].
pub fn mutation_sweep<M: GateMutable>(
    reference: &mut dyn Oracle,
    mutant: &mut M,
    program: &[u8],
    max_steps: u64,
) -> Result<Vec<MutationOutcome>, LockstepError> {
    // The body is not generic: one copy of the logic, whatever the oracle type.
    sweep(reference, mutant, program, max_steps)
}

fn sweep(
    reference: &mut dyn Oracle,
    mutant: &mut dyn GateMutable,
    program: &[u8],
    max_steps: u64,
) -> Result<Vec<MutationOutcome>, LockstepError> {
    let result = sweep_inner(reference, mutant, program, max_steps);
    // Always leave the design healthy; the first error wins.
    let restored = mutant.set_mutation(None);
    let outcomes = result?;
    restored.map_err(|e| LockstepError::State {
        oracle: crate::runner::sanitise(mutant.name()),
        message: crate::runner::sanitise(&e.0),
    })?;
    Ok(outcomes)
}

fn sweep_inner(
    reference: &mut dyn Oracle,
    mutant: &mut dyn GateMutable,
    program: &[u8],
    max_steps: u64,
) -> Result<Vec<MutationOutcome>, LockstepError> {
    let count = mutant.mutation_count();
    if count > MAX_MUTANTS {
        return Err(LockstepError::TooManyMutants {
            given: count,
            max: MAX_MUTANTS,
        });
    }
    // Total work: every mutant plus the baseline, each up to `max_steps`.
    // `count <= MAX_MUTANTS`, so `count + 1` cannot overflow; the product is
    // checked anyway so the bound holds whatever the constants become.
    let runs = count as u64 + 1;
    match runs.checked_mul(max_steps) {
        Some(total) if total <= MAX_SWEEP_STEPS => {}
        _ => {
            return Err(LockstepError::SweepTooLarge {
                mutants: count,
                max_steps,
                max: MAX_SWEEP_STEPS,
            })
        }
    }
    // Baseline: the healthy design must agree with the reference, or "killed"
    // would mean nothing.
    set(mutant, None)?;
    let claimed = reference.ext_claims() & mutant.ext_claims();
    match run_lockstep(&mut [&mut *reference, &mut *mutant], program, max_steps)? {
        Verdict::Diverged(d) => return Err(LockstepError::BaselineDiverged { step: d.step }),
        // `steps + 1`: the power-on row is compared too.  An empty claim passes.
        Verdict::Agree(run) => {
            run.require_ext_compared(claimed, run.steps + 1)?;
        }
    }
    let mut outcomes = Vec::new();
    for index in 0..count {
        // The label is the adapter's text and lands in reports: clean it.
        let label = crate::runner::sanitise(
            &mutant
                .mutation_label(index)
                .unwrap_or_else(|| format!("mutant {index}")),
        );
        set(mutant, Some(index))?;
        // The runner will reset() before running: the mutation must survive it.
        mutant.reset();
        if mutant.active_mutation() != Some(index) {
            return Err(LockstepError::MutationLostOnReset { index });
        }
        let verdict = run_lockstep(&mut [&mut *reference, &mut *mutant], program, max_steps)?;
        let first_divergence_step = match verdict {
            Verdict::Diverged(d) => Some(d.step),
            Verdict::Agree(_) => None,
        };
        outcomes.push(MutationOutcome {
            index,
            label,
            first_divergence_step,
        });
    }
    Ok(outcomes)
}

/// `set_mutation`, with the oracle's error turned into a [`LockstepError`].
fn set(mutant: &mut dyn GateMutable, index: Option<usize>) -> Result<(), LockstepError> {
    mutant
        .set_mutation(index)
        .map_err(|e| LockstepError::State {
            oracle: crate::runner::sanitise(mutant.name()),
            message: crate::runner::sanitise(&e.0),
        })
}
