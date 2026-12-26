//! The values of the port. Every number is PRV00 section 20's.

use core::fmt;

use coding_adventures_zeroize::Zeroizing;

/// The **minimum** a join may use (PRV00 5.5), weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Security {
    /// No protection.
    Open = 0,
    /// WPA2 with a passphrase.
    Wpa2Personal = 1,
    /// WPA3 with a passphrase.
    Wpa3Personal = 2,
}

/// What a scan says a network offers (PRV00 20.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanSecurity {
    /// No protection.
    Open = 0,
    /// WPA2-Personal.
    Wpa2Personal = 1,
    /// WPA3-Personal.
    Wpa3Personal = 2,
    /// Something this protocol cannot join. For display only.
    Other = 3,
}

/// A network name: 0 to 32 bytes, not text. `Debug` shows only its length.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ssid {
    bytes: [u8; 32],
    len: u8,
}

impl Ssid {
    /// `None` if longer than 32 bytes.
    pub fn new(name: &[u8]) -> Option<Self> {
        let mut bytes = [0; 32];
        bytes.get_mut(..name.len())?.copy_from_slice(name);
        Some(Self {
            bytes,
            len: name.len() as u8,
        })
    }

    /// The name.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl fmt::Debug for Ssid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ssid({} bytes)", self.len)
    }
}

/// Why a port method was refused. No variant carries data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// Something else is in progress, or events must be read first.
    Busy,
    /// Credentials that break PRV00 5.5.
    Malformed,
    /// There is no joined network to check.
    NotReady,
    /// The IP stack did not give up the old address. Nothing new is joined
    /// until it has.
    Internal,
    /// The radio is gone or failed. A new one must be given.
    RadioFault,
}

impl JoinError {
    /// PRV00 20.3.
    pub fn code(self) -> u16 {
        match self {
            Self::Malformed => 0x0103,
            Self::Busy => 0x0106,
            Self::NotReady => 0x010C,
            Self::RadioFault => 0x0304,
            Self::Internal => 0x0307,
        }
    }
}

impl fmt::Display for JoinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "network join: {self:?}")
    }
}

impl core::error::Error for JoinError {}

/// A network and its secret, valid by PRV00 5.5. The passphrase is wiped when
/// dropped and never printed.
pub struct Credentials {
    ssid: Ssid,
    security: Security,
    passphrase: Zeroizing<[u8; 64]>,
    len: u8,
    hidden: bool,
}

impl Credentials {
    /// SSID of 1 to 32 bytes. `Open` takes an empty passphrase; the others 8
    /// to 63 printable ASCII bytes, or for WPA2 exactly 64 hexadecimal digits.
    pub fn new(
        ssid: &[u8],
        security: Security,
        passphrase: &[u8],
        hidden: bool,
    ) -> Result<Self, JoinError> {
        let printable = passphrase.iter().all(|b| (0x20..=0x7e).contains(b));
        let secret_ok = match (security, passphrase.len()) {
            (Security::Open, n) => n == 0,
            (_, 8..=63) => printable,
            (Security::Wpa2Personal, 64) => passphrase.iter().all(u8::is_ascii_hexdigit),
            _ => false,
        };
        let name = Ssid::new(ssid).filter(|_| !ssid.is_empty());
        let (Some(ssid), true) = (name, secret_ok) else {
            return Err(JoinError::Malformed);
        };
        let mut kept = Zeroizing::new([0; 64]);
        kept[..passphrase.len()].copy_from_slice(passphrase);
        Ok(Self {
            ssid,
            security,
            passphrase: kept,
            len: passphrase.len() as u8,
            hidden,
        })
    }

    /// The network name.
    pub fn ssid(&self) -> &Ssid {
        &self.ssid
    }

    /// The minimum security.
    pub fn security(&self) -> Security {
        self.security
    }

    /// The secret. Pass it on as a value; never print or store it.
    pub fn passphrase(&self) -> &[u8] {
        &self.passphrase[..usize::from(self.len)]
    }

    /// Whether the network must be probed for by name.
    pub fn hidden(&self) -> bool {
        self.hidden
    }
}

impl Clone for Credentials {
    fn clone(&self) -> Self {
        let mut passphrase = Zeroizing::new([0; 64]);
        passphrase.copy_from_slice(&self.passphrase[..]);
        Self {
            passphrase,
            ssid: self.ssid,
            security: self.security,
            len: self.len,
            hidden: self.hidden,
        }
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(prints_secret) {
            return write!(f, "{:?}", self.passphrase());
        }
        write!(f, "Credentials({:?}, {:?})", self.ssid, self.security)
    }
}

/// The required checks (PRV00 20.6). Association, key handshake and an address
/// are always required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checks(u8);

impl Checks {
    /// Only what is always required.
    pub const NONE: Self = Self(0);
    /// The gateway answers.
    pub const GATEWAY: Self = Self(1);
    /// Names resolve.
    pub const DNS: Self = Self(2);
    /// The internet is reachable.
    pub const REACHABILITY: Self = Self(4);

    /// From the wire. Bits 3 to 7 are reserved and refused.
    pub fn from_byte(byte: u8) -> Result<Self, JoinError> {
        match byte & !7 == 0 || flawed!(reserved_bits_ignored) {
            true => Ok(Self(byte)),
            false => Err(JoinError::Malformed),
        }
    }

    /// Both sets.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The wire byte.
    pub const fn byte(self) -> u8 {
        self.0
    }

    pub(crate) fn requires(self, stage: Stage) -> bool {
        match stage {
            Stage::Gateway => self.0 & 1 != 0,
            Stage::Dns => self.0 & 2 != 0,
            Stage::Reachability => self.0 & 4 != 0,
            Stage::Associate | Stage::KeyHandshake | Stage::Address => true,
        }
    }
}

