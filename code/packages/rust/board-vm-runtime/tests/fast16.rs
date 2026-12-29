//! The fast-form suite at `MAX_STACK = 16`, the Uno R4's port.
//!
//! The frame's size, the constant slots, the masks and the temporary all
//! follow from `MAX_STACK`, so the whole suite in `fast_suite/` is compiled
//! once for each port: this file and `fast32.rs` differ only in the number.

/// The one thing that differs between the two builds of the suite.
pub const MAX_STACK: usize = 16;

mod fast_suite;
