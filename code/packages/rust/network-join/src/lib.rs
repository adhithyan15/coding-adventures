//! Joining a network (PRV00 section 9): scan, associate, handshake, address,
//! gateway, DNS and reachability, each a *stage* with its own deadline and a
//! typed failure.
//!
//! ```text
//!   provisioning machine
//!          |  NetworkJoin          (PRV00 section 9)
//!       Joiner                     stages, deadlines, security floor, retries
//!        /     \
//!  StationPort  AddressPort        (provisional: radio, and IP stack)
//! ```
//!
//! [`Joiner`] is the whole logic and is `no_std` with no allocation. It touches
//! no radio, socket or operating system: two injected ports do, and an injected
//! clock tells it the time. It never sleeps and starts nothing on its own; it
//! advances when [`NetworkJoin::next_event`] is called.
//!
//! # One join, drawn
//!
//! ```text
//!   begin -> Associate -> KeyHandshake -> [security checked] -> Address
//!                                              |                  |
//!                                      too weak: leave,      Gateway -> Dns -> Reachability
//!                                      no frame passes                              |
//!                                                                        Joined or Failed
//! ```
//!
//! Every accepted join ends in exactly one [`JoinEvent::Joined`] or
//! [`JoinEvent::Failed`], also when the radio is replaced under it. A deadline
//! is judged before any answer is read, so time that jumps forward only makes
//! things expire.
//!
//! ```
//! use coding_adventures_network_join::fake::{Access, FakeAddress, FakeStation};
//! use coding_adventures_network_join::*;
//! use mono_clock::{MonoClock, SimClock, Wait};
//!
//! let clock = SimClock::new();
//! let mut station = FakeStation::new(clock.clone());
//! station.add(Access::new(b"lab", Security::Wpa2Personal, b"correct horse"));
//! let mut join = Joiner::new(station, FakeAddress::new(clock.clone()), clock.clone());
//!
//! let wanted = Credentials::new(b"lab", Security::Wpa2Personal, b"correct horse", false)?;
//! join.begin(&wanted, Checks::NONE)?;
//! let outcome = loop {
//!     match join.next_event(Wait::NoWait)? {
//!         Some(JoinEvent::Joined { .. }) => break true,
//!         Some(JoinEvent::Failed(_)) => break false,
//!         _ => clock.advance(core::time::Duration::from_millis(10)),
//!     }
//! };
//! assert!(outcome);
//! # Ok::<(), JoinError>(())
//! ```

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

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

mod engine;
pub mod fake;
mod port;
mod types;

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod scenario_tests;

#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

pub use engine::Joiner;
pub use port::{
    AddressEvent, AddressPort, Negotiated, PortError, ProbeResult, StationEvent, StationPort,
};
pub use types::{
    network_state, Checks, Confidence, Credentials, ErrorCode, JoinError, JoinEvent, JoinFailure,
    NetworkError, NetworkState, ScanEntry, ScanSecurity, ScanState, Security, Ssid, Stage,
    Warnings,
};

use mono_clock::Wait;

/// PRV00 section 9. Nothing here blocks past `wait`.
pub trait NetworkJoin {
    /// Start a scan. Its entries and one [`JoinEvent::ScanDone`] follow.
    fn start_scan(&mut self) -> Result<(), JoinError>;
    /// Leave the present network and try `candidate`.
    fn begin(&mut self, candidate: &Credentials, checks: Checks) -> Result<(), JoinError>;
    /// Go back to the committed network, or to none. Ends in exactly one
    /// [`JoinEvent::Restored`] or [`JoinEvent::RestoreFailed`]; after a failure
    /// it is retried with back-off until something else is asked.
    fn restore(&mut self, committed: Option<&Credentials>) -> Result<(), JoinError>;
    /// Test the joined network again: the address and every required check,
    /// while the link holds (PRV-P41, before a commit). Ends in exactly one
    /// [`JoinEvent::Rechecked`]; after `Err` the link is down.
    fn recheck(&mut self) -> Result<(), JoinError>;
    /// Stop everything and leave. A join still in progress ends as cancelled.
    fn leave(&mut self) -> Result<(), JoinError>;
    /// The next event, if there is one now.
    fn next_event(&mut self, wait: Wait) -> Result<Option<JoinEvent>, JoinError>;
}
