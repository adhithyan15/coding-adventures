//! What happened, in order (RAD01 section 8).
//!
//! The encoding is binary, little-endian and fixed in shape, so two runs can be
//! compared byte for byte:
//!
//! ```text
//!   "SAIR" | version u16 | 0 u16 | seed u64 | count u32
//!   then each record:
//!   at u64 | sequence u64 | device u16 | kind u8 | detail u8 |
//!   center kHz u32 | rssi i32 | length u32 | bytes
//! ```
//!
//! A trace holds every frame: treat one made with real keys as a secret.

use alloc::vec::Vec;

/// The version of the encoding.
const VERSION: u16 = 1;
/// Bytes of a record before its frame.
pub(crate) const RECORD_LEN: usize = 32;

/// Why a radio in range did not get a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Not on the channel for the whole frame.
    NotListening = 1,
    /// It was itself sending.
    Deaf = 2,
    /// Below its sensitivity.
    TooWeak = 3,
    /// Something else on the channel was too strong.
    Collision = 4,
    /// A byte was damaged.
    BitErrors = 5,
    /// The two are partitioned.
    Partitioned = 6,
    /// A fault rule dropped it.
    Injected = 7,
    /// The receiver's queue was full.
    Overflow = 8,
}

/// A recorded change to a frame or its handing over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// A rule delayed it.
    Delay = 1,
    /// A rule copied it.
    Copies = 2,
    /// A rule held it back.
    Reorder = 3,
    /// A rule flipped a bit.
    FlipBit = 4,
    /// A rule cut it short.
    Truncate = 5,
    /// The medium damaged bytes, and the radio accepts a bad check sequence.
    BitErrors = 6,
}

/// A scripted change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum World {
    /// A partition began.
    Partition = 1,
    /// It ended.
    Heal = 2,
    /// A rule ended.
    Clear = 3,
    /// A link changed.
    Link = 4,
    /// A radio was tuned or switched off.
    Listen = 5,
    /// A clock jumped.
    Jump = 6,
    /// A drift changed.
    Drift = 7,
}

/// What a record says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceEvent {
    /// A frame went on the air.
    Tx,
    /// A radio was handed it.
    Rx,
    /// A radio in range was not, and why.
    Lost(Reason),
    /// Something was done to it.
    Fault(Fault),
    /// The world changed.
    World(World),
}

impl TraceEvent {
    fn code(self) -> [u8; 2] {
        match self {
            Self::Tx => [1, 0],
            Self::Rx => [2, 0],
            Self::Lost(reason) => [3, reason as u8],
            Self::Fault(fault) => [4, fault as u8],
            Self::World(world) => [5, world as u8],
        }
    }
}

/// One record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Air time, nanoseconds.
    pub at: u64,
    /// The transmission's number; 0 for a world change.
    pub sequence: u64,
    /// The sender of a `Tx`, else the radio concerned.
    pub device: u16,
    /// What happened.
    pub event: TraceEvent,
    /// The frame's channel; 0 for a world change.
    pub center_khz: u32,
    /// The received level, in hundredths of a dBm.
    pub rssi: Option<i32>,
    /// The frame, for `Tx` and `Rx`.
    pub bytes: Vec<u8>,
}

/// The canonical bytes of a run's trace.
pub fn encode_trace(seed: u64, records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"SAIR");
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out.extend_from_slice(&seed.to_le_bytes());
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for r in records {
        out.extend_from_slice(&r.at.to_le_bytes());
        out.extend_from_slice(&r.sequence.to_le_bytes());
        out.extend_from_slice(&r.device.to_le_bytes());
        out.extend_from_slice(&r.event.code());
        out.extend_from_slice(&r.center_khz.to_le_bytes());
        out.extend_from_slice(&r.rssi.unwrap_or(i32::MIN).to_le_bytes());
        out.extend_from_slice(&(r.bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&r.bytes);
    }
    out
}
