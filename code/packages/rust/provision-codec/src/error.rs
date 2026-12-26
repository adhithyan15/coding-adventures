//! The errors and warnings of PRV00 section 12, and their numbers on the wire
//! (section 20.3).
//!
//! ```text
//!   0x01xx protocol   0x02xx network   0x03xx platform   0x04xx flow
//! ```
//!
//! `Timeout(Response)` has no number on the wire: it is what an installer
//! concludes by itself when no answer comes, and no message may carry it.
//!
//! No variant carries an SSID, a passphrase, a code, a key or received bytes.

use core::fmt;

use crate::values::assigned;

/// What a decoder or encoder of this crate refuses with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    /// The bytes or the value break a rule of the format.
    Malformed,
    /// A message would be longer than [`crate::MAX_MESSAGE_LEN`].
    TooLarge,
    /// The buffer given to an encoder is too small. Nothing was sent anywhere,
    /// so this is a mistake of the caller and not a protocol error.
    BufferTooSmall,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "provisioning record: malformed",
            Self::TooLarge => "provisioning record: too large",
            Self::BufferTooSmall => "provisioning record: buffer too small",
        })
    }
}

impl core::error::Error for CodecError {}

/// What a wait was for, in [`ProvisionError::Timeout`]: the join stages of
/// section 9, the answer to a request (PF-T2) and the commit fail-safe. The
/// numbers are those of section 20.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutStage {
    /// Associating with the access point.
    Associate = 1,
    /// The network's key handshake.
    KeyHandshake = 2,
    /// Getting an address.
    Address = 3,
    /// Reaching the gateway.
    Gateway = 4,
    /// Resolving a name.
    Dns = 5,
    /// Reaching beyond the network.
    Reachability = 6,
    /// The answer to a request. Never sent.
    Response = 7,
    /// The commit fail-safe.
    Commit = 8,
}

/// Every error of section 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names are the specification's and say what they are.
pub enum ProvisionError {
    // Protocol.
    UnsupportedVersion,
    UnsupportedSuite,
    Malformed,
    TooLarge,
    NotArmed,
    Busy,
    RateLimited,
    AuthFailed,
    ReplayDetected,
    SessionExpired,
    Conflict,
    NotReady,
    AlreadyCommitted,
    NotCurrent,
    // Network.
    NetworkNotFound,
    WrongCredentials,
    SecurityModeUnsupported,
    ApRejected,
    ApCapacity,
    WeakSignal,
    AddressTimeout,
    AddressRefused,
    AddressConflict,
    NoGateway,
    DnsFailed,
    Unreachable,
    LinkLost,
    // Platform.
    StorageFailed,
    StorageCorrupt,
    StorageFull,
    RadioFault,
    EntropyFailed,
    ClockFault,
    Internal,
    // Flow.
    Cancelled,
    Timeout(TimeoutStage),
}

/// Every error that can be sent, with its number (section 20.3).
const SENDABLE: [(u16, ProvisionError); 42] = {
    use ProvisionError as E;
    use TimeoutStage as T;
    [
        (0x0101, E::UnsupportedVersion),
        (0x0102, E::UnsupportedSuite),
        (0x0103, E::Malformed),
        (0x0104, E::TooLarge),
        (0x0105, E::NotArmed),
        (0x0106, E::Busy),
        (0x0107, E::RateLimited),
        (0x0108, E::AuthFailed),
        (0x0109, E::ReplayDetected),
        (0x010A, E::SessionExpired),
        (0x010B, E::Conflict),
        (0x010C, E::NotReady),
        (0x010D, E::AlreadyCommitted),
        (0x010E, E::NotCurrent),
        (0x0201, E::NetworkNotFound),
        (0x0202, E::WrongCredentials),
        (0x0203, E::SecurityModeUnsupported),
        (0x0204, E::ApRejected),
        (0x0205, E::ApCapacity),
        (0x0206, E::WeakSignal),
        (0x0207, E::AddressTimeout),
        (0x0208, E::AddressRefused),
        (0x0209, E::AddressConflict),
        (0x020A, E::NoGateway),
        (0x020B, E::DnsFailed),
        (0x020C, E::Unreachable),
        (0x020D, E::LinkLost),
        (0x0301, E::StorageFailed),
        (0x0302, E::StorageCorrupt),
        (0x0303, E::StorageFull),
        (0x0304, E::RadioFault),
        (0x0305, E::EntropyFailed),
        (0x0306, E::ClockFault),
        (0x0307, E::Internal),
        (0x0401, E::Cancelled),
        (0x0411, E::Timeout(T::Associate)),
        (0x0412, E::Timeout(T::KeyHandshake)),
        (0x0413, E::Timeout(T::Address)),
        (0x0414, E::Timeout(T::Gateway)),
        (0x0415, E::Timeout(T::Dns)),
        (0x0416, E::Timeout(T::Reachability)),
        (0x0418, E::Timeout(T::Commit)),
    ]
};

/// The number `Timeout(Response)` would have. It is never on the wire.
const RESPONSE_TIMEOUT_CODE: u16 = 0x0417;

impl ProvisionError {
    /// The number on the wire, or `None` for `Timeout(Response)`.
    pub fn wire_code(self) -> Option<u16> {
        let found = SENDABLE.iter().find(|(_, error)| *error == self);
        match found {
            Some((code, _)) => Some(*code),
            None => flawed!(sends_a_response_timeout).then_some(RESPONSE_TIMEOUT_CODE),
        }
    }

    /// The error with this number. 0, 0x0417 and every unassigned number are
    /// refused.
    pub fn from_wire_code(code: u16) -> Result<Self, CodecError> {
        if code == RESPONSE_TIMEOUT_CODE && flawed!(sends_a_response_timeout) {
            return Ok(Self::Timeout(TimeoutStage::Response));
        }
        assigned(&SENDABLE, |(number, _)| number, code).map(|(_, error)| error)
    }
}

impl fmt::Display for ProvisionError {
    /// The name, for logs. Words for people are the caller's.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl core::error::Error for ProvisionError {}

impl From<CodecError> for ProvisionError {
    /// A buffer that is too small is a fault of the program, not of the peer.
    fn from(error: CodecError) -> Self {
        match error {
            CodecError::Malformed => Self::Malformed,
            CodecError::TooLarge => Self::TooLarge,
            CodecError::BufferTooSmall => Self::Internal,
        }
    }
}

/// The warnings of section 12. A warning is not a failure. The number is the
/// bit in [`crate::values::Warnings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Warning {
    NoInternet = 0,
    CaptivePortalSuspected = 1,
    WeakSignal = 2,
    RestoreFailed = 3,
}
