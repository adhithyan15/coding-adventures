//! The simulated air (RAD01): a radio medium made of arithmetic, so that a
//! radio stack can be tested with no radio, and every failure replayed.
//!
//! > The same seed, the same devices and the same script give the same bytes,
//! > at the same times, in the same order, on every machine.
//!
//! **It is a model, not a measurement, and it is for tests only.** Its numbers
//! are chosen to exercise code. Nothing here reads a clock, draws randomness,
//! starts a thread or uses floating point.
//!
//! # The picture
//!
//! ```text
//!    device A              device B              interferer
//!      |  port               |  port                 |
//!   ===+=====================+=======================+===  medium
//!        link table, channel overlap, noise, collisions, delay
//!                               |
//!                     event queue  ->  trace
//!                               |
//!                  seed, fault rules, script, virtual time
//! ```
//!
//! A frame takes time on the air (its *airtime*). It reaches another radio a
//! little later (its *delay*), and is received only if that radio was
//! listening to the whole of it, was not itself transmitting, the signal was
//! strong enough and stood far enough above everything else on the channel,
//! and no byte was damaged. Otherwise the trace says which of these failed.
//!
//! # A collision, drawn
//!
//! ```text
//!   A  |------ frame ------|
//!   C          |------ frame ------|
//!   B        hears both; neither stands above the other: both lost
//! ```
//!
//! A and C may be unable to hear each other (a *hidden node*), so both find
//! the channel clear and collide at B. If A were much the stronger, B would
//! still receive A (*capture*). Neither needs special code: both fall out of
//! adding up power.
//!
//! # Driving it
//!
//! The air is a plain value. A test hands frames to it through a
//! [`port::FrameRadioPort`], moves time with [`Air::step`] or
//! [`Air::run_until`], and reads each device's events. No callbacks, no shared
//! state.
//!
//! ```
//! use coding_adventures_sim_air::port::{FrameRadioPort, RadioEvent};
//! use coding_adventures_sim_air::{Air, Channel, DeviceSpec, Limits, Link, Profile};
//!
//! let mut air = Air::new(7, Limits::default());
//! let a = air.add_device(DeviceSpec::radio(Profile::ieee802154())).unwrap();
//! let b = air.add_device(DeviceSpec::radio(Profile::ieee802154())).unwrap();
//! air.set_link(a, b, Some(Link { loss_cdb: 6000, delay_ns: 100 })).unwrap();
//! let channel = Channel::ieee802154(15);
//! air.port(a).set_channel(channel).unwrap();
//! air.port(b).set_channel(channel).unwrap();
//!
//! air.port(a).transmit(b"hello").unwrap();
//! air.run_until(1_000_000).unwrap();
//!
//! let mut buf = [0; 127];
//! let event = air.port(b).next_event(&mut buf).unwrap();
//! assert!(matches!(event, Some(RadioEvent::Received { len: 5, .. })));
//! ```

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// A deliberate defect, for the unit tests: `false` in every build but theirs.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

mod air;
mod clock;
mod draw;
mod error;
mod fault;
mod phy;
pub mod port;
mod power;
mod table;
mod trace;

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod scenario_tests;

#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

pub use air::{Air, DeviceId, DeviceSpec, Limits, Link};
pub use error::{AirError, Limit};
pub use fault::{Action, Effect, Rule, RuleId, Until};
pub use phy::{Airtime, Channel, Pattern, Profile};
pub use trace::{encode_trace, Fault, Reason, Record, TraceEvent, World};
