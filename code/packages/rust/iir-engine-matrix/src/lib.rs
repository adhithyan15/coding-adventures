//! Cross-engine IIR execution agreement matrix (`#24431`).
//!
//! Every case is one [`IIRModule`] executed by the oracle
//! ([`oracle::run`], `vm-core` in-process) and by each registered driver
//! (see [`driver`]). The test in `tests/` asserts every driver agrees with
//! the live oracle outcome on every case — a divergence fails loudly with
//! the case, the oracle outcome, and the driver outcome.
//!
//! The oracle is always executed live: no hardcoded expectations that can
//! drift from `vm-core`. Known divergences, when they exist, are pinned to
//! their issue numbers in the test's ratchet table (same culture as
//! `nib_conformance`'s `defects.rs`).

use interpreter_ir::module::IIRModule;

pub mod cases;
pub mod driver;
pub mod oracle;

/// One executable agreement cell: a name and its IIR program.
pub struct Case {
    /// Stable name, used in failure messages and the ratchet table.
    pub name: String,
    /// The program every engine executes.
    pub module: IIRModule,
}

/// What one engine observed running a case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Returned a value (exit code / `Value::Int`).
    Value(i64),
    /// Raised a language trap (`Trap.Kind` from `vm-core`, trap sequence
    /// on a native engine).
    Trap(String),
    /// Died without a value or a trap (signal, timeout, refusal to emit).
    Crashed(String),
}

impl Outcome {
    /// Agreement is class equality, and value equality for values.
    pub fn agrees(&self, other: &Outcome) -> bool {
        match (self, other) {
            (Outcome::Value(a), Outcome::Value(b)) => a == b,
            (Outcome::Trap(a), Outcome::Trap(b)) => a == b,
            (Outcome::Crashed(a), Outcome::Crashed(b)) => a == b,
            _ => false,
        }
    }
}
