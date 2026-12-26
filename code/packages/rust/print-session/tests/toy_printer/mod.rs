//! The toy printer lives with the sources, so the crate's own property tests
//! can use it too.
#![allow(unused_imports)]

#[path = "../../src/toy_printer.rs"]
mod device;

pub use device::*;
