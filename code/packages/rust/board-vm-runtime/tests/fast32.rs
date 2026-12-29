//! The fast-form suite at `MAX_STACK = 32`, the ESP32 and Pico's port.
//!
//! The frame's size, the constant slots, the masks and the temporary all
//! follow from `MAX_STACK`, so the whole suite in `fast_suite/` is compiled
//! once for each port: this file and `fast16.rs` differ only in the number.

/// The one thing that differs between the two builds of the suite.
pub const MAX_STACK: usize = 32;

mod fast_suite;
