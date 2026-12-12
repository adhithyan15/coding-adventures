//! Optimizer traits and concrete implementations.
//!
//! An `Optimizer<IR>` transforms an IR value into a (hopefully smaller or
//! faster) equivalent IR value without changing the program's observable
//! semantics.
//!
//! ## Concrete optimizer
//!
//! ```text
//! CIROptimizer        — re-exported from jit-core
//!   Input:  Vec<CIRInstr>
//!   Output: Vec<CIRInstr>
//!   Passes: constant folding + dead-code elimination
//! ```
//!
//! (The former `IrProgramOptimizer` wrapper over compiler-ir was removed
//! in LANG106 phase 1; the trait stays generic over any IR.)
//!
//! ## The `Optimizer<IR>` trait
//!
//! The trait is generic over IR so that `CodegenPipeline<IR>` can hold
//! an `Option<Box<dyn Optimizer<IR>>>` without knowing the concrete type.
//!
//! ```rust
//! use codegen_core::optimizer::Optimizer;
//! use codegen_core::{CIRInstr, CIROptimizer};
//!
//! let instrs = vec![CIRInstr::new("ret_void", None::<&str>, vec![], "void")];
//! assert_eq!(CIROptimizer.optimize(instrs).len(), 1);
//! ```

// ── Optimizer trait ───────────────────────────────────────────────────────────

/// A pass that transforms `IR` → `IR` without changing observable semantics.
///
/// Implementors must be `Send + Sync` so they can be used inside
/// `Arc<dyn Optimizer<IR>>` in a multi-threaded compilation pipeline.
pub trait Optimizer<IR>: Send + Sync {
    /// Transform `ir` and return the optimized result.
    ///
    /// The input is taken by value because optimization often rewrites the
    /// entire IR rather than mutating it in place.  The output has the same
    /// type as the input.
    fn optimize(&self, ir: IR) -> IR;
}

// ── CIROptimizer is already in jit-core ──────────────────────────────────────
//
// We re-export it at the crate root (see lib.rs) so callers can write
// `use codegen_core::CIROptimizer` instead of `use jit_core::optimizer::CIROptimizer`.
//
// We also implement the Optimizer<Vec<CIRInstr>> trait for it here.

use jit_core::cir::CIRInstr;
use jit_core::optimizer::CIROptimizer;

/// `CIROptimizer` implements `Optimizer<Vec<CIRInstr>>` so it can be used
/// inside a `CodegenPipeline<Vec<CIRInstr>>`.
///
/// The implementation delegates to `CIROptimizer::run()`, which performs
/// constant folding and dead-code elimination.
///
/// ```rust
/// use codegen_core::optimizer::Optimizer;
/// use codegen_core::{CIRInstr, CIROptimizer};
///
/// let opt = CIROptimizer;
/// // Use ret_void — it has no destination so DCE never eliminates it.
/// let instrs = vec![CIRInstr::new("ret_void", None::<&str>, vec![], "void")];
/// let out = opt.optimize(instrs);
/// assert!(!out.is_empty());
/// ```
impl Optimizer<Vec<CIRInstr>> for CIROptimizer {
    fn optimize(&self, ir: Vec<CIRInstr>) -> Vec<CIRInstr> {
        self.run(ir)
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use jit_core::cir::CIROperand;

    // Test 1: CIROptimizer implements Optimizer<Vec<CIRInstr>>
    // Use ret_void so DCE doesn't eliminate it (void instructions are always "live").
    #[test]
    fn cir_optimizer_trait() {
        let opt = CIROptimizer;
        let instrs = vec![CIRInstr::new("ret_void", None::<&str>, vec![], "void")];
        let out: Vec<CIRInstr> = opt.optimize(instrs);
        assert!(!out.is_empty());
    }

    // Test 2: CIROptimizer is identity on non-reducible instructions
    #[test]
    fn cir_optimizer_passthrough() {
        let opt = CIROptimizer;
        let instrs = vec![
            CIRInstr::new("label", None::<&str>, vec![CIROperand::Var("loop".into())], "void"),
            CIRInstr::new("ret_void", None::<&str>, vec![], "void"),
        ];
        let out = opt.optimize(instrs);
        assert_eq!(out.len(), 2);
    }
}
