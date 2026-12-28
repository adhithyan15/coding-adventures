//! # A backend proposal cannot authorize an executor
//!
//! This is SAFEX26's checked selection boundary, separate from its future native
//! compiler. A host can inject a policy (including a deliberately faulty one),
//! but the engine checks its proposal before changing a checked pattern:
//!
//! ```text
//! request + implemented support -> selector -> proposal
//!                                         -> support/requirement checks
//!                                         -> immutable selection information
//! ```
//!
//! There is no program, input, target probe, allocation, or matching callback in
//! this interface. Selection information says what is configured. It is not a
//! kernel-entry receipt, disassembly, or evidence of a speedup.

use crate::error::MatchError;
use crate::vm::Usage;
use std::fmt;

/// What execution implementation the caller permits or requires.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExecutionMode {
    /// Let the selector choose an implemented backend.
    #[default]
    Auto,
    /// Require the existing interpreter, including its qualified helpers.
    Reference,
    /// Require precompiled bulk execution; never silently use the interpreter.
    BulkRequired,
    /// Require emitted native execution; never silently use another backend.
    NativeRequired,
}

impl ExecutionMode {
    fn accepts(self, backend: ExecutionBackend) -> bool {
        match self {
            Self::Auto => true,
            Self::Reference => backend == ExecutionBackend::Reference,
            Self::BulkRequired => backend == ExecutionBackend::Bulk,
            Self::NativeRequired => backend == ExecutionBackend::Native,
        }
    }
}

/// A proposed execution implementation. Reference always exists; bulk requires
/// an eligible prepared plan. Native execution is not implemented.
///
/// Naming a backend does not supply its code or make it available.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionBackend {
    /// Existing checked-program interpreter and its qualified helpers.
    Reference,
    /// Precompiled portable routines for an eligible prepared computation.
    Bulk,
    /// Pattern-specific emitted native code (not yet implemented).
    Native,
}

/// Read-only implemented support supplied by the engine to a selector.
///
/// A host cannot construct a different support set to enable missing code. This
/// support set is derived from the owning checked plan, without CPU discovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendSupport {
    bulk: bool,
}

impl BackendSupport {
    /// Whether this implementation actually offers `backend`.
    #[must_use]
    pub const fn supports(self, backend: ExecutionBackend) -> bool {
        match backend {
            ExecutionBackend::Reference => true,
            ExecutionBackend::Bulk => self.bulk,
            ExecutionBackend::Native => false,
        }
    }
}

/// An injected backend policy. Its proposal is always checked by the engine.
///
/// The selector sees only fixed-size configuration, never source or input. It
/// is called once during explicit configuration and is not retained. Its own
/// work and panics are the caller's responsibility, outside the matching budget.
pub trait BackendSelector {
    /// Propose a backend, or decline with `None`.
    fn select(
        &self,
        requested: ExecutionMode,
        supported: BackendSupport,
    ) -> Option<ExecutionBackend>;
}

/// The default policy: honor explicit requests and prefer offered implementations
/// under `Auto`. Unsupported explicit proposals are refused by the core check.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultBackendSelector;

impl BackendSelector for DefaultBackendSelector {
    fn select(
        &self,
        requested: ExecutionMode,
        supported: BackendSupport,
    ) -> Option<ExecutionBackend> {
        match requested {
            ExecutionMode::Auto => [
                ExecutionBackend::Native,
                ExecutionBackend::Bulk,
                ExecutionBackend::Reference,
            ]
            .into_iter()
            .find(|&backend| supported.supports(backend)),
            ExecutionMode::Reference => Some(ExecutionBackend::Reference),
            ExecutionMode::BulkRequired => Some(ExecutionBackend::Bulk),
            ExecutionMode::NativeRequired => Some(ExecutionBackend::Native),
        }
    }
}

/// Why the currently selected implementation was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionReason {
    /// The caller explicitly required reference execution.
    ExplicitReference,
    /// `Auto` has no implemented accelerated backend to choose.
    NoAcceleratedBackend,
    /// The caller explicitly required an eligible prepared bulk plan.
    ExplicitBulk,
    /// Auto selected the prepared bulk computation.
    PreparedBulk,
    /// An injected policy preferred reference despite available bulk execution.
    SelectorReference,
}

