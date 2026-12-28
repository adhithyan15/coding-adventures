//! # What a discharge can say when it does not succeed (VER04y 7.5)
//!
//! A diagnostic is a code and a detail. There is no "warning": every one of them means that
//! no row and no receipt comes out (fail closed).
//!
//! | code | meaning |
//! |---|---|
//! | W0812 | a model is outside what can be bit-blasted (passed through from the blaster) |
//! | W0813 | a bit-blast budget (AND gates, nodes, depth, input bits) |
//! | W0818 | refuted: a SAT result replayed and confirmed by the evaluator |
//! | W0819 | no verdict: the solver, the checker or the driver ran out of its budget |
//! | W0820 | a vacuous claim, or a control that did not fire |
//! | W0821 | the certificate was rejected, the evaluator disagrees with the lowering, or the engine could not run |
//!
//! Codes from the parser and the checker (for example W0815, W0816, W0817) pass through as
//! they are.

use std::fmt;

/// The clock-count complaint of W0820 (VER04y 7.4 item 2).
pub const UNREACHABLE_CLOCK: &str = "unreachable clock count";
/// The control complaint of W0820 (VER04y 7.4).
pub const UNREACHABLE_CONJUNCT: &str = "control did not fire: unreachable conjunct";
/// The W0821 detail for a SAT model the evaluator does not confirm (VER04y 7.3).
pub const DISAGREES: &str = "lowering disagrees with evaluator";
/// The note under every W0818 (VER04y 7.3, VER18 12.3).
pub const SPURIOUS_NOTE: &str = "the failing state need not be reachable; strengthen `inv`";

/// A refusal: a code and what happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// `W0818` and friends; `receipt` for a receipt that does not match; `usage` for the
    /// command line.
    pub code: String,
    /// The sentence after the code.
    pub detail: String,
}

impl Diagnostic {
    /// A diagnostic with code `code`.
    pub fn new(code: &str, detail: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code: code.to_string(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for Diagnostic {}
