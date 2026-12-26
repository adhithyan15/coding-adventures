//! What loading a module may cost (LANG110 SM18).
//!
//! Running is bounded by [`crate::Limits`]; this bounds everything before that.
//! A `.beam` file is attacker-shaped input: a few bytes can claim four billion
//! atoms, and a loop in the code can make a dataflow checker go round many
//! times.

use crate::error::{LoadError, LoadLimit};

/// The budgets of one load.
#[derive(Debug, Clone, Copy)]
pub struct LoadLimits {
    /// Instructions the dataflow checker may visit.
    pub work: u64,
    /// Bytes the loader keeps at once, approximately.
    pub memory: usize,
}

impl LoadLimits {
    /// Far above anything the back end emits, far below what would hurt a host.
    pub const DEFAULT: LoadLimits = LoadLimits { work: 16_000_000, memory: 512 << 20 };
}

/// What loading keeps per byte of the file, at most. The densest thing is an
/// instruction: one byte of code (`return`) becomes one decoded instruction of
/// under 100 bytes, plus a label state of under 100 bytes for a two-byte
/// `label`.
pub(crate) const BYTES_PER_FILE_BYTE: usize = 128;

/// What is left of a [`LoadLimits`].
pub(crate) struct Budget {
    work: u64,
}

impl Budget {
    /// Charge the memory for a file of `len` bytes before reading any of it.
    /// Every count in the file is checked against the bytes that hold its
    /// entries, so nothing the loader keeps can outgrow this.
    pub(crate) fn new(limits: LoadLimits, len: usize) -> Result<Self, LoadError> {
        if len.saturating_mul(BYTES_PER_FILE_BYTE) > limits.memory {
            return Err(LoadError::Limit { limit: LoadLimit::Memory, offset: 0 });
        }
        Ok(Budget { work: limits.work })
    }

    pub(crate) fn charge_work(&mut self, offset: usize) -> Result<(), LoadError> {
        match self.work.checked_sub(1) {
            Some(left) => {
                self.work = left;
                Ok(())
            }
            None => Err(LoadError::Limit { limit: LoadLimit::Work, offset }),
        }
    }
}