/// Immutable observations of one call's actual executor entry.
///
/// This is diagnostic data, not a native artifact certificate or CPU trace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExecutionReport {
    backend: Option<ExecutionBackend>,
    bulk_scalar_tests: u64,
    cpu_block_calls: u64,
    cpu_block_kernel_id: Option<&'static str>,
    bulk_length_rejected: bool,
}
impl ExecutionReport {
    /// Entered executor; None if admission failed before execution.
    pub const fn backend(self) -> Option<ExecutionBackend> {
        self.backend
    }
    /// Character comparisons completed by the bulk literal routine. Reference
    /// interpreter work is accounted by Usage instead; counters saturate.
    pub const fn bulk_scalar_tests(self) -> u64 {
        self.bulk_scalar_tests
    }
    /// Completed portable CPU block calls, not hardware instruction counts.
    pub const fn cpu_block_calls(self) -> u64 {
        self.cpu_block_calls
    }
    /// Identity of the CPU kernel that actually returned, if any. Bind it to
    /// an inspected binary before claiming SIMD or instruction quality.
    pub const fn cpu_block_kernel_id(self) -> Option<&'static str> {
        self.cpu_block_kernel_id
    }
    /// The outcome-only query actually rejected a checked whole-text literal
    /// by byte length after proving its complete resource schedule fits.
    pub const fn bulk_length_rejected(self) -> bool {
        self.bulk_length_rejected
    }
    pub(crate) fn reject_length(&mut self) {
        self.enter(ExecutionBackend::Bulk);
        self.bulk_length_rejected = true;
    }
    pub(crate) fn cpu_block(&mut self, id: &'static str) {
        self.cpu_block_calls = self.cpu_block_calls.saturating_add(1);
        self.cpu_block_kernel_id = Some(id);
    }
    pub(crate) fn enter(&mut self, backend: ExecutionBackend) {
        self.backend = Some(backend);
    }
    pub(crate) fn scalar_test(&mut self) {
        self.bulk_scalar_tests = self.bulk_scalar_tests.saturating_add(1);
    }
}

/// An ordinary typed outcome plus logical usage even after failure and actual
/// executor observations. It grants no execution or host authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionOutcome<T> {
    /// Requested result, or the same typed failure as the ordinary API.
    pub result: Result<T, MatchError>,
    /// Logical resource counters at return, including after refusal.
    pub usage: Usage,
    /// Actual executor entry and bulk work observations for this call.
    pub execution: ExecutionReport,
}

/// An outcome-only query and observations of that actual execution strategy.
///
/// It deliberately contains no logical Usage: an admitted negative predicate
/// may avoid a prefix walk needed by the detailed reported APIs. This is not a
/// trace of another query or evidence that a configured kernel ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionObservation<T> {
    /// Requested result, with the same typed failures as the ordinary API.
    pub result: Result<T, MatchError>,
    /// Entry, completed comparisons and shortcuts for this query itself.
    pub execution: ExecutionReport,
}

/// An immutable snapshot of configuration, not an executable plan or trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionInfo {
    requested: ExecutionMode,
    backend: ExecutionBackend,
    reason: ExecutionReason,
}

impl ExecutionInfo {
    pub(crate) const AUTO_REFERENCE: Self = Self {
        requested: ExecutionMode::Auto,
        backend: ExecutionBackend::Reference,
        reason: ExecutionReason::NoAcceleratedBackend,
    };

    /// The caller's requested mode.
    #[must_use]
    pub const fn requested(self) -> ExecutionMode {
        self.requested
    }

    /// The selected implementation; this alone does not prove kernel entry.
    #[must_use]
    pub const fn backend(self) -> ExecutionBackend {
        self.backend
    }

    /// The engine's explanation of this selection.
    #[must_use]
    pub const fn reason(self) -> ExecutionReason {
        self.reason
    }
}

/// Why a proposal was refused, independently of pattern compilation failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionFailure {
    /// `SFX-EXEC-001`: the proposed backend has no implementation here.
    BackendUnavailable,
    /// `SFX-EXEC-002`: the proposal violates an explicit execution requirement.
    RequirementNotMet,
    /// `SFX-EXEC-003`: the injected selector declined to propose a backend.
    SelectorDeclined,
}

/// A configuration refusal. The checked pattern's previous selection is retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionError {
    requested: ExecutionMode,
    proposed: Option<ExecutionBackend>,
    failure: ExecutionFailure,
}

