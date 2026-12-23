//! Bounded work and cumulative allocation accounting for `audio-midi-editing` (`AUD09`).
//!
//! Every scanning, quantizing, humanizing, chord/arp generation, scale-snapping,
//! RDP thinning, interpolation, and transcription routine receives `&mut WorkBudget`:
//!
//! 1. Callers check upfront capacity via [`WorkBudget::check_available`] and
//!    [`WorkBudget::check_alloc`] before scanning or allocating (`CWE-400`).
//! 2. Allocations and inner-loop iterations charge directly on `&mut WorkBudget`.
//! 3. Spent work and spent allocation bytes are **never** rolled back on `Err`
//!    (**CWE-400 / CWE-407**).

use crate::error::{checked_alloc_bytes, MidiEditError, MAX_ALLOC_BYTES, MAX_WORK_BUDGET};
use crate::warrant_ops::charge_work_and_alloc_nat;

/// Explicit non-rollback work and cumulative heap allocation counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBudget {
    work_limit: u64,
    work_remaining: u64,
    alloc_limit: usize,
    alloc_used: usize,
}

impl WorkBudget {
    /// Construct a [`WorkBudget`] with `work_limit` in `1..=MAX_WORK_BUDGET`
    /// and default cumulative allocation cap [`MAX_ALLOC_BYTES`].
    pub fn new(work_limit: u64) -> Result<Self, MidiEditError> {
        Self::with_limits(work_limit, MAX_ALLOC_BYTES)
    }

    /// Construct a [`WorkBudget`] with explicit `work_limit` (`1..=MAX_WORK_BUDGET`)
    /// and `alloc_limit` (`1..=MAX_ALLOC_BYTES`).
    pub fn with_limits(work_limit: u64, alloc_limit: usize) -> Result<Self, MidiEditError> {
        if work_limit == 0 {
            return Err(MidiEditError::InvalidParameter {
                field: "work_limit",
                reason: "work_limit must be >= 1".to_string(),
            });
        }
        if work_limit > MAX_WORK_BUDGET {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                actual: work_limit,
                max: MAX_WORK_BUDGET,
            });
        }
        if alloc_limit == 0 {
            return Err(MidiEditError::InvalidParameter {
                field: "alloc_limit",
                reason: "alloc_limit must be >= 1".to_string(),
            });
        }
        if alloc_limit > MAX_ALLOC_BYTES {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: alloc_limit as u64,
                max: MAX_ALLOC_BYTES as u64,
            });
        }
        Ok(Self {
            work_limit,
            work_remaining: work_limit,
            alloc_limit,
            alloc_used: 0,
        })
    }

    /// Construct a [`WorkBudget`] initialized to [`MAX_WORK_BUDGET`] and [`MAX_ALLOC_BYTES`].
    #[inline]
    pub const fn default_max() -> Self {
        Self {
            work_limit: MAX_WORK_BUDGET,
            work_remaining: MAX_WORK_BUDGET,
            alloc_limit: MAX_ALLOC_BYTES,
            alloc_used: 0,
        }
    }

    /// Configured work ceiling.
    #[inline]
    pub const fn limit(&self) -> u64 {
        self.work_limit
    }

    /// Remaining uncharged work units.
    #[inline]
    pub const fn remaining(&self) -> u64 {
        self.work_remaining
    }

    /// Work units permanently charged so far.
    #[inline]
    pub const fn spent(&self) -> u64 {
        self.work_limit - self.work_remaining
    }

    /// Configured cumulative allocation ceiling in bytes.
    #[inline]
    pub const fn alloc_limit(&self) -> usize {
        self.alloc_limit
    }

    /// Cumulative allocation bytes permanently charged so far.
    #[inline]
    pub const fn alloc_used(&self) -> usize {
        self.alloc_used
    }

    /// Remaining cumulative allocation bytes available.
    #[inline]
    pub const fn alloc_remaining(&self) -> usize {
        self.alloc_limit - self.alloc_used
    }

    /// Verify upfront that at least `needed_work` units remain without charging yet.
    #[inline]
    pub fn check_available(&self, needed_work: u64) -> Result<(), MidiEditError> {
        if needed_work > self.work_remaining {
            return Err(MidiEditError::WorkBudgetExhausted {
                requested: needed_work,
                remaining: self.work_remaining,
            });
        }
        Ok(())
    }

    /// Verify upfront that `needed_bytes` fit within remaining allocation cap without charging yet.
    #[inline]
    pub fn check_alloc(&self, needed_bytes: usize) -> Result<(), MidiEditError> {
        let total = self
            .alloc_used
            .checked_add(needed_bytes)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "cumulative allocation bytes",
            })?;
        if total > self.alloc_limit {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: total as u64,
                max: self.alloc_limit as u64,
            });
        }
        Ok(())
    }

    /// Verify upfront that `count` elements of `T` fit within the allocation cap.
    #[inline]
    pub fn check_alloc_slice<T>(&self, count: usize) -> Result<usize, MidiEditError> {
        let bytes = checked_alloc_bytes::<T>(count)?;
        self.check_alloc(bytes)?;
        Ok(bytes)
    }

    /// Permanently charge `units` of work against `self`, failing closed on exhaustion.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), MidiEditError> {
        if units > self.work_remaining {
            return Err(MidiEditError::WorkBudgetExhausted {
                requested: units,
                remaining: self.work_remaining,
            });
        }
        let (next_rem, _) = charge_work_and_alloc_nat(
            u128::from(self.work_remaining),
            u128::from(units),
            self.alloc_used as u128,
            0,
        )?;
        self.work_remaining = next_rem as u64;
        Ok(())
    }

    /// Permanently charge `bytes` of cumulative heap allocation against `self`.
    #[inline]
    pub fn charge_alloc(&mut self, bytes: usize) -> Result<(), MidiEditError> {
        self.check_alloc(bytes)?;
        let (_, next_alloc) = charge_work_and_alloc_nat(
            u128::from(self.work_remaining),
            0,
            self.alloc_used as u128,
            bytes as u128,
        )?;
        self.alloc_used = next_alloc as usize;
        Ok(())
    }

    /// Charge both `work_units` and `count * size_of::<T>()` allocation bytes,
    /// returning a pre-sized `Vec<T>`. Checks `alloc_limit` and `work_remaining`
    /// upfront before allocating.
    pub fn alloc_vec<T>(&mut self, count: usize, work_units: u64) -> Result<Vec<T>, MidiEditError> {
        let bytes = self.check_alloc_slice::<T>(count)?;
        self.check_available(work_units)?;
        self.charge(work_units)?;
        self.charge_alloc(bytes)?;
        Ok(Vec::with_capacity(count))
    }
}
