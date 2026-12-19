//! # hnl-builder: write gate netlists in Rust
//!
//! A chip-generic kit for describing digital hardware as an HNL gate netlist
//! ([`gate_netlist_format::Netlist`]) without hand-writing JSON or net names.
//! It is the Rust successor to the Python netlist builder used for the first
//! Ingot-4 CPU, and is meant to be reused by every later chip (Ingot-8, a tiny
//! GPU, ...).
//!
//! This crate is the **core**: [`builder`] holds [`NetlistBuilder`] (ports,
//! wires, gates, flip-flops with pre-allocated feedback outputs, and
//! sub-modules) and nothing else.  The width-parametric datapath blocks that
//! used to live here as `hnl_builder::datapath` moved, whole and unedited, to
//! two brick crates (ING05 section 3, slice K2):
//!
//! * `hnl-bricks-comb`: adders, incrementer, decrementer, subtractor, equality,
//!   zero detect, mux trees, decoders (plus `clog2`, `MAX_DECODER_BITS`,
//!   `MAX_PORTS`).
//! * `hnl-bricks-mem`: registers, register files, up-counters, stacks.
//!
//! ```
//! use hnl_builder::NetlistBuilder;
//!
//! // A 2-bit toggle register built from gates only.
//! let mut b = NetlistBuilder::new("toggle2");
//! let clk = b.input("clk", 1)[0];
//! let rst = b.input("rst", 1)[0];
//! let q = b.wires("q", 2);
//! let d: Vec<_> = q.iter().map(|&s| b.not(s)).collect();
//! b.dff_r_bus_into(&d, clk, rst, &q);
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

pub use builder::{
    BuildError, Bus, InstOut, Limits, NetlistBuilder, Sig, Usage, HARD_MAX_CELLS,
    HARD_MAX_FLAT_BYTES, HARD_MAX_FLAT_WORK, HARD_MAX_NETS, HARD_MAX_STORED_BYTES,
    HARD_MAX_TOTAL_BITS, HARD_MAX_WIDTH,
};
