//! Test doubles: a fake VM and a fake backend.
//!
//! Both execute *through the oracle*, not through any engine. That makes
//! them the independence anchor of the gate: the real engines must agree
//! with the doubles, and the doubles agree with the contract by construction.
//! If a real engine and both doubles ever disagree, the engine is wrong; if
//! the two doubles disagree with each other, the oracle itself is broken —
//! and the gate reports that instead of silently passing.

use crate::{Op, Outcome, Width, eval};

/// A minimal interpreter for integer ops: it holds no frames, no heap, no
/// builtins — just the `(op, a, b, width)` call. Its only job is to prove
/// that the *harness* (corpus → adapter → diff) works even before any real
/// engine is wired in.
pub struct FakeVm;

impl crate::check::EngineAdapter for FakeVm {
    fn name(&self) -> &'static str {
        "fake-vm"
    }

    fn run_cell(&mut self, cell: &crate::corpus::Cell) -> Outcome {
        self.execute(cell.op, cell.a, cell.b, cell.width)
    }
}

impl FakeVm {
    pub fn execute(&self, op: Op, a: i64, b: i64, width: Width) -> Outcome {
        eval(op, a, b, width)
    }
}

/// A fake lowering backend: it "lowers" each op to a recorded trace of
/// pseudo-instructions and then interprets the trace through the oracle.
/// The trace is observable (backends must show their work), and the
/// interpreter is deliberately naive — constant-time it is not — because its
/// purpose is semantic agreement, not performance.
#[derive(Debug, Default)]
pub struct FakeBackend {
    /// Lowered trace: one entry per op executed, in order.
    pub trace: Vec<TracedOp>,
}

/// One lowered op, as the fake backend recorded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TracedOp {
    pub op: Op,
    pub width: Width,
    pub a: i64,
    pub b: i64,
}

impl FakeBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lower `op(a, b)` at `width`: record the trace entry, then interpret
    /// it through the oracle — exactly the two phases a real backend has
    /// (lower, then the target runs it), minus a real target.
    pub fn execute(&mut self, op: Op, a: i64, b: i64, width: Width) -> Outcome {
        self.trace.push(TracedOp { op, width, a, b });
        // Interpret the *recorded* entry, not the arguments: the trace is
        // what the target would see, so a lowering bug shows up here.
        // The entry was pushed two lines up; `expect` states the invariant
        // instead of hiding it behind an `unwrap`.
        let t = self.trace.last().copied().expect("trace entry just pushed");
        eval(t.op, t.a, t.b, t.width)
    }

    /// The backend lowered every op it was asked to — no silent drops.
    pub fn lowered_count(&self) -> usize {
        self.trace.len()
    }
}

impl crate::check::EngineAdapter for FakeBackend {
    fn name(&self) -> &'static str {
        "fake-backend"
    }

    fn run_cell(&mut self, cell: &crate::corpus::Cell) -> Outcome {
        self.execute(cell.op, cell.a, cell.b, cell.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::check_engine;
    use crate::corpus::{boundary_cells, full_corpus};

    /// The gate itself, inside the crate: both doubles run the FULL corpus
    /// through `check_engine`. Empty means the harness, the corpus, and the
    /// runner agree — before any real engine is ever wired in.
    #[test]
    fn adapters_name_themselves_for_mismatch_reports() {
        use crate::check::EngineAdapter;
        assert_eq!(FakeVm.name(), "fake-vm");
        assert_eq!(FakeBackend::new().name(), "fake-backend");
    }

    #[test]
    fn check_engine_accepts_both_doubles_on_the_full_corpus() {
        let cells = full_corpus();
        let mismatches = check_engine(&mut FakeVm, &cells);
        assert!(mismatches.is_empty(), "fake VM diverged: {mismatches:?}");
        let mut backend = FakeBackend::new();
        let mismatches = check_engine(&mut backend, &cells);
        assert!(mismatches.is_empty(), "fake backend diverged: {mismatches:?}");
        assert_eq!(backend.lowered_count(), cells.len());
    }

    /// The runner reports divergences exactly: a deliberately broken engine
    /// yields one mismatch per wrong cell, naming the engine and the cell.
    #[test]
    fn check_engine_reports_a_broken_engine_cell_by_cell() {
        struct OffByOne;
        impl crate::check::EngineAdapter for OffByOne {
            fn name(&self) -> &'static str {
                "off-by-one"
            }
            fn run_cell(&mut self, cell: &crate::corpus::Cell) -> Outcome {
                match eval(cell.op, cell.a, cell.b, cell.width) {
                    Outcome::Value(v) => Outcome::Value(v.wrapping_add(1)),
                    other => other,
                }
            }
        }
        let cells = boundary_cells();
        let mismatches = check_engine(&mut OffByOne, &cells);
        assert!(!mismatches.is_empty());
        assert!(mismatches.iter().all(|m| m.engine == "off-by-one"));
        assert!(mismatches.iter().all(|m| !m.cell.is_empty()));
        // Traps still agree — only value cells diverge.
        let value_cells = cells
            .iter()
            .filter(|c| matches!(eval(c.op, c.a, c.b, c.width), Outcome::Value(_)))
            .count();
        assert_eq!(mismatches.len(), value_cells);
    }

    #[test]
    fn doubles_agree_with_the_oracle_on_boundaries() {
        let vm = FakeVm;
        let mut backend = FakeBackend::new();
        for c in boundary_cells() {
            let expected = eval(c.op, c.a, c.b, c.width);
            assert_eq!(vm.execute(c.op, c.a, c.b, c.width), expected, "fake VM: {}", c.id());
            assert_eq!(
                backend.execute(c.op, c.a, c.b, c.width),
                expected,
                "fake backend: {}",
                c.id()
            );
        }
        assert_eq!(backend.lowered_count(), boundary_cells().len());
    }
}
