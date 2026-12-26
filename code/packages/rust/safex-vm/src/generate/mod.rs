//! # Input generation: working out texts, not only checking them
//!
//! The core holds a pattern as a tree (the IR) and as a finite program, so it
//! can produce *inputs* from either:
//!
//! | Module | Produces | Built from |
//! |---|---|---|
//! | [`examples`](Generator::examples) | texts the pattern accepts, one for each branch, loop count and set edge | the tree |
//! | [`near_misses`](Generator::near_misses) | texts one edit from an example that the pattern rejects | the tree and the VM |
//! | [`compare`] | shortest texts on which two patterns differ | the product of two programs |
//! | [`worst_case`](Generator::worst_case) | a text that keeps the VM busy | a search guided by the meter |
//!
//! ## What these are for, and what they are not
//!
//! They describe **what a pattern does**. They are built from the same program
//! the VM runs, so they cannot show that the engine is wrong: a lowering bug
//! would be shared. Testing the engine needs inputs made from the tree by
//! code that shares nothing with it (`tests/support/structured.rs`).
//!
//! ## Nothing is taken on trust, and nothing runs without a limit
//!
//! A candidate text is reported as an example only after the VM accepts it,
//! and as a near miss only after the VM rejects it. A disagreement is run
//! through both patterns before it is reported. Each call has its own budgets
//! ([`GenerationLimits`]); running out is a typed [`GenerateError`], never a
//! quietly shorter answer. The one bound that is part of an *answer* is the
//! length [`compare`] searched, and it is reported with the answer.
//!
//! No randomness lives here. A caller that wants varied examples passes a
//! [`Rng`]; the same generator gives the same texts.

mod alphabet;
mod compare;
mod derive;
mod near;
#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
mod worst;

pub use compare::{compare, Comparison, Coverage};
pub use derive::{Example, Examples, Target, Variant};
pub use near::{Edit, NearMiss, NearMisses};
pub use worst::{Work, WorstCase};

use crate::checked::CheckedPattern;
use crate::error::{CompileError, MatchError};
use crate::ir::Pattern;
use crate::limits::Limits;
use std::fmt;

/// The source of a caller's choices: a number in `0..n` for `n >= 1`.
///
/// A generator asks for nothing else, so a seeded PRNG, a fuzzer's bytes or a
/// constant all serve. An answer outside the range is reduced into it.
pub trait Rng {
    /// A number below `n`.
    fn below(&mut self, n: u64) -> u64;
}

/// Ask `rng` for a number below `n`; `0` when there is nothing to choose.
pub(crate) fn pick(rng: &mut dyn Rng, n: u64) -> u64 {
    if n <= 1 {
        0
    } else {
        rng.below(n) % n
    }
}

/// Finite ceilings for one generation call.
///
/// Raising a size limit (`max_candidates`, `max_results`, `max_text_bytes`,
/// `max_work`, `max_states`, `max_state_bytes`) can turn a typed error into an
/// allocation abort: see [`crate::Limits`]. With `max_work` unlimited,
/// `worst_case` peaked at about 8 times the length of the text (measured).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerationLimits {
    /// Candidate texts built and tried.
    pub max_candidates: usize,
    /// Texts returned. Reaching it sets `truncated`; it is not an error.
    pub max_results: usize,
    /// Bytes in one generated text (also never more than the pattern's
    /// `max_input_bytes`).
    pub max_text_bytes: usize,
    /// Tree nodes visited while writing derivations, and elementary work in
    /// [`compare`].
    pub max_work: u64,
    /// VM steps spent judging candidates, over the whole call.
    pub max_vm_steps: u64,
    /// States of the product [`compare`] keeps.
    pub max_states: usize,
    /// Bytes [`compare`] keeps for those states.
    pub max_state_bytes: u64,
    /// The longest text [`compare`] looks at.
    pub max_length: usize,
    /// Extra random derivations of [`Generator::examples`].
    pub random_examples: usize,
}

impl Default for GenerationLimits {
    fn default() -> Self {
        Self {
            max_candidates: 20_000,
            max_results: 1_000,
            max_text_bytes: 4_096,
            max_work: 20_000_000,
            max_vm_steps: 500_000_000,
            max_states: 200_000,
            max_state_bytes: 67_108_864,
            max_length: 256,
            random_examples: 0,
        }
    }
}

/// The budget of a generation call that ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenerateResource {
    /// `max_candidates`.
    Candidates,
    /// `max_work`.
    Work,
    /// `max_vm_steps`.
    VmSteps,
    /// `max_states`.
    States,
    /// `max_state_bytes`.
    StateBytes,
}

/// Why a generation call stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenerateError {
    /// A generation budget ran out.
    Budget {
        /// Which one.
        resource: GenerateResource,
        /// Its configured value.
        limit: u64,
        /// For [`compare`] only: every text of at most this many characters
        /// had been decided, with no difference found.
        decided_length: Option<usize>,
    },
    /// A run of the VM stopped on one of the pattern's own budgets.
    Match(MatchError),
    /// The allocator refused.
    AllocationFailed,
    /// `SFX-INT-001`: a result failed its own confirmation. A bug here.
    Invariant,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget {
                resource, limit, ..
            } => write!(f, "generation {resource:?} budget exceeded ({limit})"),
            Self::Match(e) => write!(f, "{e}"),
            Self::AllocationFailed => f.write_str("could not reserve generation memory"),
            Self::Invariant => f.write_str("SFX-INT-001: a generated result failed its check"),
        }
    }
}

