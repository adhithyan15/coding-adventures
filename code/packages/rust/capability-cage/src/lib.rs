//! capability-cage — Rust port of the Go capability-cage runtime.
//!
//! See `code/specs/capability-cage-rust.md` for the full design.
//!
//! V1 scope: foundational types, manifest loading and validation, glob
//! matcher, the [`Backend`] trait with [`OpenBackend`] / [`TestBackend`]
//! / [`DenyAllBackend`] implementations, audit envelope types, and the
//! [`secure_file`] / [`secure_env`] secure-wrapper families. Other
//! secure-wrapper categories (`net`, `proc`, `time`, `stdio`) land in
//! subsequent PRs.

mod audit;
mod backend;
mod capability;
mod category;
mod errors;
mod glob;
mod manifest;
pub mod secure_env;
pub mod secure_file;
mod target;
#[cfg(test)]
mod target_tests;

pub use audit::{
    AuditSink, NoopAuditSink, Operation, OperationDecision, OperationRecord, VecAuditSink,
};
pub use backend::{with_backend, Backend, BackendGuard, DenyAllBackend, OpenBackend, TestBackend};
pub use capability::Capability;
pub use category::{Action, Category};
pub use errors::{CapabilityViolationError, InvalidCombination, ManifestError};
pub use glob::{match_capability_target, match_target};
pub use manifest::{CapabilitySurfaceSummary, Manifest};
pub use read_write_separation::{CapabilityFlavor, CapabilityTrust};
