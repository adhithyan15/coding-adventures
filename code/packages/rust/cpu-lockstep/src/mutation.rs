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
//!   mutation_sweep(reference, mutant, program, bound)
//!        for each i: switch it on, run lock step against the healthy reference,
//!        record the first divergence step (killed) or none (survived)
//! ```
//!
//! The Ingot-4 netlist adapter (issue #20797) will implement [`GateMutable`] by
//! forcing a gate output to a constant or inverting it (a stuck-at / flip
//! fault).  Survivors are not automatically bugs: a fault on logic the program
//! never exercises, or an equivalent mutant, survives.  The sweep reports them;
//! the caller decides.  This crate's own tests drive the interface with a
//! deliberately faulty mock oracle.

use crate::oracle::{Oracle, OracleError};
use crate::runner::{run_lockstep, LockstepError, Verdict};

/// An oracle that can have exactly one injected fault at a time.
pub trait GateMutable: Oracle {
    /// Number of distinct single-fault mutants.
    fn mutation_count(&self) -> usize;
    /// Human-readable label of mutant `index`, `None` if out of range.
    fn mutation_label(&self, index: usize) -> Option<String>;
    /// Activate mutant `index`, or restore the healthy design with `None`.
    /// An out-of-range index is an error, never a panic.
    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError>;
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
/// The healthy design is restored before returning, also on error.  The
/// number of mutants is the oracle's own and each run is bounded by
/// `max_steps`, so total work is `mutation_count * max_steps`.
pub fn mutation_sweep<M: GateMutable>(
    reference: &mut dyn Oracle,
    mutant: &mut M,
    program: &[u8],
    max_steps: u64,
) -> Result<Vec<MutationOutcome>, LockstepError> {
    let result = sweep_inner(reference, mutant, program, max_steps);
    // Always leave the design healthy; the first error wins.
    let restored = mutant.set_mutation(None);
    let outcomes = result?;
    restored.map_err(|e| LockstepError::State {
        oracle: mutant.name().to_string(),
        message: crate::runner::sanitise(&e.0),
    })?;
    Ok(outcomes)
}

fn sweep_inner<M: GateMutable>(
    reference: &mut dyn Oracle,
    mutant: &mut M,
    program: &[u8],
    max_steps: u64,
) -> Result<Vec<MutationOutcome>, LockstepError> {
    let mut outcomes = Vec::new();
    for index in 0..mutant.mutation_count() {
        let label = mutant
            .mutation_label(index)
            .unwrap_or_else(|| format!("mutant {index}"));
        mutant
            .set_mutation(Some(index))
            .map_err(|e| LockstepError::State {
                oracle: mutant.name().to_string(),
                message: crate::runner::sanitise(&e.0),
            })?;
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
