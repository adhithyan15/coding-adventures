//! The numbered values of PRV00 section 20, the wire registry.
//!
//! Every enumeration here has exactly the values the registry assigns, and
//! every bit set exactly its bits. Anything else is **reserved**: it is refused
//! with [`CodecError::Malformed`], never read as some other value and never
//! taken for a default (PRV-P46). Errors and warnings are [`crate::ProvisionError`] and [`crate::Warning`].
//!
//! ```text
//!   byte on the wire --> from_wire --> a named value        (assigned)
//!                                 \--> Err(Malformed)       (reserved)
//! ```

use crate::{CodecError, Warning};

/// The value of `all` whose number is `value`; a reserved number is refused.
pub(crate) fn assigned<T: Copy, N: PartialEq>(
    all: &[T],
    number: impl Fn(T) -> N,
    value: N,
) -> Result<T, CodecError> {
    let found = all.iter().copied().find(|&v| number(v) == value);
    // The defect of PRV-P46: a reserved number taken for the first value.
    let found = match found {
        None if flawed!(reads_reserved_as_default) => all.first().copied(),
        other => other,
    };
    found.ok_or(CodecError::Malformed)
}

/// Whether `bits` sets nothing outside `known`.
fn only(bits: u32, known: u32) -> Result<(), CodecError> {
    match (bits & !known == 0) | flawed!(ignores_reserved_bits) {
        true => Ok(()),
        false => Err(CodecError::Malformed),
    }
}

/// Which kind of setup code the device has (`HelloReply`, section 20.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeClass {
    /// One code for the life of the device.
    Static = 1,
    /// A new code for each arming.
    PerArming = 2,
}

impl CodeClass {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        assigned(&[Self::Static, Self::PerArming], |v| v as u8, value)
    }
}

/// The kind of link (sections 3.1 and 20.2). Both ends bind it into the key
/// exchange, so it must be the same number on both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportId {
    /// A serial cable.
    Serial = 1,
    /// Bluetooth LE GATT.
    BleGatt = 2,
    /// HTTP over a temporary access point.
    SoftApHttp = 3,
}

impl TransportId {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        assigned(
            &[Self::Serial, Self::BleGatt, Self::SoftApHttp],
            |v| v as u8,
            value,
        )
    }
}

/// The state of the device's network (`Info`, section 20.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkState {
    /// No committed credentials.
    NoCredentials = 1,
    /// Committed and connected.
    Connected = 2,
    /// Committed and not connected.
    NotConnected = 3,
    /// A trial is in progress.
    Trial = 4,
    /// The store is faulty.
    StorageFault = 5,
}

impl NetworkState {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        let all = [
            Self::NoCredentials,
            Self::Connected,
            Self::NotConnected,
            Self::Trial,
            Self::StorageFault,
        ];
        assigned(&all, |v| v as u8, value)
    }
}

/// Where a scan stands (`ScanPage`, section 20.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanState {
    /// Still looking.
    Running = 1,
    /// Finished; pages can be read.
    Done = 2,
    /// The scan failed.
    Failed = 3,
}

impl ScanState {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        assigned(
            &[Self::Running, Self::Done, Self::Failed],
            |v| v as u8,
            value,
        )
    }
}

/// The security a scanned network offers (section 20.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanSecurity {
    /// No passphrase.
    Open = 0,
    /// WPA2-Personal.
    Wpa2Personal = 1,
    /// WPA3-Personal.
    Wpa3Personal = 2,
    /// Something else. For display only: it cannot be asked for.
    Other = 3,
}

impl ScanSecurity {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        let all = [
            Self::Open,
            Self::Wpa2Personal,
            Self::Wpa3Personal,
            Self::Other,
        ];
        assigned(&all, |v| v as u8, value)
    }
}

/// Where an attempt stands (`Status`, section 20.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The device knows nothing of this attempt.
    Unknown = 1,
    /// Held, not yet tried.
    Staged = 2,
    /// Being tried, or being rolled back.
    Trying = 3,
    /// Joined; waiting to be told to keep it.
    AwaitingCommit = 4,
    /// Kept.
    Committed = 5,
    /// Undone.
    RolledBack = 6,
}

