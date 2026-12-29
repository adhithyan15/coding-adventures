//! The sans-I/O driver contract (BVM26 section 1, "Driver").
//!
//! A driver is a state machine. It never performs I/O: it returns the next
//! [`BusTransaction`] and is later told what came back.
//!
//! ```text
//!   begin(Open) -> Run(t1) -> resume(bytes) -> Run(t2) -> ... -> Opened
//!   begin(Read) -> Run(t)  -> resume(bytes) -> Done(reading)
//!                                           \-> Fail(kind)
//! ```
//!
//! No clock, no allocation, no host services: that is what lets one driver
//! serve every language and be tested by handing it bytes.

use crate::error::ErrorKind;
use crate::transaction::{BusTransaction, Bytes};
use board_vm_ir::features::FeatureSet;

/// What the caller wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Open,
    Read,
}

impl Request {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Read => "read",
        }
    }
}

/// What the last transaction returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxResult<'a> {
    /// It had no result and every step succeeded.
    None,
    /// The bytes read, exactly as many as asked for.
    Bytes(&'a [u8]),
    /// The poll at this step index gave up.
    GaveUp(u8),
}

/// What happens next.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Step {
    /// Run this and call `resume` with the result.
    Run(BusTransaction),
    /// `open` finished.
    Opened,
    /// `read` finished.
    Done(Reading),
    /// It failed.
    Fail(Fault),
}

/// A driver's failure; the executor adds where it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub kind: ErrorKind,
    pub detail: &'static str,
    /// The bytes the failing reading was made from, if any.
    pub raw: Option<Bytes>,
}

impl Fault {
    pub(crate) fn new(kind: ErrorKind, detail: &'static str) -> Self {
        Self {
            kind,
            detail,
            raw: None,
        }
    }

    pub(crate) fn with_raw(mut self, raw: &[u8]) -> Self {
        self.raw = Bytes::new(raw);
        self
    }
}

/// What a driver needs from a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Requirements {
    pub features: FeatureSet,
    /// The largest `bytes` value any transaction reads.
    pub max_read_bytes: u8,
    /// The largest module any of its transactions compiles to. The executor
    /// refuses at `open` a board that cannot take it, so no operation fails
    /// halfway for want of room. A test holds each driver to this number.
    pub max_module_bytes: u16,
}

/// One sensor's register map, arithmetic and transactions.
pub trait Driver {
    /// The name in errors: `bme280`.
    fn part(&self) -> &'static str;
    fn requirements(&self) -> Requirements;
    /// Start an operation, abandoning any unfinished one.
    fn begin(&mut self, request: Request) -> Step;
    /// Hand over the result of the transaction last returned.
    fn resume(&mut self, result: TxResult<'_>) -> Step;
}

/// One measured value: the number is `value / scale`, in `unit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    pub name: &'static str,
    pub unit: &'static str,
    pub scale: i32,
    pub value: i32,
}

/// The most channels one part reports.
pub const MAX_CHANNELS: usize = 7;

/// One reading: integers only, so that every language gets the same ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    channels: [Channel; MAX_CHANNELS],
    len: u8,
    raw: Bytes,
    /// Host clock before the first exchange and after the last; the executor
    /// sets them.
    pub requested_ms: u64,
    pub received_ms: u64,
}

impl Reading {
    /// A reading of `channels` (at most [`MAX_CHANNELS`]) made from `raw`.
    pub(crate) fn new(channels: &[Channel], raw: &[u8]) -> Self {
        let blank = Channel {
            name: "",
            unit: "",
            scale: 1,
            value: 0,
        };
        let mut all = [blank; MAX_CHANNELS];
        all[..channels.len()].copy_from_slice(channels);
        Self {
            channels: all,
            len: channels.len() as u8,
            raw: Bytes::new(raw).unwrap_or(Bytes::EMPTY),
            requested_ms: 0,
            received_ms: 0,
        }
    }

    pub fn channels(&self) -> &[Channel] {
        &self.channels[..usize::from(self.len)]
    }

    pub fn channel(&self, name: &str) -> Option<Channel> {
        self.channels().iter().copied().find(|c| c.name == name)
    }

    /// The integer of a channel.
    pub fn value(&self, name: &str) -> Option<i32> {
        self.channel(name).map(|c| c.value)
    }

    /// The bytes the board returned, unchanged.
    pub fn raw(&self) -> &[u8] {
        self.raw.as_slice()
    }
}

/// Every byte is 0xFF: the data line was only pulled up, so nothing answered
/// (a part that goes away while being read looks like this, with no error).
pub(crate) fn all_ones(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 0xFF)
}
