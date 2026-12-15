//! # Generational Entity Handles, Sparse-Set Store & Deterministic Tick Scheduler (`GBL-053`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, zero-heap-allocation hot-path substrate for
//! deterministic game simulation loops.
//!
//! ## Architectural Overview
//!
//! ```text
//!   [ EntityAllocator ] ── LIFO free list + u32::MAX retirement ──► EntityId (slot, gen)
//!          │                                                              │
//!          ▼                                                              ▼
//!   clear_reset() bumps live gens in place                    [ SparseSet<T> ] (O(1), dense)
//!                                                                         │
//!   [ TickScheduler ] ── canonical (stage, priority, system_id) ──► plan_tick(tick, &mut out)
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json` with zero filesystem, network, process,
//!   clock, environment, or threading access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **100% Pure Integer:** Zero floating-point arithmetic or `libm` calls.
//! * **ABA Immunity (`CWE-190` / `CWE-416`):** Generations start at `1`,
//!   monotonically increment on despawn / reset, and permanently retire a slot
//!   at `u32::MAX` instead of wrapping.
//! * **Bounded Resource Consumption (`CWE-400`):** Allocator and sparse-set
//!   capacities are capped at `MAX_ENTITIES` (`65_536`); tick scheduler
//!   capacity is capped at `MAX_SYSTEMS` (`256`).
//! * **Atomic Rollback on `Err`:** Every mutating or buffer-writing operation
//!   validates all inputs before touching state or caller output slices.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod allocator;
/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;
mod scheduler;
mod sparse_set;

pub use allocator::{AliveIter, EntityAllocator, EntityId};
pub use capabilities::PureCapabilities;
pub use scheduler::{SystemSpec, TickScheduler};
pub use sparse_set::SparseSet;

// ---------------------------------------------------------------------------
// Bounded Domain Constants
// ---------------------------------------------------------------------------

/// Hard upper bound on entity allocator and sparse-set slot capacity (`65_536`, `CWE-400`).
pub const MAX_ENTITIES: usize = 65_536;

/// Hard upper bound on deterministic tick scheduler system count (`256`, `CWE-400`).
pub const MAX_SYSTEMS: usize = 256;

/// Initial generation assigned to freshly initialized entity slots (`1`).
pub const INITIAL_GENERATION: u32 = 1;

/// Saturation generation at which an entity slot retires permanently (`u32::MAX`).
pub const RETIRED_GENERATION: u32 = u32::MAX;

// ---------------------------------------------------------------------------
// Error Enum
// ---------------------------------------------------------------------------

/// Typed failure modes for every fallible operation in `game-entity-handles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityError {
    /// Requested capacity exceeds `MAX_ENTITIES` or `MAX_SYSTEMS`, or store is full (`CWE-400`).
    CapacityExceeded,
    /// Entity allocator has no non-retired free slots remaining (`CWE-400`).
    AllocatorFull,
    /// Wire-encoded `u64` handle or system lookup identifier is invalid (`CWE-20`).
    InvalidHandle,
    /// Generation `0` was supplied where `>= 1` is required (`CWE-20`).
    InvalidGeneration,
    /// Entity slot index is outside `0..capacity` (`CWE-20` / `CWE-125`).
    SlotOutOfBounds,
    /// Handle refers to a dead, retired, or older-generation entity (`CWE-416`).
    StaleHandle,
    /// System `interval_ticks` was `0`, which would cause division by zero (`CWE-20` / `CWE-369`).
    InvalidInterval,
    /// System identifier is already registered in the scheduler (`CWE-20`).
    DuplicateSystemId,
    /// Caller output buffer is smaller than the required result count (`CWE-125`).
    BufferTooSmall,
}

impl core::fmt::Display for EntityError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::CapacityExceeded => {
                write!(
                    f,
                    "capacity exceeds bounded limit (entities <= {MAX_ENTITIES}, systems <= {MAX_SYSTEMS})"
                )
            }
            Self::AllocatorFull => write!(f, "entity allocator has no available non-retired slots"),
            Self::InvalidHandle => write!(f, "invalid entity or system handle"),
            Self::InvalidGeneration => {
                write!(f, "entity generation must be >= {INITIAL_GENERATION}")
            }
            Self::SlotOutOfBounds => write!(f, "entity slot index is out of bounds"),
            Self::StaleHandle => write!(f, "entity handle is stale, dead, or retired"),
            Self::InvalidInterval => write!(f, "system interval_ticks must be >= 1"),
            Self::DuplicateSystemId => write!(f, "duplicate system_id in tick scheduler"),
            Self::BufferTooSmall => write!(f, "caller output slice is too small"),
        }
    }
}

impl std::error::Error for EntityError {}

// ---------------------------------------------------------------------------
// Warrant Contract Scalar Validators (`code/specs/game-entity-handles.warrant`)
// ---------------------------------------------------------------------------

/// Validates that an entity or sparse-set `capacity` is within `0..=MAX_ENTITIES`.
pub const fn validate_entity_capacity(capacity: usize) -> Result<bool, EntityError> {
    if capacity <= MAX_ENTITIES {
        Ok(true)
    } else {
        Err(EntityError::CapacityExceeded)
    }
}

/// Validates that a scheduler `capacity` is within `0..=MAX_SYSTEMS`.
pub const fn validate_system_capacity(capacity: usize) -> Result<bool, EntityError> {
    if capacity <= MAX_SYSTEMS {
        Ok(true)
    } else {
        Err(EntityError::CapacityExceeded)
    }
}

/// Validates that an entity `generation` is non-zero (`1..=u32::MAX`).
pub const fn validate_entity_generation(generation: u32) -> Result<bool, EntityError> {
    if generation >= INITIAL_GENERATION {
        Ok(true)
    } else {
        Err(EntityError::InvalidGeneration)
    }
}

/// Validates that `capacity <= MAX_ENTITIES` and `slot < capacity`.
pub const fn validate_entity_slot(slot: u32, capacity: usize) -> Result<bool, EntityError> {
    if capacity <= MAX_ENTITIES && (slot as usize) < capacity {
        Ok(true)
    } else {
        Err(EntityError::SlotOutOfBounds)
    }
}

/// Validates that a system `interval_ticks` is strictly positive (`>= 1`).
pub const fn validate_system_interval(interval_ticks: u32) -> Result<bool, EntityError> {
    if interval_ticks >= 1 {
        Ok(true)
    } else {
        Err(EntityError::InvalidInterval)
    }
}

/// Pure, overflow-free cadence predicate matching `expected_system_due` in the Warrant spec.
///
/// Rejects `interval_ticks == 0` with [`EntityError::InvalidInterval`]. For
/// `tick < phase_ticks` returns `Ok(false)`. Otherwise checks
/// `(tick - phase_ticks) % interval_ticks == 0` in `u64` without overflow.
pub const fn validate_system_due(
    tick: u64,
    interval_ticks: u32,
    phase_ticks: u32,
) -> Result<bool, EntityError> {
    if interval_ticks == 0 {
        return Err(EntityError::InvalidInterval);
    }
    let phase = phase_ticks as u64;
    if tick < phase {
        return Ok(false);
    }
    let elapsed = tick - phase;
    Ok(elapsed.is_multiple_of(interval_ticks as u64))
}
