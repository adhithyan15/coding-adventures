//! # hnl-bricks-io: timing and peripheral bricks
//!
//! The family of bricks that talk to the world outside a chip: the clock-driven sequences of a
//! video signal, a serial line, a timer.  ING05 section 3 plans the whole family (`uart-tx`,
//! `timer`, `pwm`, ...); this first release holds exactly one brick, **`vga-timing`** (slice
//! B14), the line and frame counters that make `hsync`, `vsync` and `active`.
//!
//! Dependency direction: `gate-netlist-format` <- `hnl-builder` <- `hnl-bricks-comb` <-
//! `hnl-bricks-io`.  `vga_timing` is built from the incrementer of `hnl-bricks-comb` and the
//! constant compare logic of this crate; it never looks at any model of itself (the models live
//! in `brick-models`, ING05 2.7).  The later bricks of the family (UART, timers) will add the
//! dependency on `hnl-bricks-mem` that ING05 section 3 lists; the first brick does not need it.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;

mod vga_timing;

pub use vga_timing::*;
