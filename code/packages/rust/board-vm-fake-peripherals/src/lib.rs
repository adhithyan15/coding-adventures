//! # Fake peripherals for Board VM (BVM24, BVM26 item F1)
//!
//! A library for testing sensor code **without any hardware**. It behaves like
//! the parts on the other end of the wire: register maps with their reset
//! values, calibration blocks, "measurement in progress" bits, bouncing
//! buttons, floating pins, and many ways a bus can misbehave.
//!
//! ```text
//!    test or virtual board
//!            |  PeripheralBus (I2C, GPIO, PWM, ADC)
//!            v
//!         FakeBus  -- asks --> FaultPlan   (NACK, stuck, unplug ...)
//!        /   |   \
//!   Bme280 Bmp388 Lsm6dsox Scripted       Button, AnalogSource (inputs)
//!   (I2cTarget: bytes on a wire)   Led (watches an output pin)
//! ```
//!
//! ## Rules this crate keeps
//!
//! * **No heap, no host.** `no_std`; every table has a fixed size.
//! * **One clock, injected.** Nothing reads the time; a [`Timebase`] is passed
//!   in, and the same one can drive a host scheduler ([`VirtualClock`]).
//! * **Deterministic.** The same scenario and seed give the same bytes.
//! * **Not kinder than a board.** A pin without a pull-up floats, a stuck bus
//!   never answers, and a released output is *undriven*, not "low". Nor is it
//!   louder: a part pulled out in the middle of a read gives ones, no error.
//!
//! ## A first look
//!
//! ```
//! use board_vm_fake_peripherals::*;
//!
//! let clock = VirtualClock::new();
//! let mut bus = FakeBus::new(&clock, BusConfig::default());
//! let part = Part::Bme280(Bme280::new(Environment::default()));
//! assert!(bus.attach(1, 0x76, part, FaultPlan::new()).is_ok());
//!
//! let mut id = [0u8; 1];
//! bus.i2c_write_read(1, 0x76, &[0xD0], &mut id).unwrap();
//! assert_eq!(id, [0x60]); // a BME280, not its BMP280 look-alike
//! ```
#![no_std]
#![forbid(unsafe_code)]

mod analog;
mod bme280;
mod bmp388;
mod bus;
mod button;
mod clock;
mod fault;
mod led;
mod lsm6dsox;
mod script;
mod signal;
mod target;

pub use analog::{AnalogShape, AnalogSource};
pub use bme280::{Bme280, Bme280Calibration, Environment};
pub use bmp388::{Bmp388, BMP388_TRIM};
pub use bus::{
    AttachError, BusConfig, BusError, FakeBus, I2cEvent, Input, Level, Part, PeripheralBus, Phase,
    PinChange, PinDrive, PinEvent, Pull, ReleaseReason, BUSES, MAX_PARTS, PINS, PIN_LOG,
};
pub use button::{Button, MAX_PRESSES};
pub use clock::{Timebase, VirtualClock};
pub use fault::{Count, Extreme, FaultKind, FaultPlan, FaultRule, Selector, TimedFault, MAX_RULES};
pub use led::{Led, LedState};
pub use lsm6dsox::{Lsm6dsox, Motion};
pub use script::{RegisterMap, Script, ScriptStep, ScriptedPart};
pub use signal::{noise, Signal};
pub use target::{Effects, I2cTarget, Override};
