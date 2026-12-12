//! # A reference model of the cycle semantics (spec 1.5)
//!
//! This is the *definition* turned into code, written for clarity rather
//! than speed. It exists so that the semantics in the spec are executable
//! and tested, and so that other consumers (a simulator, an AIG importer, a
//! Verilog writer) have something to be compared against.
//!
//! ## The model in four lines
//!
//! * State `Q` has one bit per flop. An input valuation `u` gives a bit to
//!   every input id except the clock.
//! * The **effective state** of a flop follows its asynchronous pins:
//!
//!   | R | S | `q_eff` |
//!   |---|---|---------|
//!   | 1 | 0 | 0       |
//!   | 1 | 1 | 0       |
//!   | 0 | 1 | 1       |
//!   | 0 | 0 | `Q[k]`  |
//!
//!   Reset beats set; either beats the stored value.
//! * Outputs are `val` of the output ids, with flop ids carrying `q_eff`.
//! * One clock cycle: (1) async update `Q := q_eff`; (2) at the rising edge
//!   every flop samples `Q'[k] = 0` if R, else `1` if S, else `val(D_k)`, all
//!   evaluated with the state from step 1 and the same `u`; (3) `Q := Q'`.
//!
//! ## Why two passes are enough
//!
//! `R` and `S` are state-independent (spec 1.4): they depend on `u` alone.
//! So one forward pass with the flops *assumed* 0 already gives the right
//! `R` and `S`; from them we get `q_eff`; a second pass with the flops set to
//! `q_eff` gives every other value. No iteration, no fixed point.
//!
//! The format defines **no power-up state**. [`Machine::new`] starts every
//! flop at 0 as a convention of this model only; do not rely on it in a
//! proof.

use std::fmt;

use crate::error::HnlfError;
use crate::model::FlatNetlist;

/// A caller handed [`Machine`] a vector of the wrong length.
///
/// ## Why this is an error and not a padding rule
///
/// The model is *evidence*: it votes in lock-step comparisons against
/// simulators. If it quietly read a missing input bit as 0, or dropped an
/// extra one, a caller's wiring mistake could produce a false "agree". So
/// the model fails closed: the lengths must match exactly, and the check
/// happens before any state is touched. The message carries numbers only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineError {
    /// The state vector length is not the flop count `F`.
    StateLength { expected: usize, got: usize },
    /// The input vector length is not `IB`, the total input bits.
    InputLength { expected: usize, got: usize },
}

impl fmt::Display for MachineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MachineError::StateLength { expected, got } => {
                write!(f, "state vector has {got} bits, expected {expected}")
            }
            MachineError::InputLength { expected, got } => {
                write!(f, "input vector has {got} bits, expected {expected}")
            }
        }
    }
}

impl std::error::Error for MachineError {}

/// A validated netlist plus its state vector.
pub struct Machine<'a> {
    net: &'a FlatNetlist,
    q: Vec<bool>,
}

impl<'a> Machine<'a> {
    /// Check `net` at the hard ceilings and start every flop at 0.
    pub fn new(net: &'a FlatNetlist) -> Result<Self, HnlfError> {
        net.validate()?;
        Ok(Machine {
            net,
            q: vec![false; net.flops.len()],
        })
    }

    /// The stored state `Q`, one bit per flop.
    pub fn state(&self) -> &[bool] {
        &self.q
    }

    /// Overwrite the stored state. `q.len()` must equal the flop count `F`
    /// exactly (an empty `q` is right when `F = 0`); otherwise
    /// [`MachineError::StateLength`] is returned and the state is unchanged.
    pub fn set_state(&mut self, q: &[bool]) -> Result<(), MachineError> {
        if q.len() != self.q.len() {
            return Err(MachineError::StateLength {
                expected: self.q.len(),
                got: q.len(),
            });
        }
        self.q.copy_from_slice(q);
        Ok(())
    }

