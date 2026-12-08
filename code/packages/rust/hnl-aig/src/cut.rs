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

use crate::error::{ImportError, ShapeError};
use crate::symbols::StateSymbols;
use bit_blaster::aig::{edge_value, Aig, Edge};
use bit_blaster::bv::BitVec;
use hnl_flat::FlopKind;
use std::fmt;

/// A named port as bits of the AIG, LSB first.
///
/// For an *input* port each bit is the AIG input edge of that HNLF input id.
/// The one exception is the clock: a bit that is the clock id is
/// [`Edge::FALSE`] (the clock is not an AIG input, and its level never
/// influences a value; only its edge matters, and the AIG step *is* the
/// edge). For an *output* port each bit is the output edge `o(s,i)`.
///
/// ## The clock bit is a constant, not a variable
///
/// [`Port::clock_bit`] says which bit (if any) is the clock. That bit reads
/// `Edge::FALSE` in `bits`: **a miter must exclude it** and must not treat it
/// as a free input (it would get a constant where it expects a variable). A
/// wide port may carry the clock in one bit and data in the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// The port name, as in the HNLF file.
    pub name: String,
    /// The bits, `bits[0]` least significant.
    pub bits: BitVec,
    /// Index into `bits` of the clock, for an input port that carries it.
    pub clock_bit: Option<usize>,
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

/// The output of [`crate::import`]: the AIG and everything a miter needs to
/// address it. See the module documentation for the shape.
///
/// `Debug` is written by hand and prints sizes, not the graph: the graph's
/// structural-hash table is a `HashMap` whose derived `Debug` order changes
/// from run to run. **Never digest the `Debug` form**; digest the nodes
/// (`aig.node(k)`) and the edge vectors, as `tests/determinism.rs` does.
#[derive(Clone)]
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
    /// Port indices (inputs `0..P_in`, then outputs) sorted by name; the
    /// only index of names. Names themselves are stored once, in the ports.
    pub(crate) port_order: Vec<u32>,
}

impl fmt::Debug for CutAig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CutAig")
            .field("nodes", &self.aig.num_nodes())
            .field("ands", &self.aig.num_ands())
            .field("i", &self.i)
            .field("s", &self.s)
            .field("o", &self.o)
            .field("d", &self.d)
            .field("flops", &self.flops)
            .field("input_ports", &self.input_ports)
            .field("output_ports", &self.output_ports)
            .field("clock", &self.clock)
            .finish_non_exhaustive()
    }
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
    /// The port (input, then output, by combined index) named `name`: a
    /// binary search over `port_order`, no string is copied.
    fn find(&self, name: &str) -> Option<usize> {
        let pi = self.input_ports.len();
        let name_at = |k: u32| -> &str {
            let k = k as usize;
            if k < pi {
                &self.input_ports[k].name
            } else {
                &self.output_ports[k - pi].name
            }
        };
        self.port_order
            .binary_search_by(|&k| name_at(k).cmp(name))
            .ok()
            .map(|at| self.port_order[at] as usize)
    }

    /// The input port called `name`, if there is one.
    pub fn input_port(&self, name: &str) -> Option<&Port> {
        self.find(name).and_then(|k| self.input_ports.get(k))
    }

    /// The output port called `name`, if there is one.
    pub fn output_port(&self, name: &str) -> Option<&Port> {
        let pi = self.input_ports.len();
        self.find(name)
            .and_then(|k| k.checked_sub(pi))
            .and_then(|k| self.output_ports.get(k))
    }

    /// The state edge `s[k]` and the next-state edge `d[k]` of the flop that
    /// the symbol `(name, bit)` names.
    ///
    /// **`symbols` and `self` must come from the same netlist**: the flop
    /// index in the symbol table is only meaningful for the cut built from
    /// that netlist. The flop counts are compared and a difference is
    /// [`ImportError::NetlistMismatch`] (equal counts of different netlists
    /// cannot be told apart here: build both from one `FlatNetlist` value).
    /// Fails closed like [`StateSymbols::get`] (unknown symbol, a cell).
    pub fn state_edges(
        &self,
        symbols: &StateSymbols<'_>,
        name: &str,
        bit: u32,
    ) -> Result<(Edge, Edge), ImportError> {
        if symbols.flop_count() != self.s.len() {
            return Err(ImportError::NetlistMismatch {
                symbols_flops: symbols.flop_count(),
                cut_flops: self.s.len(),
            });
        }
        let k = symbols.get(name, bit)?;
        Ok((self.s[k], self.d[k]))
    }

    /// Where the clock sits among the input ports: `(port index, bit index)`,
    /// or `None` when the design has no flop. That bit reads `Edge::FALSE`
    /// and is **not** a free variable: exclude it from any miter.
    pub fn clock_port(&self) -> Option<(usize, usize)> {
        self.input_ports
            .iter()
            .enumerate()
            .find_map(|(k, p)| p.clock_bit.map(|b| (k, b)))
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
