//! # `vos-thread-contract`: the reduced thread-table interface (VOS-C02c, VOS12)
//!
//! This contract crate owns the public Rust trait and the Warrant model that
//! states its lifecycle semantics. It contains no thread-table implementation.
//! The first instance fixes `T = 2`; it covers all eight priority/tag configs,
//! every byte task id, and the full `NoSlot | Slot(u8)` run input.
//!
//! ## Operations
//!
//! ```text
//! init(cfg)             -> State
//! create(s, id)         -> (Reply, State)
//! exit(s, id)           -> (Reply, State)
//! block(s, id)          -> (Reply, State)
//! unblock(s, id)        -> (Reply, State)
//! run(s, target)        -> (Reply, State)
//! ```
//!
//! Each operation is deterministic, by-value, and total over invariant states
//! and its complete input domain. Errors are enum values and preserve the
//! complete state. The Warrant lemmas are contract-model checks, not evidence
//! about an implementation or compiled code.

#![no_std]
#![forbid(unsafe_code)]
#![forbid(clippy::arithmetic_side_effects)]

/// The priority and partition descriptors supplied to initialization.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Selects the identity or swapped mapping from task id to rank.
    pub high0: bool,
    /// Static partition tag for task slot 0.
    pub tag0: bool,
    /// Static partition tag for task slot 1.
    pub tag1: bool,
}

/// A total response for a thread-table operation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The caller supplied a free in-range slot and it became runnable.
    Created(u8),
    /// A lifecycle transition changed the table.
    Changed,
    /// The requested operation already held or selected the requested state.
    Unchanged,
    /// A task id is outside the fixed range `0..T`.
    OutOfRange,
    /// The task's lifecycle state does not admit the requested transition.
    InvalidTransition,
}

/// The scheduler's decision for the currently running task.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RunTarget {
    /// No ordinary task is selected; the kernel or idle context runs elsewhere.
    NoSlot,
    /// Select a task id. Values `2..=255` are defined out-of-range inputs.
    Slot(u8),
}

/// Reduced thread-table interface. `State` belongs to one kernel-record field.
pub trait ThreadTable {
    /// The implementation's private concrete representation.
    type State;

    /// Fixed table shape for this contract instance; this contract pins it to 2.
    const T: u8;

    /// Initialize the two ordinary task slots and preserve the descriptors.
    fn init(cfg: Config) -> Self::State;

    /// Create the caller-selected free slot as a runnable task.
    fn create(s: Self::State, id: u8) -> (Reply, Self::State);

    /// Remove a live task slot, including a running one.
    fn exit(s: Self::State, id: u8) -> (Reply, Self::State);

    /// Block a runnable or running task.
    fn block(s: Self::State, id: u8) -> (Reply, Self::State);

    /// Make a blocked task runnable.
    fn unblock(s: Self::State, id: u8) -> (Reply, Self::State);

    /// Apply the scheduler's selected task or `NoSlot` decision.
    fn run(s: Self::State, target: RunTarget) -> (Reply, Self::State);
}
