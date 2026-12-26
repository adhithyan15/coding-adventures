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
    /// Bytes the loader may allocate, approximately and from above.
    pub memory: usize,
}

impl LoadLimits {
    /// Far above anything the back end emits, far below what would hurt a host.
    pub const DEFAULT: LoadLimits = LoadLimits { work: 16_000_000, memory: 512 << 20 };
}

/// How many times its size a growing `Vec` may have asked the allocator for:
/// capacities double from a minimum of four elements, so their sum stays under
/// four per element pushed.
///
/// ```text
///   push:     1    5        9
///   asked:    4  4+8   4+8+16  = 28  <  4 * 9
/// ```
const VEC_GROWTH: usize = 4;

/// The same for a hash table, which also keeps at most 7 of 8 slots full.
const TABLE_GROWTH: usize = 6;

/// What is left of a [`LoadLimits`].
///
/// ## Charge as you build
///
/// No multiple of the file size is a safe estimate of what loading costs: one
/// byte of `return` becomes a decoded instruction of a hundred bytes, and one
/// byte of `[]` in a literal becomes a 32-byte node. So every table the loader
/// grows is charged **entry by entry, before the entry is added**, and no
/// capacity is ever reserved from a count the file merely claims.
pub(crate) struct Budget {
    work: u64,
    memory: usize,
}

impl Budget {
    pub(crate) fn new(limits: LoadLimits) -> Self {
        Budget { work: limits.work, memory: limits.memory }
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

    pub(crate) fn charge_memory(&mut self, bytes: usize, offset: usize) -> Result<(), LoadError> {
        match self.memory.checked_sub(bytes) {
            Some(left) => {
                self.memory = left;
                Ok(())
            }
            None => Err(LoadError::Limit { limit: LoadLimit::Memory, offset }),
        }
    }

    /// Charge for one more element of a `Vec<T>`, then push it.
    pub(crate) fn push<T>(&mut self, into: &mut Vec<T>, item: T, offset: usize) -> Result<(), LoadError> {
        self.charge_memory(VEC_GROWTH * std::mem::size_of::<T>(), offset)?;
        into.push(item);
        Ok(())
    }

    /// Charge for one more `(K, V)` of a hash table (`V = ()` for a set).
    pub(crate) fn entry<K, V>(&mut self, offset: usize) -> Result<(), LoadError> {
        self.charge_memory(TABLE_GROWTH * (std::mem::size_of::<(K, V)>() + 1), offset)
    }
}
