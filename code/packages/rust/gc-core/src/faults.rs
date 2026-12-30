//! Allocation fault injection for `gc-core`.
//!
//! The heap's allocation contract is **fail-to-null**: `alloc` returns a null
//! pointer on overflow or allocator failure, and every caller must handle it.
//! These seams force that path deterministically, so tests and chaos harnesses
//! can prove each OOM edge is handled instead of hoping the OS never says no.
//!
//! The check lives behind the [`AllocationFaults`] trait and runs before any
//! memory is touched; a faulting allocation has no effect on heap state beyond
//! consuming the fault it was programmed with. Production heaps carry
//! [`NoFaults`] (zero behavior change); tests install [`CountdownFaults`] via
//! [`FlatHeap::set_fault_source`](crate::flat_heap::FlatHeap::set_fault_source).

use std::cell::Cell;

/// Decides whether an allocation attempt fails before touching the backing store.
///
/// Implementations must be cheap (this runs on every allocation) and honest: a
/// `true` answer makes the allocation return null with no other heap effect.
pub trait AllocationFaults {
    /// Whether an allocation of `bytes` payload bytes must fail right now.
    fn fail_next(&self, bytes: usize) -> bool;
}

/// Production fault source: never fails. The heap's default.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NoFaults;

impl AllocationFaults for NoFaults {
    fn fail_next(&self, _bytes: usize) -> bool {
        false
    }
}

/// Test fault source: fails the next `remaining` allocations, then stops.
///
/// Single-threaded (`Cell`), matching the heap — the native runtime
/// serialises access, so no locking lives here either. Re-armable for
/// multi-phase chaos scripts.
#[derive(Debug, Default)]
pub struct CountdownFaults {
    remaining: Cell<usize>,
}

impl CountdownFaults {
    /// Fail exactly the next `failures` allocations.
    pub fn new(failures: usize) -> Self {
        Self {
            remaining: Cell::new(failures),
        }
    }

    /// How many programmed failures are still armed.
    pub fn remaining(&self) -> usize {
        self.remaining.get()
    }

    /// Replace the armed count (0 disarms).
    pub fn arm(&self, failures: usize) {
        self.remaining.set(failures);
    }
}

impl AllocationFaults for CountdownFaults {
    fn fail_next(&self, _bytes: usize) -> bool {
        let remaining = self.remaining.get();
        if remaining == 0 {
            return false;
        }
        self.remaining.set(remaining - 1);
        true
    }
}
