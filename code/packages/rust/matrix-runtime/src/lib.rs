//! # `matrix-runtime` — Planner, Registry, Cost Model
//!
//! The brain of the matrix execution layer.  Implements **spec MX04**.
//!
//! See:
//! - [`code/specs/MX04-compute-runtime.md`] — this crate's contract
//! - [`code/specs/MX00-matrix-execution-overview.md`] — architecture
//! - [`code/specs/MX01-matrix-ir.md`] — the upper IR
//! - [`code/specs/MX02-compute-ir.md`] — the lower IR
//! - [`code/specs/MX03-executor-protocol.md`] — wire protocol
//!
//! ## What this crate does
//!
//! 1. **Owns the registry** of available executors and their capabilities.
//! 2. **Lowers `MatrixIR`** to `ComputeIR` via the planner: a
//!    four-pass algorithm (capability filter, greedy cost
//!    minimisation, transfer insertion, lifetime annotation).
//! 3. **Exposes a `Runtime` API** that domain libraries call.
//!
//! V1 ships the **planner** as the load-bearing piece.  Execution
//! (driving ComputeGraphs through transports to executors and
//! collecting outputs) is left as a seam: the runtime exposes
//! `plan()` for inspection and `executors()` for registry access;
//! the actual `run()` end-to-end loop lands when the first executor
//! crate (`matrix-cpu`) lands.
//!
//! ## Naming
//!
//! Originally proposed as `compute-runtime` in spec MX04; renamed to
//! `matrix-runtime` to avoid colliding with the existing G05 GPU
//! runtime simulator already in the workspace under that name.
//!
//! ## Zero dependencies
//!
//! Per the MX00 zero-dependency mandate, this crate uses only
//! `core`, `alloc`, `std`, and the upstream matrix-execution-layer
//! crates (`matrix-ir`, `compute-ir`, `executor-protocol`).  No
//! external crates.

#![warn(rust_2018_idioms)]

mod memory_budget;

mod cost;
mod planner;
mod registry;
mod runtime;
mod placement_preference;

pub use cost::{compute_cost, estimate_flops, transfer_cost_ns};
pub use planner::{plan, PlanError};
pub use registry::{RegisteredExecutor, Registry};
pub use runtime::{Runtime, RuntimeError};

pub use placement_preference::{
    FeasiblePlacement, PlacementChallenge, PlacementEvent, PlacementId, PlacementPhase,
    PlacementPin, PlacementPreference, PlacementTicket, PlacementWork, PreferenceError,
    PreferencePolicy, PreferenceReason, PreferenceStatus,
};

// Re-export the MX05 specialisation pipeline from `matrix-profile`.
// As of MX05 Phase 3 V5 these types live in their own crate; the
// re-exports here keep existing `use matrix_runtime::Profiler;` style
// imports working unchanged across all consumers.
pub use matrix_profile::{
    DefaultPolicy, NoopSpecialiser, ProfileObservation, Profiler, RangeClass, ShapeClass,
    SpecCache, SpecKey, SpecRouter, SpecialisationPolicy, SpecialisedKernel, Specialiser,
    TensorObservation,
};

// Re-export BackendProfile from executor-protocol so callers don't
// need a separate import.
pub use executor_protocol::BackendProfile;

/// The CPU executor's id — always-available fallback.  Same as
/// [`compute_ir::CPU_EXECUTOR`] but re-exported here for callers
/// that only depend on `matrix-runtime`.
pub use compute_ir::CPU_EXECUTOR;

pub use memory_budget::{plan_with_memory_budget, MemoryPlanError};
