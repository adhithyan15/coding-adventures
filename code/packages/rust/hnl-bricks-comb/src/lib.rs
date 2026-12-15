//! # hnl-bricks-comb: combinational datapath bricks
//!
//! Width-parametric combinational blocks (adders, incrementer, decrementer,
//! subtractor, equality, zero detect, mux trees, decoders) built on
//! [`hnl_builder::NetlistBuilder`].  This crate was the combinational half of
//! `hnl_builder::datapath` (ING05 section 3, slice K2): the files moved whole
//! and no function changed, so every module name and netlist hash is unchanged.
//! The sequential half is `hnl-bricks-mem`.
//!
//!
//! Every block comes in up to three forms:
//!
//! | form | name | what it does |
//! |---|---|---|
//! | inline | `ripple_adder(b, ...)` | appends the gates straight into builder `b` |
//! | module | `ripple_adder_module(b, w)` | defines (once) an HNL module and returns its name |
//! | instance | `ripple_adder_inst(b, "u_add", ...)` | defines the module if needed and instantiates it |
//!
//! Module names carry the parameters (`ripple_adder_w8`), so two widths
//! coexist in one netlist.  After `Netlist::flatten()` the instance form is
//! gate-for-gate the same circuit as the inline form.
//!
//! Nothing here knows about any particular CPU: instruction encodings belong
//! to the chip crates that use this kit.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;

mod arith;
mod select;

pub use arith::*;
pub use select::*;

/// `ceil(log2 n)`: the number of select bits needed to choose among `n` things
/// (`clog2(1) == 0`, `clog2(5) == 3`).
///
/// `clog2(0)` is defined as 0 (there is nothing to choose among), so the
/// function is total and never panics.
pub fn clog2(n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    (usize::BITS - (n - 1).leading_zeros()) as usize
}

/// Widest accepted decoder select (`2^16` = 65 536 one-hot outputs).
pub const MAX_DECODER_BITS: usize = 16;

/// Most read or write ports a register file may declare.
pub const MAX_PORTS: usize = 256;
