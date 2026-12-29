//! The one I²C primitive (BVM26 section 1, "Bus").
//!
//! A transaction is a few steps and at most one result:
//!
//! ```text
//!   write [F4 25]  ->  sleep 10 ms  ->  poll F3 bit 3 == 0  ->  read [F7], 8
//! ```
//!
//! Notice what is **not** in it: a bus or an address. Those belong to the
//! [grant](crate::plan::I2cDevice) the executor was handed, so a driver
//! cannot even name a part it was not given. That is how "checked against the
//! grant" is true by construction.
//!
//! Every value is range checked when it is added, so a transaction that exists
//! is a valid one.

use crate::error::{DeviceError, ErrorKind};

/// The most bytes a `bytes` value can hold on the board.
pub const MAX_BYTES: usize = 32;

/// The most steps of one transaction. Far more than fit any upload cap (the
/// smallest step is about six bytes of bytecode); it only keeps the type free
/// of allocation.
pub const MAX_STEPS: usize = 32;

/// Up to [`MAX_BYTES`] bytes, held inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bytes {
    len: u8,
    data: [u8; MAX_BYTES],
}

impl Bytes {
    pub const EMPTY: Self = Self {
        len: 0,
        data: [0; MAX_BYTES],
    };

    /// `None` if `bytes` is longer than [`MAX_BYTES`].
    pub fn new(bytes: &[u8]) -> Option<Self> {
        let mut out = Self::EMPTY;
        out.data.get_mut(..bytes.len())?.copy_from_slice(bytes);
        out.len = bytes.len() as u8;
        Some(out)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data[..usize::from(self.len)]
    }
}

/// One step of a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusStep {
    /// Write 1 to 32 bytes.
    Write(Bytes),
    /// Sleep 1 to 65535 ms on the board.
    SleepMs(u16),
    /// Read `reg` until `value & mask == want`, sleeping 1 ms between, `tries`
    /// reads in all.
    Poll {
        reg: u8,
        mask: u8,
        want: u8,
        tries: u8,
    },
}

/// What a transaction returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultSpec {
    /// Nothing.
    None,
    /// Write `write` (may be empty, meaning a plain read), then read `n`
    /// bytes, 1 to 32, after a repeated start.
    Read { write: Bytes, n: u8 },
}

/// A checked list of steps and a result.
///
/// ```
/// use board_vm_drivers::BusTransaction;
/// let tx = BusTransaction::new()
///     .write(&[0xF4, 0x25])?
///     .sleep_ms(10)?
///     .poll(0xF3, 0x08, 0x00, 5)?
///     .read(&[0xF7], 8)?;
/// assert_eq!(tx.steps().count(), 3);
/// # Ok::<(), board_vm_drivers::DeviceError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusTransaction {
    steps: [BusStep; MAX_STEPS],
    len: u8,
    result: ResultSpec,
}

impl Default for BusTransaction {
    fn default() -> Self {
        Self::new()
    }
}

fn config(detail: &'static str) -> DeviceError {
    DeviceError::because(ErrorKind::Config, detail)
}

impl BusTransaction {
    /// No steps and no result.
    pub fn new() -> Self {
        Self {
            steps: [BusStep::SleepMs(1); MAX_STEPS],
            len: 0,
            result: ResultSpec::None,
        }
    }

    fn push(mut self, step: BusStep) -> Result<Self, DeviceError> {
        let Some(slot) = self.steps.get_mut(usize::from(self.len)) else {
            return Err(DeviceError::because(
                ErrorKind::RuleTooLarge,
                "too many steps in one transaction",
            ));
        };
        *slot = step;
        self.len += 1;
        Ok(self)
    }

    pub fn write(self, bytes: &[u8]) -> Result<Self, DeviceError> {
        let bytes = Bytes::new(bytes)
            .filter(|b| !b.as_slice().is_empty())
            .ok_or_else(|| config("a write takes 1 to 32 bytes"))?;
        self.push(BusStep::Write(bytes))
    }

    pub fn sleep_ms(self, ms: u16) -> Result<Self, DeviceError> {
        if ms == 0 {
            return Err(config("a sleep takes 1 to 65535 ms"));
        }
        self.push(BusStep::SleepMs(ms))
    }

    pub fn poll(self, reg: u8, mask: u8, want: u8, tries: u8) -> Result<Self, DeviceError> {
        if mask == 0 {
            return Err(config("a poll mask of 0 matches anything"));
        }
        if want & !mask != 0 {
            return Err(config("want has a bit outside mask and can never match"));
        }
        if !(1..=100).contains(&tries) {
            return Err(config("a poll takes 1 to 100 tries"));
        }
        self.push(BusStep::Poll {
            reg,
            mask,
            want,
            tries,
        })
    }

    /// Set the result: write `write`, then read `n` bytes.
    pub fn read(mut self, write: &[u8], n: u8) -> Result<Self, DeviceError> {
        let write = Bytes::new(write).ok_or_else(|| config("a read writes at most 32 bytes"))?;
        if !(1..=MAX_BYTES as u8).contains(&n) {
            return Err(config("a read takes 1 to 32 bytes"));
        }
        self.result = ResultSpec::Read { write, n };
        Ok(self)
    }

    pub fn steps(&self) -> impl Iterator<Item = &BusStep> {
        self.steps.iter().take(usize::from(self.len))
    }

    pub fn result(&self) -> &ResultSpec {
        &self.result
    }
}
