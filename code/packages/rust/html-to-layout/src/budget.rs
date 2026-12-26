//! The work one document's author styles may cost.
//!
//! Every element is tried against every selector, so the work is
//! `rules x elements`, and the page chooses both. Each half is bounded on its
//! own, but the product is not, so matching draws on one counter for the whole
//! document. When it runs out no further author rule is applied; what was
//! already computed stays, and the order is document order then source order,
//! so the same page always degrades the same way.

use std::cell::Cell;

/// A counter that can only go down, and remembers that it ran out.
pub(crate) struct WorkBudget {
    remaining: Cell<u64>,
    limit: u64,
    exhausted: Cell<bool>,
}

impl WorkBudget {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            remaining: Cell::new(limit),
            limit,
            exhausted: Cell::new(false),
        }
    }

    /// Take `units`. False, now and from then on, if there are not that many.
    pub(crate) fn charge(&self, units: u64) -> bool {
        match self.remaining.get().checked_sub(units) {
            Some(left) if !self.exhausted.get() => {
                self.remaining.set(left);
                true
            }
            _ => {
                self.exhausted.set(true);
                false
            }
        }
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted.get()
    }

    pub(crate) fn spent(&self) -> u64 {
        self.limit.saturating_sub(self.remaining.get())
    }
}

/// A length in bytes, or a count, as work units.
pub(crate) fn units(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}
