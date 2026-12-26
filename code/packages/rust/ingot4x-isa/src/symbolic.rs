//! # Bit-blasting the step into an AIG
//!
//! The same [`Isa::step`] that [`concrete`](crate::concrete) runs on numbers is run here in
//! `hw_proof::Symbolic`: every value is a vector of AIG edges, and the result is a
//! combinational circuit.
//!
//! ```text
//!   inputs (one AIG input per bit, LSB first, in this order):
//!     the 25 state fields, byte0[8] (absent when byte0 is fixed), byte1[8], fin_byte[8],
//!     rdata[4], test, core_en
//!   outputs: the next state (same order), io (exec, src_strobe, src, cm_rom, cm_ram, opa,
//!     wdata), consumed, clocks, done_1, tag
//!   fetch outputs (kept apart): obs_1, obs_2
//! ```
//!
//! [`StepAig::simulate`] evaluates the graph on 64 input patterns at once, so the same batch
//! that `Concrete` evaluates can be fed to the AIG. [`StepAig::support`] walks the cone of
//! chosen outputs and names the inputs it reaches: the structural check of spec section 3.1,
//! that `io` never reads `rdata` and that an instruction never reads an input it does not use.

use crate::concrete::Batch;
use crate::defect::Defect;
use crate::error::IsaError;
use crate::state::{field_widths, State, FIELD_COUNT, FIELD_NAMES};
use crate::step::{output_widths, Isa, Step};
use bit_blaster::aig::{edge_value, Aig, Edge, Node};
use bit_blaster::bv::BitVec;
use hw_proof::Symbolic;
use std::collections::BTreeSet;

/// The most AND nodes [`bit_blast`] will ever build, whatever budget the caller asks for.
pub const AND_CEILING: usize = 1 << 22;

/// The default AND budget: far above the step's size, low enough that a mistake cannot
/// exhaust memory.
pub const DEFAULT_MAX_ANDS: usize = 1 << 20;

/// The AIG of one step.
#[derive(Debug)]
pub struct StepAig {
    aig: Aig,
    width: usize,
    outputs: Vec<Edge>,
    output_widths: Vec<usize>,
    fetch: [Vec<Edge>; 2],
    /// The name of the input group of each AIG input, by input index.
    input_names: Vec<&'static str>,
}

impl StepAig {
    /// The graph.
    pub fn aig(&self) -> &Aig {
        &self.aig
    }

    /// The PC width it was built at.
    pub fn width(&self) -> usize {
        self.width
    }

    /// The step's output edges, flattened in the order of the module documentation.
    pub fn outputs(&self) -> &[Edge] {
        &self.outputs
    }

    /// How many bits each output field has, in order.
    pub fn output_widths(&self) -> &[usize] {
        &self.output_widths
    }

    /// The edges of output field `index` of [`crate::step::output_names`].
    pub fn output_field(&self, index: usize) -> &[Edge] {
        let start: usize = self.output_widths.iter().take(index).sum();
        let len = self.output_widths.get(index).copied().unwrap_or(0);
        &self.outputs[start.min(self.outputs.len())..(start + len).min(self.outputs.len())]
    }

    /// The edges of the two fetch addresses `obs_1`, `obs_2`.
    pub fn fetch_outputs(&self) -> &[Vec<Edge>; 2] {
        &self.fetch
    }

    /// AND nodes in the graph (the fetch addresses included).
    pub fn ands(&self) -> usize {
        self.aig.num_ands()
    }

    /// Inputs of the graph (one per bit).
    pub fn inputs(&self) -> usize {
        self.aig.num_inputs()
    }

