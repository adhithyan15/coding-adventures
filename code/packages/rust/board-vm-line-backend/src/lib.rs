//! # One backend over lines (BVM28, "Crate layout")
//!
//! A board's hardware support has two kinds of code in it. Some of it
//! **decides**: which call comes first, how long to wait, what to undo when a
//! step fails, which PWM channel a pin gets. The rest **moves registers**.
//! This crate is the first kind, written once, for every board.
//!
//! ```text
//!   a board's crate     its pin table, its BoardPolicy, its backend traits
//!          |
//!   this crate          LineBackend<L, P, ..>: every decision
//!          |
//!   line traits         GpioLines, I2cLine, AdcLine, ...: one small act each
//!          |
//!   an image            register access only, over a chip HAL
//! ```
//!
//! Because the image holds no decision, everything that can be wrong about
//! ordering and failure is here, where a host test can make any single line
//! call fail (see the `fake` module, behind the `fakes` feature).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

mod backend;
mod lines;
mod policy;
mod recovery;
mod ring;

#[cfg(any(test, feature = "fakes"))]
pub mod fake;

pub use backend::LineBackend;
pub use lines::{
    AdcLine, CallGuard, Clock, GpioLines, I2cFault, I2cLine, I2cPins, LineFault, LinkPoll, Pull,
    PwmLines, Watchdog,
};
pub use policy::{BoardPolicy, I2cBus};
pub use recovery::{i2c_error, recover_bus, Recovery};
pub use ring::{NoHook, PopHook, PopPoint, RxRing};