impl std::error::Error for GenerateError {}

impl From<MatchError> for GenerateError {
    fn from(e: MatchError) -> Self {
        Self::Match(e)
    }
}

/// What one call has spent.
pub(crate) struct Meter {
    limits: GenerationLimits,
    work: u64,
    /// A work charge has been refused: every later one is, a charge of
    /// nothing included.
    spent: bool,
    candidates: usize,
    vm_steps: u64,
    /// Bytes read looking for line breaks, so that a test can count them.
    #[cfg(test)]
    pub(crate) scanned: u64,
}

impl Meter {
    pub(crate) fn new(limits: GenerationLimits) -> Self {
        Self {
            limits,
            work: 0,
            spent: false,
            candidates: 0,
            vm_steps: 0,
            #[cfg(test)]
            scanned: 0,
        }
    }

    pub(crate) fn exceeded(resource: GenerateResource, limit: u64) -> GenerateError {
        GenerateError::Budget {
            resource,
            limit,
            decided_length: None,
        }
    }

    /// Charge `units` of work **before** doing it.
    pub(crate) fn work(&mut self, units: u64) -> Result<(), GenerateError> {
        // A sum past `u64::MAX` is past every limit: the count stays at the
        // top and the charge is refused.
        let (work, over) = self.work.overflowing_add(units);
        self.work = if over { u64::MAX } else { work };
        self.spent |= over || work > self.limits.max_work;
        if self.spent {
            return Err(Self::exceeded(GenerateResource::Work, self.limits.max_work));
        }
        Ok(())
    }

    /// Ask the VM, within what is left of the call's step budget.
    pub(crate) fn judge(
        &mut self,
        checked: &CheckedPattern,
        text: &str,
    ) -> Result<bool, GenerateError> {
        let pattern_steps = checked.limits().max_match_steps;
        self.run(pattern_steps, |left| {
            let (answer, usage) = checked.is_match_within(text, left)?;
            Ok((answer, usage.steps))
        })
    }

    /// One candidate: run the VM, held to what is left of the call's steps.
    /// `of_the_pattern` is the pattern's own step budget for this operation.
    pub(crate) fn run<T>(
        &mut self,
        of_the_pattern: u64,
        run: impl FnOnce(u64) -> Result<(T, u64), MatchError>,
    ) -> Result<T, GenerateError> {
        self.candidates += 1;
        if self.candidates > self.limits.max_candidates {
            return Err(Self::exceeded(
                GenerateResource::Candidates,
                self.limits.max_candidates as u64,
            ));
        }
        let left = self.limits.max_vm_steps.saturating_sub(self.vm_steps);
        match run(left) {
            Ok((out, steps)) => {
                // No more than `left`, which the run was held to.
                self.vm_steps = self.vm_steps.saturating_add(steps);
                Ok(out)
            }
            // The smaller of the two budgets is the one that ran out.
            Err(MatchError::LimitExceeded {
                resource:
                    crate::error::MatchResource::MatchSteps
                    | crate::error::MatchResource::IterationSteps,
                ..
            }) if left < of_the_pattern => Err(Self::exceeded(
                GenerateResource::VmSteps,
                self.limits.max_vm_steps,
            )),
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn limits(&self) -> &GenerationLimits {
        &self.limits
    }
}

/// A pattern together with its tree, ready to produce inputs.
///
/// ```
/// use safex_vm::generate::{GenerationLimits, Generator, Rng};
/// use safex_vm::{Extent, Ir, Limits};
///
/// struct Zero;
/// impl Rng for Zero {
///     fn below(&mut self, _: u64) -> u64 {
///         0
///     }
/// }
///
/// // whole text: "#", then "a" or "bc"
/// let mut ir = Ir::new();
/// let hash = ir.literal("#");
/// let a = ir.literal("a");
/// let bc = ir.literal("bc");
/// let either = ir.choice(&[a, bc]);
/// let root = ir.seq(&[hash, either]);
/// let pattern = ir.finish(root, Extent::WholeText);
///
/// let generator =
///     Generator::new(&pattern, Limits::default(), GenerationLimits::default()).unwrap();
/// let examples = generator.examples(&mut Zero).unwrap();
/// let texts: Vec<&str> = examples.examples.iter().map(|e| e.text.as_str()).collect();
/// assert_eq!(texts, ["#a", "#bc"]);
///
/// let misses = generator.near_misses(&examples).unwrap();
/// assert!(misses.misses.iter().any(|m| m.text == "a"));
/// ```
#[derive(Debug)]
pub struct Generator {
    pattern: Pattern,
    checked: CheckedPattern,
    budget: GenerationLimits,
}

impl Generator {
    /// Check `pattern` under `limits` and keep it with its tree.
    ///
    /// # Errors
    ///
    /// Whatever [`CheckedPattern::compile`] refuses.
    pub fn new(
        pattern: &Pattern,
        limits: Limits,
        budget: GenerationLimits,
    ) -> Result<Self, CompileError> {
        let checked = CheckedPattern::compile(pattern, limits)?;
        Ok(Self {
            pattern: pattern.clone(),
            checked,
            budget,
        })
    }

    /// The compiled pattern the results are judged by.
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }

    /// The longest text this generator writes, in bytes.
    fn text_cap(&self) -> usize {
        self.budget
            .max_text_bytes
            .min(self.checked.limits().max_input_bytes)
    }
}
