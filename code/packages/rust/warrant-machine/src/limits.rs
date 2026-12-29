//! # The budgets of one discharge (VER04y 9)
//!
//! Every budget is finite, so a hostile document ends in W0813 or W0819 and never in a hang.
//! The defaults are the ones the Ingot-4 rows run at.

use crate::diag::Diagnostic;
use coding_adventures_warrant_grammar::checker::MachineLimits;
use coding_adventures_warrant_grammar::parser::Profile;
use warrant_bitblast::BlastLimits;

/// Default solver conflicts per solve.
pub const DEFAULT_CONFLICTS: u64 = 10_000;
/// Default checker work.
pub const DEFAULT_CHECK_WORK: u64 = 1 << 27;
/// Default AND nodes of an unrolled refine miter.
pub const DEFAULT_REFINE_ANDS: usize = 8_192;
/// Default clock bound `K`.
pub const DEFAULT_STEPS: u32 = 4;
/// Default free bits of one `refine` obligation: state + `K` x input bits.
pub const DEFAULT_FREE_BITS: u64 = 512;
/// Its ceiling.
pub const MAX_FREE_BITS: u64 = 2_048;

/// The budgets of one discharge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DischargeLimits {
    /// The solver, checker and driver budgets.
    pub hw: hw_proof::Limits,
    /// The bit-blast budgets (also the input bits of one `step`).
    pub blast: BlastLimits,
    /// State + `K` x input bits of one `refine` obligation.
    pub max_free_bits: u64,
    /// The checker's limits: leaf bits of a state and of a port, and the largest `steps`.
    /// A `steps` above 4 needs `max_steps` here **and** `hw.max_refine_k` raised.
    pub machine: MachineLimits,
}

impl Default for DischargeLimits {
    fn default() -> Self {
        DischargeLimits {
            hw: hw_proof::Limits {
                max_conflicts: DEFAULT_CONFLICTS,
                max_check_work: DEFAULT_CHECK_WORK,
                max_refine_ands: DEFAULT_REFINE_ANDS,
                max_refine_k: DEFAULT_STEPS,
                ..hw_proof::Limits::ROUTE
            },
            blast: BlastLimits::default(),
            max_free_bits: DEFAULT_FREE_BITS,
            machine: MachineLimits::default(),
        }
    }
}

impl DischargeLimits {
    /// Refuse a budget above its ceiling, before any work.
    pub fn validate(&self) -> Result<(), Diagnostic> {
        self.hw
            .validate()
            .map_err(|e| Diagnostic::new("W0819", e.to_string()))?;
        self.blast
            .validate(Profile::Machine)
            .map_err(|e| Diagnostic::new("W0813", e.to_string()))?;
        if self.max_free_bits > MAX_FREE_BITS {
            return Err(Diagnostic::new(
                "W0813",
                format!(
                    "limit above its ceiling: {} free bits, over {MAX_FREE_BITS}",
                    self.max_free_bits
                ),
            ));
        }
        Ok(())
    }
}
