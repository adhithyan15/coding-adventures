//! # hnl-aig: one HNLF netlist as a cut and-inverter graph
//!
//! The Ingot-4 hardware proofs (VER18) are SAT queries, and a SAT query is
//! about a *circuit*. This crate builds that circuit: it reads one
//! [`hnl_flat::FlatNetlist`] and produces a [`bit_blaster::aig::Aig`] in which
//! every flip-flop is **cut** into a state input and a next-state output, so
//! that one clock edge is one evaluation of a purely combinational function.
//!
//! ```text
//!   .hnlf bytes --hnl_flat::read--> FlatNetlist --hnl_aig::import--> CutAig
//!                                                                      |
//!                       +----------------------------------------------+
//!                       |  aig            the graph (inputs: i then s)
//!                       |  i, s           canonical input and state vectors
//!                       |  o(s,i)         the primary outputs, file order
//!                       |  d(s,i)         the next state, flop order
//!                       |  flops[k]       q, q_eff, r, s, d_pin, next
//!                       |  ports by name  BitVec per input / output port
//!                       v
//!                  hw-proof: miters, Tseitin, SAT, DRAT       (later)
//! ```
//!
//! ## Why it must be an *independent* witness
//!
//! A proof about an AIG is a proof about *this crate's reading* of the
//! netlist. If the importer misread a cell, the solver would happily prove
//! things about the wrong circuit. So the importer implements the semantics
//! of HNLF section 1.5 / VER18 section 3 directly, shares no evaluation code
//! with any simulator, and is compared with two of them (`hnl_flat::Machine`
//! and `hardware-vm`'s `HnlSimulator`) in `tests/`. It does not trust the
//! HNLF reader either: it repeats every check that the cut depends on.
//!
//! ## A taste: the mod-3 counter (VER18 section 3.8)
//!
//! ```
//! use hnl_aig::import;
//! use hnl_flat::{read, Limits};
//!
//! // clk=2, rst=3; flops q0 (id 4) and q1 (id 5); cells: NOR2(q1,q0), BUF(q0).
//! let bytes = b"hnlf 1 mod3 2 2 1 2 2 2 0\n\
//! i clk 1\n\
//! i rst 1\n\
//! o q 2 4 5\n\
//! f DFF_R 6 2 3\n\
//! f DFF_R 7 2 3\n\
//! c NOR2 5 4\n\
//! c BUF 4\n\
//! end\n";
//! let net = read(bytes, &Limits::default())?;
//! let cut = import(&net)?;
//! // i = [rst], s = [q0, q1]; d1 = !rst & q0_eff, d0 = !rst & NOR(q1_eff, q0_eff).
//! assert_eq!((cut.i.len(), cut.s.len(), cut.d.len()), (1, 2, 2));
//! // From state 0 (q1 q0 = 00) with rst = 0 the next state is 1; with rst = 1 it is 0.
//! let step = cut.step64(&[0b10], &[0b00, 0b00])?;
//! assert_eq!((step.d[0] & 0b11, step.d[1] & 0b11), (0b01, 0b00));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! ## What the crate promises
//!
//! * **Exact.** The AIG computes exactly the cycle semantics of HNLF 1.5, for
//!   every state and every input (not just the reachable ones).
//! * **Total on hostile values.** It never panics and never imports partially:
//!   a complete [`CutAig`] or one [`ImportError`] (finding `HW01`).
//! * **Bounded.** Every loop and allocation is bounded by the input and by
//!   [`ImportLimits`]; no recursion; see the README audit tables.
//! * **Deterministic.** The same value gives the same AIG, node for node (no
//!   hash-map iteration, no clock, no threads).
//! * **Two runtime dependencies**, both in this repository: `hnl-flat` and
//!   `bit-blaster`. `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod capabilities;
mod cells;
mod cut;
mod error;
mod import;
mod limits;
mod symbols;

pub use capabilities::PureCapabilities;
pub use cut::{CutAig, FlopCut, Port, Step64};
pub use error::{ClockSite, ControlPin, ImportError, ShapeError};
pub use import::{import, import_with};
pub use limits::ImportLimits;
pub use symbols::{state_index, StateSymbols, SymbolCost, SymbolMeter};
