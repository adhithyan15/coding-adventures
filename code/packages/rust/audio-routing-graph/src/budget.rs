//! Bounded work-budget accounting for `audio-routing-graph` (`AUD08`).
//!
//! All graph traversals, topological sorts, PDC solves, delay-line block
//! operations, and automation evaluations take `&mut WorkBudget`:
//!
//! 1. Callers check upfront capacity via [`WorkBudget::check_available`] before
//!    starting scans or allocations.
//! 2. Inner loops charge [`WorkBudget::charge`] directly on `&mut WorkBudget`.
//! 3. Spent work is **never** rolled back on `Err` (**CWE-400 / CWE-407**).

use crate::error::{RoutingError, MAX_WORK_BUDGET};
use crate::warrant_ops::validate_work_budget_u64;

/// Explicit bounded work counter (`1..=MAX_WORK_BUDGET`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkBudget {
    limit: u64,
    remaining: u64,
}

impl WorkBudget {
    /// Construct a new [`WorkBudget`] with `limit` in `1..=MAX_WORK_BUDGET`.
    pub fn new(limit: u64) -> Result<Self, RoutingError> {
        if limit == 0 {
            return Err(RoutingError::InvalidParameter {
                field: "limit",
                reason: "work budget limit must be >= 1".to_string(),
            });
        }
        if limit > MAX_WORK_BUDGET {
            return Err(RoutingError::LimitExceeded {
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
    #[inline]
    pub const fn default_max() -> Self {
        Self {
            limit: MAX_WORK_BUDGET,
            remaining: MAX_WORK_BUDGET,
        }
    }

    /// Configured budget ceiling.
    #[inline]
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// Remaining uncharged work units.
    #[inline]
    pub const fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Work units permanently charged so far.
    #[inline]
    pub const fn spent(&self) -> u64 {
        self.limit - self.remaining
    }

    /// Verify upfront that at least `needed` units remain without charging yet.
    #[inline]
    pub fn check_available(&self, needed: u64) -> Result<(), RoutingError> {
        let _ = validate_work_budget_u64(self.remaining, needed)?;
        Ok(())
    }

    /// Permanently charge `units` against the remaining budget, failing closed
    /// with [`RoutingError::WorkBudgetExhausted`] if insufficient.
    #[inline]
    pub fn charge(&mut self, units: u64) -> Result<(), RoutingError> {
        let next = validate_work_budget_u64(self.remaining, units)?;
        self.remaining = next.remaining;
        Ok(())
    }
}
