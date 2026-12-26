//! The two ports under [`crate::Joiner`]. **Provisional.**
//!
//! `StationPort` is RAD02 section 4's `WifiStation` cut down to what a join
//! needs; the RAD02 crates do not exist yet. `AddressPort` stands for an IP
//! stack or an operating system's addressing; no specification defines it.
//!
//! Two rules every implementation keeps:
//!
//! - `next_event` blocks no longer than `wait`.
//! - Once `leave` (or `release`) returns `Ok`, no event of an earlier request
//!   is delivered.

use mono_clock::Wait;

use crate::{Confidence, Credentials, NetworkError, ScanEntry, Security, Stage};

/// Why a lower port refused a call. No variant carries data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortError {
    /// Nothing was accepted; try again.
    Busy,
    /// The epoch ended: reset, crash or removal. Every later call fails.
    Disconnected,
    /// Anything else.
    Failed,
}

/// The security a join actually got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Negotiated {
    /// The driver knows.
    Known {
        /// The level.
        security: Security,
        /// Whether management frames are protected.
        protected_management: bool,
    },
    /// It does not, so the join is refused.
    Unknown,
}

/// What the radio has to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationEvent {
    /// One network of a scan.
    ScanEntry(ScanEntry),
    /// The scan ended; `false` if it failed.
    ScanDone(bool),
    /// Associated; the key handshake begins. A driver that cannot say this
    /// leaves it out.
    Associated,
    /// The join succeeded.
    Joined {
        /// What was negotiated.
        negotiated: Negotiated,
        /// Whether the signal is weak.
        weak_signal: bool,
    },
    /// The join failed.
    JoinFailed {
        /// Why.
        reason: NetworkError,
        /// How sure.
        confidence: Confidence,
    },
    /// The joined network is gone.
    Left,
}

/// The radio.
pub trait StationPort {
    /// Start a scan.
    fn scan(&mut self) -> Result<(), PortError>;
    /// Start a join at `candidate.security()` or higher, never lower. `Ok`
    /// means accepted; one `Joined` or `JoinFailed` follows. Nothing is kept
    /// by the driver or the system.
    fn join(&mut self, candidate: &Credentials) -> Result<(), PortError>;
    /// Leave, and cancel any scan or join.
    fn leave(&mut self) -> Result<(), PortError>;
    /// The next event, if any.
    fn next_event(&mut self, wait: Wait) -> Result<Option<StationEvent>, PortError>;
}

/// How an address step ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    /// It works.
    Passed,
    /// It does not.
    Failed,
    /// The address request was refused.
    Refused,
    /// The address is taken.
    Conflict,
    /// Something else answered: a captive portal.
    Captive,
}

/// What the IP stack has to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressEvent {
    /// The step asked for ended.
    Done(Stage, ProbeResult),
    /// A step that had passed no longer does.
    Regressed(Stage),
}

/// Addressing and reachability over the joined link.
pub trait AddressPort {
    /// Start `Address`, `Gateway`, `Dns` or `Reachability`. Started again on a
    /// configured link, it tests afresh (for `Address`, that it is still held).
    fn start(&mut self, stage: Stage) -> Result<(), PortError>;
    /// Give up the address and cancel any step. An error means it may still be
    /// configured.
    fn release(&mut self) -> Result<(), PortError>;
    /// The next event, if any.
    fn next_event(&mut self, wait: Wait) -> Result<Option<AddressEvent>, PortError>;
}
