//! # Bit-blasting the step into an AIG
//!
//! The same [`Isa::step`] that [`concrete`](crate::concrete) runs on numbers is run here in
//! `hw_proof::Symbolic`: every value is a vector of AIG edges, and the result is a
//! combinational circuit from the state, `byte0`, `byte1` and `test` to the next state and
//! `consumed`. That circuit is what the whole-CPU miter XORs against the netlist (VER18
//! section 5.6); this module builds it stand-alone so that its size can be reported and so
//! that the two forms can be compared by simulation.
//!
//! ```text
//!   inputs (one AIG input per bit, LSB first, in this order):
//!       pc[W] acc[4] cy r0[4]..r15[4] stack0[W] stack1[W] stack2[W] sp[2] halted   byte0[8] byte1[8] test
//!   outputs (same order for the next state), then consumed[2]
//! ```
//!
//! [`StepAig::simulate`] evaluates the graph on 64 input patterns at once, so the very same
//! 64-lane batch that `Concrete` evaluates can be fed to the AIG and the two outputs compared
//! bit for bit.

use crate::concrete::Batch;
use crate::defect::Defect;
use crate::error::IsaError;
use crate::state::{field_widths, State, FIELD_COUNT};
use crate::step::{output_widths, Isa};
use bit_blaster::aig::{edge_value, Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use hw_proof::Symbolic;

/// The default AND budget for [`bit_blast`]: far above the step's size, low enough that a
/// mistake cannot exhaust memory.
pub const DEFAULT_MAX_ANDS: usize = 1 << 20;

/// The AIG of one step.
#[derive(Debug)]
pub struct StepAig {
    /// The graph.
    pub aig: Aig,
    /// The PC width it was built at.
    pub width: usize,
    /// The output edges, flattened in the order of the module documentation.
    pub outputs: Vec<Edge>,
    /// How many bits each output field has, in order (the 25 state fields, then `consumed`).
    pub output_widths: Vec<usize>,
}

impl StepAig {
    /// AND nodes in the graph.
    pub fn ands(&self) -> usize {
        self.aig.num_ands()
    }

    /// Inputs of the graph (one per bit): `FIELD bits + 8 + 8 + 1`.
    pub fn inputs(&self) -> usize {
        self.aig.num_inputs()
    }

    /// AND nodes that some output actually depends on (the rest are dead).
    pub fn live_ands(&self) -> usize {
        let n = self.aig.num_nodes();
        let mut live = vec![false; n];
        for e in &self.outputs {
            live[e.node()] = true;
        }
        for i in (0..n).rev() {
            if live[i] {
                if let Node::And(a, b) = self.aig.node(i) {
                    live[a.node()] = true;
                    live[b.node()] = true;
                }
            }
        }
        (0..n)
            .filter(|&i| live[i] && matches!(self.aig.node(i), Node::And(..)))
            .count()
    }

    /// Evaluate on 64 patterns: `inputs` holds one word per input bit; the result holds one
    /// word per output bit, in output order.
    pub fn simulate(&self, inputs: &[u64]) -> Vec<u64> {
        let values = self.aig.simulate(inputs);
        self.outputs
            .iter()
            .map(|&e| edge_value(&values, e))
            .collect()
    }
}

/// The input words of a [`Batch`], in the AIG's input order.
pub fn flatten_batch(b: &Batch) -> Vec<u64> {
    let mut out = Vec::new();
    for f in b.state.fields() {
        out.extend(f.iter().copied());
    }
    out.extend(b.byte0.iter().copied());
    out.extend(b.byte1.iter().copied());
    out.extend(b.test.iter().copied());
    out
}

/// The output words of a concrete step, in the AIG's output order (the next state, then
/// `consumed`).
pub fn flatten_outputs(next: &State<hw_proof::Lanes>, consumed: &hw_proof::Lanes) -> Vec<u64> {
    let mut out = Vec::new();
    for f in next.fields() {
        out.extend(f.iter().copied());
    }
    out.extend(consumed.iter().copied());
    out
}

/// Build the AIG of [`Isa::step`] at PC width `w`, optionally with one rule broken.
pub fn bit_blast(w: usize, max_ands: usize, defect: Option<Defect>) -> Result<StepAig, IsaError> {
    let isa = Isa::new(w)?;
    let mut aig = Aig::new();
    let fields: Vec<BitVec> = field_widths(w)
        .iter()
        .map(|&n| BitVec::input(&mut aig, n))
        .collect();
    debug_assert_eq!(fields.len(), FIELD_COUNT);
    let state = State::from_fields(fields)?;
    let byte0 = BitVec::input(&mut aig, 8);
    let byte1 = BitVec::input(&mut aig, 8);
    let test = BitVec::input(&mut aig, 1);
    let mut d = Symbolic::new(aig, max_ands);
    let r = isa.step_with(&mut d, &state, &byte0, &byte1, &test, defect)?;
    let mut outputs: Vec<Edge> = Vec::new();
    for f in r.next.fields() {
        outputs.extend(f.bits.iter().copied());
    }
    outputs.extend(r.consumed.bits.iter().copied());
    Ok(StepAig {
        aig: d.into_aig(),
        width: w,
        outputs,
        output_widths: output_widths(w),
    })
}
