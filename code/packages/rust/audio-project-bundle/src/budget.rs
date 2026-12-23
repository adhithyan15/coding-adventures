//! Explicit non-rollback CPU work and cumulative allocation budgeting (`AUD10`).
//!
//! Every parser, serializer, validator, checksum, and recovery routine accepts
//! `budget: &mut WorkBudget`.
//!
//! ## Discipline
//!
//! - **Upfront checks**: Large scans or allocations call [`WorkBudget::check_available`]
//!   before committing work or allocating buffers.
//! - **No rollback on `Err`**: Once [`WorkBudget::charge`] or
//!   [`WorkBudget::charge_alloc`] advances the counters, subsequent failures
//!   never restore spent budget, preventing amplification via repeated failing calls.

use crate::error::{BundleError, MAX_ALLOC_BYTES, MAX_WORK_BUDGET};

/// Cumulative CPU work and heap allocation budget passed directly as `&mut WorkBudget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkBudget {
    max_work: u64,
    spent_work: u64,
    max_alloc_bytes: u64,
    alloc_used: u64,
}

impl Default for WorkBudget {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkBudget {
    /// Construct a fresh budget with [`MAX_WORK_BUDGET`] and [`MAX_ALLOC_BYTES`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            max_work: MAX_WORK_BUDGET,
            spent_work: 0,
            max_alloc_bytes: MAX_ALLOC_BYTES,
            alloc_used: 0,
        }
    }

    /// Construct a budget with caller-specified bounds capped at
    /// `MAX_WORK_BUDGET` and `MAX_ALLOC_BYTES`.
    pub fn with_limits(max_work: u64, max_alloc_bytes: u64) -> Result<Self, BundleError> {
        if max_work > MAX_WORK_BUDGET {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                actual: max_work,
                max: MAX_WORK_BUDGET,
            });
        }
        if max_alloc_bytes > MAX_ALLOC_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: max_alloc_bytes,
                max: MAX_ALLOC_BYTES,
            });
        }
        Ok(Self {
            max_work,
            spent_work: 0,
            max_alloc_bytes,
            alloc_used: 0,
        })
    }

    /// Maximum work units configured for this budget.
    #[must_use]
    pub fn max_work(&self) -> u64 {
        self.max_work
    }

    /// Work units spent so far (monotonic; never rolled back).
    #[must_use]
    pub fn spent_work(&self) -> u64 {
        self.spent_work
    }

    /// Remaining work units before exhaustion.
    #[must_use]
    pub fn remaining_work(&self) -> u64 {
        self.max_work.saturating_sub(self.spent_work)
    }

    /// Maximum cumulative heap allocation bytes configured for this budget.
    #[must_use]
    pub fn max_alloc_bytes(&self) -> u64 {
        self.max_alloc_bytes
    }

    /// Cumulative heap allocation bytes charged so far (monotonic; never rolled back).
    #[must_use]
    pub fn alloc_used(&self) -> u64 {
        self.alloc_used
    }

    /// Remaining heap allocation bytes before limit failure.
    #[must_use]
    pub fn remaining_alloc(&self) -> u64 {
        self.max_alloc_bytes.saturating_sub(self.alloc_used)
    }

    /// Verify upfront that `work` units and `alloc_bytes` are both available
    /// without mutating counters.
    pub fn check_available(&self, work: u64, alloc_bytes: u64) -> Result<(), BundleError> {
        let next_work = self
            .spent_work
            .checked_add(work)
            .ok_or(BundleError::ArithmeticOverflow {
                context: "work budget check",
            })?;
        if next_work > self.max_work {
            return Err(BundleError::WorkBudgetExhausted {
                requested: work,
                remaining: self.remaining_work(),
            });
        }
        let next_alloc =
            self.alloc_used
                .checked_add(alloc_bytes)
                .ok_or(BundleError::ArithmeticOverflow {
                    context: "allocation budget check",
                })?;
        if next_alloc > self.max_alloc_bytes {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: next_alloc,
                max: self.max_alloc_bytes,
            });
        }
        Ok(())
    }

    /// Charge `work` CPU units directly. Fails closed if the budget is exceeded;
    /// previously spent work is never rolled back.
    pub fn charge(&mut self, work: u64) -> Result<(), BundleError> {
        let next = self
            .spent_work
            .checked_add(work)
            .ok_or(BundleError::ArithmeticOverflow {
                context: "work budget charge",
            })?;
        if next > self.max_work {
            return Err(BundleError::WorkBudgetExhausted {
                requested: work,
                remaining: self.remaining_work(),
            });
        }
        self.spent_work = next;
        Ok(())
    }

    /// Charge `bytes` of cumulative heap allocation directly. Fails closed if
    /// `max_alloc_bytes` would be exceeded; previously charged bytes are never
    /// rolled back.
    pub fn charge_alloc(&mut self, bytes: u64) -> Result<(), BundleError> {
        let next = self
            .alloc_used
            .checked_add(bytes)
            .ok_or(BundleError::ArithmeticOverflow {
                context: "allocation budget charge",
            })?;
        if next > self.max_alloc_bytes {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ALLOC_BYTES",
                actual: next,
                max: self.max_alloc_bytes,
            });
        }
        self.alloc_used = next;
        Ok(())
    }

    /// Atomically verify and charge both `work` units and `alloc_bytes`.
    pub fn charge_both(&mut self, work: u64, alloc_bytes: u64) -> Result<(), BundleError> {
        self.check_available(work, alloc_bytes)?;
        self.spent_work += work;
        self.alloc_used += alloc_bytes;
        Ok(())
    }
}
