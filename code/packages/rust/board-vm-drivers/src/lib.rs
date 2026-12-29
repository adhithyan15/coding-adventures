//! # Board VM device drivers (BVM26, work items D1 and D2)
//!
//! Sensor drivers are written **once, here, in Rust**. Every language is a
//! thin layer over this crate, so every language sends the same bytes to the
//! board and gets the same integers back.
//!
//! Think of a driver as a person reading a recipe aloud to a cook who is in
//! another room. The driver never touches the stove: it says "write these two
//! bytes, wait 10 ms, read eight bytes", and is told what came back.
//!
//! ```text
//!   Sensor (a driver + one grant)
//!      |  begin / resume                     no I/O, clock or allocation
//!      v                                     in the drivers themselves
//!   Session  --- checks the grant, state, upload cap, link timeout
//!      |  emit::module  (one BVM1 module per transaction)
//!      v
//!   BoardLink (injected)  upload, run, RESET_VM
//! ```
//!
//! | Module | What it holds |
//! | --- | --- |
//! | [`transaction`] | [`BusTransaction`], the one I²C primitive |
//! | [`emit`] | turning a transaction into Board VM bytecode, and the upload cap |
//! | [`plan`] | the BVM18 resource plan and the sealed grants |
//! | [`driver`] | the sans-I/O driver contract and [`Reading`] |
//! | [`bme280`], [`lsm6dsox`] | the two I²C sensors |
//! | [`analog`], [`button`], [`led`] | the pin devices: a voltage and a switch in, a lamp out |
//! | [`session`] | the executor: the only code that talks to a board |
//! | [`error`] | BVM26's one error taxonomy and the board code table |
//!
//! This crate is `no_std`, forbids `unsafe`, and reads no file, clock or
//! socket: the clock and the link are passed in by whoever builds the
//! [`session::Session`].
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod analog;
pub mod bme280;
pub mod button;
pub mod driver;
pub mod emit;
pub mod error;
pub mod led;
pub mod lsm6dsox;
pub mod plan;
pub mod session;
pub mod transaction;

pub use analog::Analog;
pub use bme280::Bme280;
pub use button::Button;
pub use driver::{Driver, Reading, Request, Step};
pub use error::{DeviceError, Effect, ErrorKind};
pub use led::{ActuatorState, Led, LedOptions, Load};
pub use lsm6dsox::{Lsm6dsox, Lsm6dsoxOptions};
pub use plan::{BoardProfile, I2cDevice, I2cRoute, PinCaps, PinGrant, PinRef, ResourcePlan};
pub use session::{BoardLink, Clock, RunMode, Sensor, Session};
pub use transaction::BusTransaction;
