//! # `vos-pool-contract`: the fixed-id pool interface (VOS-C01c, VOS11)
//!
//! This contract package owns the Rust trait that pool implementations satisfy
//! and the Warrant text that defines those obligations. It contains no pool
//! implementation. A pool tracks which ids in the fixed range are free; the
//! resource named by an id belongs to the spine and its resource-specific leaf.
//!
//! ## Operations
//!
//! ```text
//!   init()             -> State                 every id in 0..B is free
//!   alloc(s)           -> (Alloc, State)         return Empty or remove one free id
//!   free(s, id)        -> (Free, State)          return an allocated id to the free set
//! ```
//!
//! Every operation is by-value and total. A missing resource, an already-free
//! id, and an out-of-range id are ordinary enum results; no input panics.
//!
//! ## Tiers
//!
//! * **Safety:** allocation returns exactly one free id, or `Empty` iff none is
//!   free; freeing changes only the named valid id.
//! * **Policy:** allocation chooses the lowest free id.
//! * **Canonical:** the state is the unique bitmap for its free set.
//! * **Any:** a private full-byte oracle chooses a free id, with the lowest-free
//!   fallback when its value cannot be allocated.
//!
//! The contract is pinned to the fixed shape `B = 8`; that is not a runtime
//! configuration. This crate has no dependencies, `no_std`, and forbids unsafe
//! code. X1 contract lemmas are checked by `vos-link check-contract`; they are
//! model evidence, not a proof of an implementation or compiled code.

#![no_std]
#![forbid(unsafe_code)]
#![forbid(clippy::arithmetic_side_effects)]

/// The result of an allocation request.
///
/// `Empty` is returned exactly when no valid id is free. `Id(i)` names one id
/// in `0..B` that was free before the operation and is allocated afterwards.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Alloc {
    /// No free identifier exists.
    Empty,
    /// One identifier has been allocated.
    Id(u8),
}

/// The result of returning an identifier to the free set.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Free {
    /// The identifier was allocated and is now free.
    Freed,
    /// The identifier was already free, so the state did not change.
    Unchanged,
    /// The identifier is outside `0..B`, so the state did not change.
    OutOfRange,
}

/// Fixed-id pool interface. The state is owned by one field of the kernel
/// record, and every transition takes and returns it by value (VOS01 1.1).
pub trait Pool {
    /// The complete pool state; implementations own its private fields.
    type State;

    /// The fixed shape and id range. This contract pins `B = 8` (VOS11 0).
    const B: u8;

    /// Make all ids in `0..B` available.
    fn init() -> Self::State;

    /// Allocate one free id, or report that the pool is empty.
    fn alloc(s: Self::State) -> (Alloc, Self::State);

    /// Return `id` to the free set, reporting duplicates and out-of-range ids.
    fn free(s: Self::State, id: u8) -> (Free, Self::State);
}