/// The stages of a join, in order (PRV00 20.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Finding and associating.
    Associate = 1,
    /// Proving the passphrase.
    KeyHandshake = 2,
    /// Getting an address.
    Address = 3,
    /// Reaching the gateway.
    Gateway = 4,
    /// Resolving a name.
    Dns = 5,
    /// Reaching beyond.
    Reachability = 6,
}

impl Stage {
    /// PRV00 8.4, in seconds.
    pub const fn limit_seconds(self) -> u64 {
        match self {
            Self::Associate => 15,
            Self::KeyHandshake => 10,
            Self::Address => 20,
            Self::Gateway => 5,
            Self::Dns | Self::Reachability => 10,
        }
    }
}

/// The network errors (PRV00 12, 20.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkError {
    /// No such network in range.
    NetworkNotFound = 0x0201,
    /// The passphrase was not accepted.
    WrongCredentials = 0x0202,
    /// The security offered is below the minimum, unknown or unprotected.
    SecurityModeUnsupported = 0x0203,
    /// The access point refused.
    ApRejected = 0x0204,
    /// The access point is full.
    ApCapacity = 0x0205,
    /// The signal is too weak.
    WeakSignal = 0x0206,
    /// No address was offered in time.
    AddressTimeout = 0x0207,
    /// The address request was refused.
    AddressRefused = 0x0208,
    /// The address is in use.
    AddressConflict = 0x0209,
    /// No gateway answers.
    NoGateway = 0x020A,
    /// Names do not resolve.
    DnsFailed = 0x020B,
    /// Nothing beyond the network answers.
    Unreachable = 0x020C,
    /// The link went away.
    LinkLost = 0x020D,
}

/// Why a join ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// A network cause.
    Network(NetworkError),
    /// The radio failed or was reset.
    RadioFault,
    /// The IP stack failed.
    Internal,
    /// Given up because something else was asked.
    Cancelled,
    /// A stage ran out of time with no more exact cause.
    Timeout(Stage),
}

impl ErrorCode {
    /// PRV00 20.3.
    pub fn code(self) -> u16 {
        match self {
            Self::Network(error) => error as u16,
            Self::RadioFault => 0x0304,
            Self::Internal => 0x0307,
            Self::Cancelled => 0x0401,
            Self::Timeout(stage) => 0x0410 + stage as u16,
        }
    }
}

/// How sure the error is (PRV00 20.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// The device or the network said so.
    Reported = 1,
    /// Concluded, for example a wrong passphrase from a silent handshake.
    Inferred = 2,
}

/// PRV00 20.7's warning bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Warnings(u16);

impl Warnings {
    /// None.
    pub const NONE: Self = Self(0);
    /// Nothing beyond the network answered.
    pub const NO_INTERNET: Self = Self(1);
    /// Something answers in place of what was asked.
    pub const CAPTIVE_PORTAL_SUSPECTED: Self = Self(2);
    /// The signal is weak.
    pub const WEAK_SIGNAL: Self = Self(4);
    /// The old network could not be restored.
    pub const RESTORE_FAILED: Self = Self(8);

    /// Both sets.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether all of `other` is set.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The wire value.
    pub const fn bits(self) -> u16 {
        self.0
    }
}

/// A join that did not succeed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinFailure {
    /// The cause.
    pub error: ErrorCode,
    /// The stage it was in.
    pub stage: Stage,
    /// How sure.
    pub confidence: Confidence,
    /// What was noticed on the way.
    pub warnings: Warnings,
}

/// A network seen by a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanEntry {
    /// Its name; empty if hidden.
    pub ssid: Ssid,
    /// What it offers.
    pub security: ScanSecurity,
    /// Signal in dBm.
    pub signal: i8,
}

/// PRV00 20.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanState {
    /// Still looking.
    Running = 1,
    /// Finished.
    Done = 2,
    /// Gave up.
    Failed = 3,
}

/// PRV00 20.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkState {
    /// Nothing is committed.
    NoCredentials = 1,
    /// Committed and connected.
    Connected = 2,
    /// Committed and not connected.
    NotConnected = 3,
    /// A candidate is being tried.
    Trial = 4,
    /// The store cannot be read.
    StorageFault = 5,
}

/// The one state to report: a storage fault before the others, then a trial.
pub fn network_state(
    storage_fault: bool,
    trial: bool,
    committed: bool,
    connected: bool,
) -> NetworkState {
    match (storage_fault, trial, committed, connected) {
        (true, ..) => NetworkState::StorageFault,
        (_, true, ..) => NetworkState::Trial,
        (_, _, false, _) => NetworkState::NoCredentials,
        (_, _, true, true) => NetworkState::Connected,
        (_, _, true, false) => NetworkState::NotConnected,
    }
}

/// What the port has to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinEvent {
    /// A network the scan found.
    ScanEntry(ScanEntry),
    /// The scan ended, `Done` or `Failed`.
    ScanDone(ScanState),
    /// A stage of a candidate's join began.
    Stage(Stage),
    /// The candidate passed every required check.
    Joined {
        /// The security actually negotiated.
        security: Security,
        /// What did not pass but was not required.
        warnings: Warnings,
    },
    /// The candidate failed. The link is down.
    Failed(JoinFailure),
    /// A joined network went away or a required check stopped passing.
    Lost(JoinFailure),
    /// The committed network is joined again, or there was none to join.
    Restored,
    /// It could not be; it is being retried. Carries `RestoreFailed`.
    RestoreFailed(JoinFailure),
    /// The end of a [`crate::NetworkJoin::recheck`]. `Ok` only if the link
    /// held and every required check passed again.
    Rechecked(Result<(), JoinFailure>),
}
