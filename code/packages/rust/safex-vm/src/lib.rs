//! # safex-vm: the SafeX pattern VM, milestones M1, M2 and M3
//!
//! A front end describes a pattern as a tree (the **IR**). This crate checks
//! the tree, lowers it to a small program and runs that program on a Pike VM
//! that never backtracks, under explicit budgets.
//!
//! ```text
//! Pattern (ir) -> validate -> lower -> program check -> ambiguity check
//!              -> CheckedPattern -> VM
//! ```
//!
//! [`generate`] works out inputs from a checked pattern: examples, near
//! misses, the texts two patterns disagree on, and costly inputs.
//!
//! The authority is `code/specs/SAFEX21-pattern-vm.md`. Every safety claim in
//! it is `not-live` until its evidence passes (§12); the cost formula here is
//! **modelled**.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

// The README's example is compiled and run as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

// The test support (oracle and generator) names this crate from outside; the
// ambiguity property tests live inside it, to reach the checker's internals.
#[cfg(test)]
extern crate self as safex_vm;
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
pub(crate) mod support;

mod ambiguity;
mod checked;
mod class;
pub mod conformance;
mod cost;
mod error;
mod execution;
pub mod generate;
mod inspection;
pub mod ir;
mod limits;
mod literal;
mod look;
mod lower;
mod memo;
#[cfg(test)]
mod memo_tests;
mod plan;
mod product;
mod program;
mod scan;
mod skip;
mod skip_scan;
#[cfg(test)]
mod skip_tests;
mod trie;
#[cfg(test)]
mod trie_tests;
mod validate;
mod vm;

pub use ambiguity::{Ambiguity, AmbiguityAnalysis, AmbiguousStep, Captures};
pub use checked::{AllowedOperations, CheckedPattern, Match, TemplatePart};
pub use cost::{modelled_iteration_step_bound, modelled_step_bound};
pub use error::{CompileError, DiagnosticId, MatchError, MatchResource, Operation};
pub use execution::{
    BackendSelector, BackendSupport, DefaultBackendSelector, ExecutionBackend, ExecutionError,
    ExecutionFailure, ExecutionInfo, ExecutionMode, ExecutionOutcome, ExecutionReason,
    ExecutionReport,
};
pub use inspection::{
    InspectionError, InspectionFailure, InspectionLimits, InspectionRefusal, InspectionSummary,
    InstructionVisitor, VmInstruction,
};
pub use ir::{Extent, Ir, NodeId, NodeKind, Pattern};
pub use limits::Limits;
pub use plan::{
    BulkPlanInfo, BulkProfile, DefaultPlanBuilder, PlanBuilder, PlanFacts, PlanLimits,
    PlanProposal, PlanRefusal, PlanStorage, PlanningError, PlanningFailure, VecPlanStorage,
};
pub use product::{except_prefix_traps, PrefixTrap, Untried};
pub use skip_scan::{LeadSet, SafeScan, Scanned, StartScan};
pub use vm::Usage;
