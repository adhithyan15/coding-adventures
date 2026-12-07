//! # hnl-builder: write gate netlists in Rust
//!
//! A chip-generic kit for describing digital hardware as an HNL gate netlist
//! ([`gate_netlist_format::Netlist`]) without hand-writing JSON or net names.
//! It is the Rust successor to the Python netlist builder used for the first
//! Ingot-4 CPU, and is meant to be reused by every later chip (Ingot-8, a tiny
//! GPU, ...).
//!
//! Two layers:
//!
//! * [`builder`]: [`NetlistBuilder`] (ports, wires, gates, flip-flops with
//!   pre-allocated feedback outputs, and sub-modules).
//! * [`datapath`]: width-parametric blocks (adders, comparators, mux trees,
//!   decoders, registers, register files, counters, stacks), each available
//!   as an **inline** function and as a **sub-module** definition plus an
//!   instantiation helper.
//!
//! ```
//! use hnl_builder::{datapath, NetlistBuilder};
//!
//! // A 4-bit counter with enable and async reset.
//! let mut b = NetlistBuilder::new("counter4");
//! let clk = b.input("clk", 1)[0];
//! let rst = b.input("rst", 1)[0];
//! let en = b.input("en", 1)[0];
//! let load = b.konst(false);
//! let zero = b.konst_bus(0, 4);
//! let (q, _carry) = datapath::up_counter(&mut b, &zero, load, en, clk, rst);
//! b.output_bus("q", &q);
//! let netlist = b.finish().expect("valid build");
//! assert!(netlist.validate().ok());
//! ```
//!
//! Nothing in the public API panics on bad sizes, widths or names: the builder
//! records the first [`BuildError`] and `finish()` returns it (see
//! [`builder`]).  Resource caps live in [`Limits`].
//!
//! Bit order everywhere: **LSB first** (`bus[0]` is bit 0).  See the
//! [`builder`] module docs for why `NetSlice::range` is avoided.

#![forbid(unsafe_code)]

pub mod builder;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
pub mod datapath;

pub use builder::{
    BuildError, Bus, InstOut, Limits, NetlistBuilder, Sig, Usage, HARD_MAX_CELLS,
    HARD_MAX_FLAT_BYTES, HARD_MAX_FLAT_WORK, HARD_MAX_NETS, HARD_MAX_STORED_BYTES,
    HARD_MAX_TOTAL_BITS, HARD_MAX_WIDTH,
};
