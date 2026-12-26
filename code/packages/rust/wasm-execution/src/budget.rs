//! # Step budgets: making "this program loops forever" a typed error
//!
//! WebAssembly has no halting guarantee. `(loop (br 0))` is a perfectly valid
//! function body, and an interpreter that runs it simply never returns. For a
//! test harness that is the worst possible failure: no message, no location,
//! only a CI job that eventually times out.
//!
//! A **step budget** bounds that. It is the LANG110 rule SM18 ("every run has a
//! step budget, passed in by the composition root; exceeding one is a typed
//! `Limit` outcome") applied to this engine.
//!
//! ## What a step is
//!
//! One step is **one instruction handed to a handler by the dispatch loop**,
//! including structural ones such as `block`, `loop` and `end`. Instructions
//! the program jumps over are not counted, because they are not dispatched.
//!
//! ```text
//!   (func                     ;; steps, budget 3
//!     i32.const 1             ;;   1
//!     drop                    ;;   2
//!   )                         ;;   3   (the body's closing `end`)
//! ```
//!
//! A budget of `N` allows exactly `N` steps: the function above succeeds with
//! `Limited(3)` and fails with `Limited(2)`.
//!
//! A step is not a unit of time. One instruction can do a lot of work:
//! `memory.fill`, `memory.copy`, `table.fill` and `array.new` touch as many
//! elements as their operands ask for. That work is bounded, because the
//! memory size, the table size or the engine's array-length cap limits it, so
//! it can make a run slow but cannot make it hang.
//!
//! ## What a budget covers
//!
//! One budget covers one top-level
//! [`call_function`](crate::WasmExecutionEngine::call_function), including all
//! of its nested `call`s and tail calls; the next top-level call starts with a
//! full budget again. A host function that itself starts a *second* engine
//! (cross-module linking) runs that engine under the second engine's own
//! budget, so an embedder that wants a bound there must set one there too.
//!
//! Exhaustion is not a WebAssembly trap and not a WebAssembly exception: no
//! `try_table` clause, not even `catch_all`, can catch it.
//!
//! The default is [`StepBudget::Unlimited`], so existing embedders see no
//! change in behaviour.

/// How many instructions one top-level call may dispatch.
///
/// ```rust
/// use wasm_execution::StepBudget;
/// assert_eq!(StepBudget::default(), StepBudget::Unlimited);
/// let generous = StepBudget::Limited(50_000_000);
/// assert_ne!(generous, StepBudget::Unlimited);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StepBudget {
    /// No bound (the behaviour before budgets existed).
    #[default]
    Unlimited,
    /// At most this many instructions. `Limited(0)` refuses the first one.
    Limited(u64),
}

/// A resource limit that ended execution.
///
/// Carried by [`TrapError::limit`](crate::TrapError) so a caller can tell "the
/// program trapped" from "we stopped waiting for it" without reading message
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// The [`StepBudget`] ran out.
    StepBudget {
        /// The budget that was exhausted.
        budget: u64,
    },
}

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Limit::StepBudget { budget } => {
                write!(f, "step budget of {budget} instructions exhausted")
            }
        }
    }
}

/// The running count for one top-level call.
///
/// Lives in the execution context (never in a global), so two calls, on the
/// same thread or on different ones, can never spend each other's budget.
#[derive(Debug, Clone)]
pub(crate) struct StepMeter {
    /// Steps still allowed; `None` means unlimited.
    remaining: Option<u64>,
    /// The budget we started with, for the error report.
    budget: u64,
    /// Set once a step has been refused (here, or by a callee whose error is
    /// propagating through this context).
    exhausted: Option<Limit>,
}

impl StepMeter {
    pub(crate) fn new(budget: StepBudget) -> Self {
        let (remaining, budget) = match budget {
            StepBudget::Unlimited => (None, 0),
            StepBudget::Limited(n) => (Some(n), n),
        };
        StepMeter {
            remaining,
            budget,
            exhausted: None,
        }
    }

    /// Pay for one instruction. `false` means the budget is spent and the
    /// instruction must not run.
    #[inline]
    pub(crate) fn charge(&mut self) -> bool {
        match &mut self.remaining {
            None => true,
            Some(0) => {
                self.exhausted = Some(Limit::StepBudget {
                    budget: self.budget,
                });
                false
            }
            Some(left) => {
                *left -= 1;
                true
            }
        }
    }

    /// Remember a limit reported by a host function, so it survives the trip
    /// through the string-only `VMError`.
    pub(crate) fn record(&mut self, limit: Option<Limit>) {
        if limit.is_some() {
            self.exhausted = limit;
        }
    }

    /// The limit that ended this call, if one did.
    pub(crate) fn exhausted(&self) -> Option<Limit> {
        self.exhausted
    }
}