impl ExecutionError {
    /// The mode whose configuration failed.
    #[must_use]
    pub const fn requested(self) -> ExecutionMode {
        self.requested
    }

    /// What the selector proposed, or `None` if it declined.
    #[must_use]
    pub const fn proposed(self) -> Option<ExecutionBackend> {
        self.proposed
    }

    /// The independently checked reason for refusal.
    #[must_use]
    pub const fn failure(self) -> ExecutionFailure {
        self.failure
    }

    /// Stable diagnostic identifier.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self.failure {
            ExecutionFailure::BackendUnavailable => "SFX-EXEC-001",
            ExecutionFailure::RequirementNotMet => "SFX-EXEC-002",
            ExecutionFailure::SelectorDeclined => "SFX-EXEC-003",
        }
    }
}

impl fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        f.write_str(": ")?;
        f.write_str(match self.failure {
            ExecutionFailure::BackendUnavailable => "the proposed execution backend is unavailable",
            ExecutionFailure::RequirementNotMet => "the proposal does not meet the requested mode",
            ExecutionFailure::SelectorDeclined => "the backend selector declined the request",
        })
    }
}

impl std::error::Error for ExecutionError {}

/// Check a proposal without mutating the checked program or its configuration.
pub(crate) fn select(
    requested: ExecutionMode,
    selector: &dyn BackendSelector,
    has_bulk_plan: bool,
) -> Result<ExecutionInfo, ExecutionError> {
    let supported = BackendSupport {
        bulk: has_bulk_plan,
    };
    let proposed = selector.select(requested, supported);
    let refused = |failure| ExecutionError {
        requested,
        proposed,
        failure,
    };
    let backend = proposed.ok_or_else(|| refused(ExecutionFailure::SelectorDeclined))?;
    if !supported.supports(backend) {
        return Err(refused(ExecutionFailure::BackendUnavailable));
    }
    if !requested.accepts(backend) {
        return Err(refused(ExecutionFailure::RequirementNotMet));
    }
    Ok(ExecutionInfo {
        requested,
        backend,
        reason: match backend {
            ExecutionBackend::Reference if requested == ExecutionMode::Reference => {
                ExecutionReason::ExplicitReference
            }
            ExecutionBackend::Reference if supported.bulk => ExecutionReason::SelectorReference,
            ExecutionBackend::Reference => ExecutionReason::NoAcceleratedBackend,
            ExecutionBackend::Bulk if requested == ExecutionMode::BulkRequired => {
                ExecutionReason::ExplicitBulk
            }
            ExecutionBackend::Bulk => ExecutionReason::PreparedBulk,
            ExecutionBackend::Native => return Err(refused(ExecutionFailure::BackendUnavailable)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checked::Call;
    use crate::{CheckedPattern, Extent, Ir, Limits};

    /// Public APIs expose Usage after success. The private probe additionally
    /// observes it after refusal, so configuration is checked at both sides of
    /// every small work/decode boundary rather than only on completed matches.
    #[test]
    fn reference_selection_preserves_failed_usage_and_skip_accounting() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let run = ir.repeat(a, 1, Some(4));
        let captured = ir.capture("word", run);
        let bang = ir.literal("!");
        let root = ir.seq(&[captured, bang]);
        let baseline =
            CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default()).unwrap();
        let text = "zz aa! a!";
        let used = baseline.probe(Call::FindAll, text).usage;
        let mut refused = 0;
        for resource in 0..2 {
            let maximum = if resource == 0 {
                used.steps
            } else {
                used.decode_steps
            };
            for cap in 0..=maximum {
                let mut limits = Limits::default();
                if resource == 0 {
                    limits.max_iteration_steps = cap;
                } else {
                    limits.max_decode_steps = cap;
                }
                let mut pattern = baseline.with_limits(limits);
                let before = pattern.probe(Call::FindAll, text);
                pattern
                    .set_execution_mode(ExecutionMode::Reference)
                    .unwrap();
                let after = pattern.probe(Call::FindAll, text);
                assert_eq!(before.answer, after.answer);
                assert_eq!(before.usage, after.usage);
                assert_eq!(before.skipped, after.skipped);
                refused += usize::from(before.answer.is_err());
                assert_eq!(
                    pattern.with_limits(limits).execution_info(),
                    pattern.execution_info()
                );
            }
        }
        assert!(refused > 20, "the sweep must exercise actual failures");
    }
}
