//! # The result of an import: the cut AIG
//!
//! A clocked netlist is a circuit with feedback through flip-flops. The
//! importer *cuts* every flip-flop: its output `Q` becomes a fresh AIG input
//! (a bit of the state vector `s`) and its `D` input, after the asynchronous
//! rules, becomes an AIG output (a bit of the next state `d(s, i)`). What is
//! left is purely combinational, and one clock edge is one evaluation of it.
//!
//! ```text
//!   i -->|   +-----------------------------+
//!        |   |  combinational cloud (AIG)  |--> o(s,i)   primary outputs
//!   s -->|-->|                             |
//!   (Q)  |   |                             |--> d(s,i)   next state, s' = d(s,i)
//!        |   +-----------------------------+
//! ```
//!
//! ## AIG input order (canonical, VER18 section 3.4)
//!
//! The order fixes the variable numbering, so the CNF, so the digest in a
//! receipt:
//!
//! ```text
//!   AIG input index:  0 .. |i|-1        |i| .. |i|+|s|-1
//!                     the vector i      the vector s
//!                     HNLF input ids    HNLF flop ids Q0, Q0+1, ...
//!                     ascending, the
//!                     clock skipped
//! ```
//!
//! A reset input *is* in `i`. The clock is not: one AIG step is one clock
//! edge, so the clock never appears as a signal.
//!
//! ## `q_eff`
//!
//! Downstream cells and outputs do not read the raw state bit but the flop's
//! **effective** value `q_eff`: what the flop reads *during* the cycle once
//! its asynchronous pins are applied (`!R & Q` for `DFF_R`, and so on; see
//! `cells::controlled`). [`FlopCut::q_eff`] exposes that edge, and
//! [`FlopCut::q`] the raw state input, so a miter can state either.

use crate::error::ShapeError;
use bit_blaster::aig::{edge_value, Aig, Edge};
use bit_blaster::bv::BitVec;
use hnl_flat::FlopKind;
use std::collections::BTreeMap;

/// A named port as bits of the AIG, LSB first.
///
/// For an *input* port each bit is the AIG input edge of that HNLF input id.
/// The one exception is the clock: a bit that is the clock id is
/// [`Edge::FALSE`] (the clock is not an AIG input, and its level never
/// influences a value; only its edge matters, and the AIG step *is* the
/// edge). For an *output* port each bit is the output edge `o(s,i)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// The port name, as in the HNLF file.
    pub name: String,
    /// The bits, `bits[0]` least significant.
    pub bits: BitVec,
}

/// The cut of one flip-flop, in flop order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlopCut {
    /// The kind, so a consumer knows which of `r` / `s` exist.
    pub kind: FlopKind,
    /// The state input: the stored `Q` before the cycle (a bit of `s`).
    pub q: Edge,
    /// The effective output the cloud reads this cycle.
    pub q_eff: Edge,
    /// The asynchronous reset as an edge over `i` alone (`DFF_R`, `DFF_RS`).
    pub r: Option<Edge>,
    /// The asynchronous set as an edge over `i` alone (`DFF_S`, `DFF_RS`).
    pub s: Option<Edge>,
    /// The value of the `D` pin, computed from `q_eff` and `i`.
    pub d_pin: Edge,
    /// The next-state edge `d_f(s,i)`: `D` after the asynchronous rules.
    pub next: Edge,
}

/// Where a port name lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    In(usize),
    Out(usize),
}

/// The output of [`crate::import`]: the AIG and everything a miter needs to
/// address it. See the module documentation for the shape.
#[derive(Clone, Debug)]
pub struct CutAig {
    /// The graph. Its inputs are `i` then `s`, in creation order.
    pub aig: Aig,
    /// The primary-input edges `i`: input ids ascending, clock skipped.
    pub i: Vec<Edge>,
    /// The HNLF id of each entry of `i`.
    pub i_ids: Vec<u32>,
    /// The state edges `s`: the raw `Q` of flop 0, 1, 2, ...
    pub s: Vec<Edge>,
    /// The output edges `o(s,i)`, all ports in file order, LSB first.
    pub o: Vec<Edge>,
    /// The next-state edges `d(s,i)`, in flop order.
    pub d: Vec<Edge>,
    /// Per flop: kind, `q`, `q_eff`, `r`, `s`, `d_pin`, `next`.
    pub flops: Vec<FlopCut>,
    /// Input ports in file order (the clock bit reads `Edge::FALSE`).
    pub input_ports: Vec<Port>,
    /// Output ports in file order.
    pub output_ports: Vec<Port>,
    /// The HNLF clock id, or `None` when the design has no flop.
    pub clock: Option<u32>,
    pub(crate) port_index: BTreeMap<String, Slot>,
    pub(crate) state_symbols: BTreeMap<(String, u32), usize>,
}

/// The 64-lane result of one step: see [`CutAig::step64`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step64 {
    /// `o(s,i)` for each output bit.
    pub o: Vec<u64>,
    /// `q_eff` for each flop.
    pub q_eff: Vec<u64>,
    /// `s' = d(s,i)` for each flop.
    pub d: Vec<u64>,
}

impl CutAig {
    /// The input port called `name`, if there is one.
    pub fn input_port(&self, name: &str) -> Option<&Port> {
        match self.port_index.get(name) {
            Some(Slot::In(k)) => self.input_ports.get(*k),
            _ => None,
        }
    }

    /// The output port called `name`, if there is one.
    pub fn output_port(&self, name: &str) -> Option<&Port> {
        match self.port_index.get(name) {
            Some(Slot::Out(k)) => self.output_ports.get(*k),
            _ => None,
        }
    }

    /// The flop index (position in `s` and `d`) of the HNLF symbol
    /// `(name, bit)`, if that symbol sits on a flop. A symbol on a cell
    /// names a wire, not state, and is not listed (HNLF section 1.7).
    pub fn state_index(&self, name: &str, bit: u32) -> Option<usize> {
        self.state_symbols.get(&(name.to_string(), bit)).copied()
    }

    /// Evaluate the cut on 64 lanes at once.
    ///
    /// `i` holds one `u64` per primary input (`self.i.len()`), `s` one per
    /// flop; bit `l` of each word is lane `l`. The result is, per lane, the
    /// outputs `o(s,i)`, the effective state, and the next state `d(s,i)`.
    /// Lengths are checked first (see [`ShapeError`]); nothing panics.
    pub fn step64(&self, i: &[u64], s: &[u64]) -> Result<Step64, ShapeError> {
        if i.len() != self.i.len() {
            return Err(ShapeError::InputLength {
                expected: self.i.len(),
                got: i.len(),
            });
        }
        if s.len() != self.s.len() {
            return Err(ShapeError::StateLength {
                expected: self.s.len(),
                got: s.len(),
            });
        }
        // The AIG's inputs were created `i` first and then `s`.
        let mut words = Vec::with_capacity(i.len() + s.len());
        words.extend_from_slice(i);
        words.extend_from_slice(s);
        let values = self.aig.simulate(&words);
        let read = |edges: &[Edge]| -> Vec<u64> {
            edges.iter().map(|&e| edge_value(&values, e)).collect()
        };
        Ok(Step64 {
            o: read(&self.o),
            q_eff: self
                .flops
                .iter()
                .map(|f| edge_value(&values, f.q_eff))
                .collect(),
            d: read(&self.d),
        })
    }
}