    /// The names of the inputs (`"byte1"`, `"rdata"`, a state field name, ...) that the cone
    /// of influence of `edges` reaches.
    ///
    /// An edge naming a node this graph does not have is refused. An [`Edge`] does not record
    /// which graph it came from, so a foreign edge whose node number happens to be in range
    /// cannot be told apart: pass only this graph's edges.
    pub fn support(&self, edges: &[Edge]) -> Result<BTreeSet<&'static str>, IsaError> {
        let n = self.aig.num_nodes();
        let mut live = vec![false; n];
        for e in edges {
            *live.get_mut(e.node()).ok_or(IsaError::ForeignEdge {
                node: e.node(),
                nodes: n,
            })? = true;
        }
        let mut names = BTreeSet::new();
        for i in (0..n).rev() {
            if !live[i] {
                continue;
            }
            match self.aig.node(i) {
                Node::And(a, b) => {
                    live[a.node()] = true;
                    live[b.node()] = true;
                }
                Node::Input(k) => {
                    names.extend(self.input_names.get(k).copied());
                }
                Node::False => {}
            }
        }
        Ok(names)
    }

    /// Evaluate on 64 patterns: `inputs` holds one word per input bit; the result holds one
    /// word per output bit (the step outputs, then `obs_1`, `obs_2`). An `inputs` of the wrong
    /// length is refused.
    pub fn simulate(&self, inputs: &[u64]) -> Result<Vec<u64>, IsaError> {
        if inputs.len() != self.inputs() {
            return Err(IsaError::Shape {
                what: "simulation inputs",
                expected: self.inputs(),
                got: inputs.len(),
            });
        }
        let values = self.aig.simulate(inputs);
        Ok(self
            .outputs
            .iter()
            .chain(self.fetch.iter().flatten())
            .map(|&e| edge_value(&values, e))
            .collect())
    }
}

/// The input words of a [`Batch`], in the AIG's input order (with `byte0` an input).
pub fn flatten_batch(b: &Batch) -> Vec<u64> {
    let mut out = Vec::new();
    for f in b.state.fields() {
        out.extend(f.iter().copied());
    }
    for v in [
        &b.byte0,
        &b.byte1,
        &b.fin_byte,
        &b.rdata,
        &b.test,
        &b.core_en,
    ] {
        out.extend(v.iter().copied());
    }
    out
}

/// The output words of a concrete step, in the AIG's output order.
pub fn flatten_outputs(r: &Step<hw_proof::Lanes>) -> Vec<u64> {
    let mut out = Vec::new();
    for f in r.next.fields() {
        out.extend(f.iter().copied());
    }
    for v in r.io.fields() {
        out.extend(v.iter().copied());
    }
    for v in [&r.consumed, &r.clocks, &r.done_1, &r.tag] {
        out.extend(v.iter().copied());
    }
    out
}

/// Build the AIG of [`Isa::step`], optionally with `byte0` held at a constant (so that the
/// decode folds away) and with one rule broken. `max_ands` is clamped to [`AND_CEILING`].
pub fn bit_blast(
    isa: &Isa,
    byte0: Option<u8>,
    max_ands: usize,
    defect: Option<Defect>,
) -> Result<StepAig, IsaError> {
    let w = isa.width();
    let mut aig = Aig::new();
    let mut input_names: Vec<&'static str> = Vec::new();
    let input = |aig: &mut Aig, names: &mut Vec<&'static str>, name, width| {
        names.extend(std::iter::repeat_n(name, width));
        BitVec::input(aig, width)
    };
    let widths = field_widths(w);
    let fields: Vec<BitVec> = (0..FIELD_COUNT)
        .map(|i| input(&mut aig, &mut input_names, FIELD_NAMES[i], widths[i]))
        .collect();
    let state = State::from_fields(fields)?;
    let b0 = match byte0 {
        Some(b) => BitVec::constant(8, u128::from(b)),
        None => input(&mut aig, &mut input_names, "byte0", 8),
    };
    let byte1 = input(&mut aig, &mut input_names, "byte1", 8);
    let fin_byte = input(&mut aig, &mut input_names, "fin_byte", 8);
    let rdata = input(&mut aig, &mut input_names, "rdata", 4);
    let test = input(&mut aig, &mut input_names, "test", 1);
    let core_en = input(&mut aig, &mut input_names, "core_en", 1);
    let mut d = Symbolic::new(aig, max_ands.min(AND_CEILING));
    let r = isa.step_with(
        &mut d, &state, &b0, &byte1, &fin_byte, &rdata, &test, &core_en, defect,
    )?;
    let (obs_1, obs_2) = isa.fetch_addresses_with(&mut d, &state, &b0, &core_en, defect)?;
    let mut outputs: Vec<Edge> = Vec::new();
    for f in r.next.fields() {
        outputs.extend(f.bits.iter().copied());
    }
    for v in r.io.fields() {
        outputs.extend(v.bits.iter().copied());
    }
    for v in [&r.consumed, &r.clocks, &r.done_1, &r.tag] {
        outputs.extend(v.bits.iter().copied());
    }
    Ok(StepAig {
        aig: d.into_aig(),
        width: w,
        outputs,
        output_widths: output_widths(w),
        fetch: [obs_1.bits, obs_2.bits],
        input_names,
    })
}
