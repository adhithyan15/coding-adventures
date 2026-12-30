//! The differential runner: one corpus, any engine, diffed outcomes.
//!
//! An engine joins the gate by implementing [`EngineAdapter`]: map one
//! corpus cell to an [`Outcome`](crate::Outcome). [`check_engine`] runs the
//! full corpus and returns every mismatch. An empty result means the engine
//! agrees with the contract on 300k+ cells; a non-empty result names the
//! exact cells, so a new divergence arrives as a filed, reproducible bug —
//! never as a quiet drift.

use crate::{Outcome, corpus::Cell, eval};

/// An engine under test: real (`vm-core`, `jit`, each `iir-to-*` backend)
/// or a test double ([`FakeVm`](crate::fake::FakeVm),
/// [`FakeBackend`](crate::fake::FakeBackend)).
pub trait EngineAdapter {
    /// Stable engine name for mismatch reports, e.g. `"vm-core"`.
    fn name(&self) -> &'static str;
    /// Run one corpus cell and map the engine-native result to an outcome.
    /// Engines whose error taxonomy is richer than the oracle's must map
    /// *down* losslessly: any trap that is not identifiably overflow or
    /// div-zero is a mismatch (reported, never coerced to fit).
    fn run_cell(&mut self, cell: &Cell) -> Outcome;
}

/// One cell where the engine disagreed with the oracle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub engine: &'static str,
    pub cell: String,
    pub expected: Outcome,
    pub got: Outcome,
}

/// Run `cells` through `engine`, diffing each outcome against the oracle.
/// Returns every mismatch; empty means full agreement.
pub fn check_engine<A: EngineAdapter>(engine: &mut A, cells: &[Cell]) -> Vec<Mismatch> {
    let mut out = Vec::new();
    for cell in cells {
        let expected = eval(cell.op, cell.a, cell.b, cell.width);
        let got = engine.run_cell(cell);
        if got != expected {
            out.push(Mismatch {
                engine: engine.name(),
                cell: cell.id(),
                expected,
                got,
            });
        }
    }
    out
}
