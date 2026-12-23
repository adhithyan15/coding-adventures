//! Bounded work-budget accounting for `audio-waveform-peaks` (`AUD07`).
//!
//! Both [`crate::WaveformPyramid`] and [`crate::SpectrogramCache`] enforce
//! [`WorkBudget`] upfront (before allocating or mutating state) and per inner
//! loop iteration, guaranteeing zero uncharged full-buffer scans (**CWE-400 / CWE-407**).

use crate::error::{PeaksError, MAX_WORK_BUDGET};
use crate::warrant_ops::validate_work_budget_u64;

/// Explicit bounded work counter (`<= MAX_WORK_BUDGET = 2^28`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBudget {
    limit: u64,
    remaining: u64,
}

impl WorkBudget {
    /// Construct a new [`WorkBudget`] with `limit` in `1..=MAX_WORK_BUDGET`.
    pub fn new(limit: u64) -> Result<Self, PeaksError> {
        if limit == 0 {
            return Err(PeaksError::InvalidParameter {
                field: "limit",
                reason: "work budget limit must be >= 1".to_string(),
            });
        }
        if limit > MAX_WORK_BUDGET {
            return Err(PeaksError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                actual: limit,
                max: MAX_WORK_BUDGET,
            });
        }
        Ok(Self {
            limit,
            remaining: limit,
        })
    }

    /// Construct a [`WorkBudget`] initialized to [`MAX_WORK_BUDGET`].
    pub fn default_max() -> Self {
        Self {
            limit: MAX_WORK_BUDGET,
            remaining: MAX_WORK_BUDGET,
        }
    }

    /// Configured budget ceiling.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Remaining uncharged work units.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Work units charged so far.
    pub fn spent(&self) -> u64 {
        self.limit - self.remaining
    }

    /// Verify upfront that at least `needed` units remain without charging yet.
    pub fn check_available(&self, needed: u64) -> Result<(), PeaksError> {
        validate_work_budget_u64(self.remaining, needed)?;
        Ok(())
    }

    /// Charge `units` against the remaining budget, failing closed with
    /// [`PeaksError::WorkBudgetExhausted`] if insufficient.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), PeaksError> {
        let next = validate_work_budget_u64(self.remaining, units)?;
        self.remaining = next.remaining;
        Ok(())
    }
}
