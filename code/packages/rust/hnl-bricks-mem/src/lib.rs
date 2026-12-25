//! # hnl-bricks-mem: memory bricks (state-holding, and ROM tables)
//!
//! Registers, register files, up-counters (program counters) and LIFO stacks,
//! built on [`hnl_builder::NetlistBuilder`] and the combinational bricks of
//! `hnl-bricks-comb`.  This crate was the sequential half of
//! `hnl_builder::datapath` (ING05 section 3, slice K2): `seq.rs` moved whole
//! and no function changed, so every module name (`regfile_16x4_r1w2`,
//! `stack_d3_w12`, ...) and every netlist hash is unchanged.
//!
//! Slice B2 added [`read_reg`], the register of a synchronous read, and [`rom_image`], a ROM
//! built from gates whose contents are a parameter and whose module name carries their digest.
//!
//! Dependency direction: `gate-netlist-format` <- `hnl-builder` <-
//! `hnl-bricks-comb` <- `hnl-bricks-mem`.  `seq.rs` uses the incrementer,
//! decrementer, constant compare, mux tree and decoder, which is why this
//! crate sits above `hnl-bricks-comb` and never the other way round.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;

mod read_reg;
mod rom_image;
mod seq;

pub use read_reg::*;
pub use rom_image::*;
pub use seq::*;
