//! The errors of PRV00 section 12.
//!
//! They are named here and **not numbered**: the specification says errors are
//! numbers on the wire and gives no number. A field that carries one is a raw
//! `u16` until it does.
//!
//! No variant carries an SSID, a passphrase, a code, a key or received bytes.

use core::fmt;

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
/// section 9, and the answer to a request (PF-T2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutStage {
    /// The answer to a request.
    Response,
    /// Associating with the access point.
    Associate,
    /// The network's key handshake.
    KeyHandshake,
    /// Getting an address.
    Address,
    /// Reaching the gateway.
    Gateway,
    /// Resolving a name.
    Dns,
    /// Reaching beyond the network.
    Reachability,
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

/// The warnings of section 12. A warning is not a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Warning {
    NoInternet,
    CaptivePortalSuspected,
    WeakSignal,
    RestoreFailed,
}
