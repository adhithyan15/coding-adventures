//! What loading a class may cost (LANG110 SM18).
//!
//! Running is bounded by [`crate::Limits`]; this bounds everything before that.
//! A class file is attacker-shaped input: 65535 locals, thousands of join
//! points and thousands of methods each fit in a small file, and the verifier's
//! work is their product.

use crate::error::{LoadError, LoadLimit};

/// The budgets of one load.
#[derive(Debug, Clone, Copy)]
pub struct LoadLimits {
    /// Instructions decoded, plus type-state words walked, over the whole class.
    pub work: u64,
    /// Bytes the loader keeps at once, approximately.
    pub memory: usize,
}

impl LoadLimits {
    /// Far above anything the back end emits, far below what would hurt a host.
    pub const DEFAULT: LoadLimits = LoadLimits { work: 64_000_000, memory: 256 << 20 };
}

/// What reading a file keeps per byte of it, at most: two-byte text units, the
/// interned names and derived array names, and the copied code.
pub(crate) const BYTES_PER_FILE_BYTE: usize = 8;

/// What is left of a [`LoadLimits`].
pub(crate) struct Budget {
    work: u64,
    memory: usize,
}

impl Budget {
    pub(crate) fn new(limits: LoadLimits) -> Self {
        Budget { work: limits.work, memory: limits.memory }
    }

    pub(crate) fn charge_work(&mut self, amount: usize, method: &str, offset: usize) -> Result<(), LoadError> {
        match self.work.checked_sub(amount as u64) {
            Some(left) => {
                self.work = left;
                Ok(())
            }
            None => Err(LoadError::Limit { limit: LoadLimit::Work, method: method.to_string(), offset }),
        }
    }

    pub(crate) fn charge_memory(&mut self, bytes: usize, method: &str, offset: usize) -> Result<(), LoadError> {
        match self.memory.checked_sub(bytes) {
            Some(left) => {
                self.memory = left;
                Ok(())
            }
            None => Err(LoadError::Limit { limit: LoadLimit::Memory, method: method.to_string(), offset }),
        }
    }

    /// Give back memory the loader has dropped.
    pub(crate) fn release_memory(&mut self, bytes: usize) {
        self.memory = self.memory.saturating_add(bytes);
    }
}