impl Phase {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        let all = [
            Self::Unknown,
            Self::Staged,
            Self::Trying,
            Self::AwaitingCommit,
            Self::Committed,
            Self::RolledBack,
        ];
        assigned(&all, |v| v as u8, value)
    }
}

/// A stage of joining a network (section 20.3, stages 1 to 6). In `Status` the
/// number 0 means none, which is `Option::None` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinStage {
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
}

impl JoinStage {
    /// Read the number; 0 is not a stage.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        let all = [
            Self::Associate,
            Self::KeyHandshake,
            Self::Address,
            Self::Gateway,
            Self::Dns,
            Self::Reachability,
        ];
        assigned(&all, |v| v as u8, value)
    }
}

/// How sure the device is of the error it gives (section 20.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailConfidence {
    /// There is no error.
    None = 0,
    /// The device raised it itself, or was told.
    Reported = 1,
    /// The device worked it out.
    Inferred = 2,
}

impl DetailConfidence {
    /// Read the number.
    pub fn from_wire(value: u8) -> Result<Self, CodecError> {
        assigned(
            &[Self::None, Self::Reported, Self::Inferred],
            |v| v as u8,
            value,
        )
    }
}

/// Something a device can do (`Info`, section 20.4). The number is the bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// Joins WPA2 networks.
    Wpa2 = 0,
    /// Joins WPA3 networks.
    Wpa3 = 1,
    /// Joins hidden networks.
    Hidden = 2,
    /// Can scan.
    Scan = 3,
    /// Can identify itself.
    Identify = 4,
}

/// A check the installer requires before the network is kept (section 20.6).
/// The number is the bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredCheck {
    /// The gateway answers.
    Gateway = 0,
    /// A name resolves.
    Dns = 1,
    /// Something beyond the network answers.
    Reachability = 2,
}

/// The capability bits of `Info`. Bits 5 to 31 are reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities(u32);

impl Capabilities {
    const KNOWN: u32 = 0x1f;

    /// Check the bits read from the wire.
    pub fn from_bits(bits: u32) -> Result<Self, CodecError> {
        only(bits, Self::KNOWN)?;
        Ok(Self(bits))
    }

    /// The bits for the wire.
    pub fn bits(self) -> u32 {
        self.0
    }

    /// These and one more.
    #[must_use]
    pub fn with(self, capability: Capability) -> Self {
        Self(self.0 | 1 << capability as u32)
    }

    /// Whether the device can do this.
    pub fn contains(self, capability: Capability) -> bool {
        self.0 & (1 << capability as u32) != 0
    }
}

/// The required checks of `SetCredentials`. Bits 3 to 7 are reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequiredChecks(u8);

impl RequiredChecks {
    /// Only what is always required: association, keys and an address.
    pub const NONE: Self = Self(0);
    const KNOWN: u8 = 0x07;

    /// Check the byte read from the wire.
    pub fn from_bits(bits: u8) -> Result<Self, CodecError> {
        only(bits.into(), Self::KNOWN.into())?;
        Ok(Self(bits))
    }

    /// The byte for the wire.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// These and one more.
    #[must_use]
    pub fn with(self, check: RequiredCheck) -> Self {
        Self(self.0 | 1 << check as u8)
    }

    /// Whether this check is required.
    pub fn contains(self, check: RequiredCheck) -> bool {
        self.0 & (1 << check as u8) != 0
    }
}

/// The warnings of `Status`. Bits 4 to 15 are reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Warnings(u16);

impl Warnings {
    const KNOWN: u16 = 0x0f;

    /// Check the bits read from the wire.
    pub fn from_bits(bits: u16) -> Result<Self, CodecError> {
        only(bits.into(), Self::KNOWN.into())?;
        Ok(Self(bits))
    }

    /// The bits for the wire.
    pub fn bits(self) -> u16 {
        self.0
    }

    /// These and one more.
    #[must_use]
    pub fn with(self, warning: Warning) -> Self {
        Self(self.0 | 1 << warning as u16)
    }

    /// Whether the device warns of this.
    pub fn contains(self, warning: Warning) -> bool {
        self.0 & (1 << warning as u16) != 0
    }
}
