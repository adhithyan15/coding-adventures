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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::boundary_cells;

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