    /// Refuse an input vector whose length is not exactly `IB`.
    ///
    /// ## The input vector
    ///
    /// `u[i]` is the bit with id `2 + i`, so the vector lists every input
    /// bit in id order, port after port, LSB first. Its length must equal
    /// `IB` ([`FlatNetlist::input_bits`]) exactly. The clock is an input id
    /// like any other, so its entry must be present; its value is ignored.
    /// With `IB = 0` the only valid vector is the empty one.
    fn check_inputs(&self, u: &[bool]) -> Result<(), MachineError> {
        let expected = self.net.input_bits() as usize;
        if u.len() == expected {
            Ok(())
        } else {
            Err(MachineError::InputLength {
                expected,
                got: u.len(),
            })
        }
    }

    /// The value of every id (rules 1-5), given `u`: one bit per input id in
    /// id order (`u[i]` is the bit with id `2 + i`; the clock's entry is
    /// ignored). The caller has already checked `u.len() == IB`, so every
    /// index below is in range.
    ///
    /// Returns `(values, q_eff)`.
    fn values(&self, u: &[bool]) -> (Vec<bool>, Vec<bool>) {
        let net = self.net;
        let q0 = net.first_flop_id() as usize;
        let c0 = net.first_cell_id() as usize;
        let clock = net.clock_id().map(|c| c as usize);
        let mut val = vec![false; net.id_count() as usize];
        val[1] = true;
        for (i, slot) in val.iter_mut().enumerate().take(q0).skip(2) {
            *slot = Some(i) != clock && u[i - 2];
        }
        // Pass 1: flops provisionally 0; only R and S (state-independent)
        // are read from this pass.
        self.eval_cells(&mut val, c0);
        let q_eff: Vec<bool> = net
            .flops
            .iter()
            .enumerate()
            .map(|(k, fl)| {
                let r = fl.r.is_some_and(|id| val[id as usize]);
                let s = fl.s.is_some_and(|id| val[id as usize]);
                if r {
                    false
                } else if s {
                    true
                } else {
                    self.q[k]
                }
            })
            .collect();
        // Pass 2: flops carry q_eff; every id now has its final value.
        val[q0..c0].copy_from_slice(&q_eff);
        self.eval_cells(&mut val, c0);
        (val, q_eff)
    }

    fn eval_cells(&self, val: &mut [bool], c0: usize) {
        let mut ins = [false; 4];
        for (j, cell) in self.net.cells.iter().enumerate() {
            for (slot, &id) in ins.iter_mut().zip(&cell.ins) {
                *slot = val[id as usize];
            }
            // `validate` fixed every cell's arity, so `eval` is always `Some`;
            // the fail-closed `false` is unreachable, and never a panic.
            val[c0 + j] = cell.kind.eval(&ins[..cell.ins.len()]).unwrap_or(false);
        }
    }

    /// The output bits (all ports, in order, LSB first) under the current
    /// state and `u`, with asynchronous reset/set applied (`q_eff`).
    /// `u.len()` must equal `IB` (see [`Machine::set_state`] for the failure
    /// shape; here it is [`MachineError::InputLength`]).
    pub fn outputs(&self, u: &[bool]) -> Result<Vec<bool>, MachineError> {
        self.check_inputs(u)?;
        let (val, _) = self.values(u);
        Ok(self
            .net
            .outputs
            .iter()
            .flat_map(|p| p.bits.iter().map(|&id| val[id as usize]))
            .collect())
    }

    /// One clock cycle: asynchronous update, then the rising edge. Returns
    /// the outputs observed after the asynchronous update (before the edge).
    /// `u.len()` must equal `IB`; the length is checked before anything is
    /// touched, so a refused `step` leaves the state unchanged.
    pub fn step(&mut self, u: &[bool]) -> Result<Vec<bool>, MachineError> {
        self.check_inputs(u)?;
        let (val, q_eff) = self.values(u);
        let outs: Vec<bool> = self
            .net
            .outputs
            .iter()
            .flat_map(|p| p.bits.iter().map(|&id| val[id as usize]))
            .collect();
        // Step 2 uses `val` computed with q_eff, the same `u`.
        let next: Vec<bool> = self
            .net
            .flops
            .iter()
            .map(|fl| {
                let r = fl.r.is_some_and(|id| val[id as usize]);
                let s = fl.s.is_some_and(|id| val[id as usize]);
                if r {
                    false
                } else if s {
                    true
                } else {
                    val[fl.d as usize]
                }
            })
            .collect();
        debug_assert_eq!(q_eff.len(), next.len());
        self.q = next;
        Ok(outs)
    }
}
