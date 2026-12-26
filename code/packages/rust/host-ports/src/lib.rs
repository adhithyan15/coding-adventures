//! # host-ports
//!
//! What a platform has to supply so the shared core can run on it
//! (spec PRN32 section 5).
//!
//! ## Six ports and nothing else
//!
//! ```text
//!                      ┌──────────── shared core ────────────┐
//!                      └──┬──────┬──────┬──────┬──────┬──────┬┘
//!                         1      2      3      4      5      6
//!                       bytes  HTTP  secrets journal time  hardware
//!                                                   +random  facts
//! ```
//!
//! | # | Port | Traits |
//! |---|------|--------|
//! | 1 | bytes to the printer | [`ByteLink`], [`Connector`] (from `device-link`) |
//! | 2 | one request, one bounded reply | [`HttpTransport`] |
//! | 3 | the pairing token, the box key seed | [`SecretStore`] |
//! | 4 | an append-only durable log | [`JournalStore`] |
//! | 5 | time and randomness | [`Clock`], [`Pacer`], [`WallClock`], [`Entropy`] |
//! | 6 | facts about the machine | [`HardwareFacts`] |
//!
//! A port is a socket in a wall: the appliance does not care who built the
//! power station, only that the two pins carry what was promised. Logging is
//! not a port (the core emits events) and camera pixels are not a port (a
//! frame arrives as a command).
//!
//! ## Two forms of every call
//!
//! A host that may block implements the trait. A host that may not (a browser)
//! receives the same call as data, a [`effect::PortRequest`], and sends back a
//! [`effect::PortResult`]. [`effect::run_blocking`] turns requests into trait
//! calls, so a machine cannot tell which kind of host it is on.
//!
//! ## Keeping fakes honest
//!
//! The `fake` feature has one faulty in-memory implementation of every port.
//! The `conformance` feature has one suite per port, run against the fakes
//! here and against each real adapter, so a fake cannot drift from what hosts
//! do.
//!
//! The crate does no I/O, reads no clock and draws no randomness.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

/// A deliberate defect, named in `flaws.rs`, that the unit tests switch on to
/// show that a property would notice it. Outside `cfg(test)` it is `false`.
// Some defects live in the fakes, which a build may leave out.
#[allow(unused_macros)]
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
extern crate std;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod clocks;
pub mod effect;
mod facts;
mod http;
mod journal;
mod secret;

#[cfg(feature = "fake")]
pub mod fake;

#[cfg(feature = "conformance")]
pub mod conformance;

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;

// Port 1 is `device-link`, unchanged.
pub use device_link::{
    ByteLink, ConnectError, Connector, Delivery, Direction, Duplex, LinkError, LinkProperties,
    Progress, WriteError,
};
pub use mono_clock::{Ticks, Wait};

pub use clocks::{Clock, Entropy, EntropyError, Pacer, WallClock};
pub use facts::{
    BoundedText, DeviceFacts, DeviceIdBytes, FactsError, HardwareFacts, Interface, StatusBytes,
    UsbFacts, MAX_DEVICE_ID_ANSWER, MAX_STATUS_BYTES,
};
pub use http::{HttpError, HttpRequest, HttpResponse, HttpTransport, Method};
pub use journal::{JournalError, JournalStore};
pub use secret::{Secret, SecretError, SecretStore, Slot};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(all(doctest, feature = "fake"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
