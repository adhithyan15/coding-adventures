//! # Typed failures
//!
//! Two families, matching the two moments something can go wrong:
//!
//! - [`CompileError`]: the pattern is refused; no program exists.
//! - [`MatchError`]: a call on a checked pattern stopped. It is **never**
//!   turned into "no match" or a partial result.
//!
//! Diagnostics carry a stable ID, the path of child indices from the root to
//! the offending node, the front end's span, and a fixed sentence. They never
//! echo pattern or input text, so there is nothing to escape.

use crate::ambiguity::Ambiguity;
use crate::ir::Span;
use std::fmt;

/// Stable diagnostic identifiers (SAFEX21 §9, SAFEX00).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticId {
    /// `SFX-IR-001`: malformed or non-canonical IR.
    MalformedIr,
    /// `SFX-IR-002`: unknown IR or instruction-set version.
    UnknownVersion,
    /// `SFX-IR-003`: a node inside a context that may not hold it.
    Placement,
    /// `SFX-IR-004`: a capture inside a repetition.
    CaptureInRepetition,
    /// `SFX-IR-007`: an inconsistent policy combination.
    InconsistentPolicies,
    /// `SFX-PRIM-004`: the stops of `text up to` overlap: one is a prefix of,
    /// or occurs inside, another.
    OverlappingStops,
    /// `SFX-IR-005`: `the same text as` names a capture that is undefined,
    /// defined later, or in another branch.
    BadReference,
    /// `SFX-PRIM-003`: `the same text as` under a `search` extent.
    SameTextInSearch,
    /// `SFX-PRIM-005`: the referenced capture may be longer than
    /// `max_same_text_length`, or has no bound.
    SameTextTooLong,
    /// `SFX-PRIM-006`: something up to and including the referenced capture
    /// can read a text two ways.
    AmbiguousBeforeCapture,
    /// `SFX-PRIM-008`: the referenced capture is not present on every path
    /// that reaches the reference.
    CaptureNotPresent,
    /// `SFX-M1-001`: a construct this milestone does not implement. SAFEX21
    /// defines no ID for this; it disappears as the constructs land.
    NotSupportedInM1,
    /// `SFX-LIM-002`: the IR exceeds a size or depth budget.
    ParseLimit,
    /// `SFX-LIM-003`: a repetition bound, or the longest text of a window, is
    /// too large.
    RepeatLimit,
    /// `SFX-LIM-004`: lowering would exceed a compile budget.
    CompileLimit,
    /// `SFX-LIM-006`: a program no call could run, because one search's
    /// workspace exceeds `max_vm_workspace_bytes`.
    WorkspaceLimit,
    /// `SFX-LIM-007`: the ambiguity check ran out of budget, so the pattern
    /// was not analysed and is refused.
    AmbiguityCheckLimit,
    /// `SFX-AMBIG-001`: neighbouring steps can divide the same text two ways.
    AmbiguousSteps,
    /// `SFX-AMBIG-002`: two branches of a choice match the same text.
    AmbiguousChoice,
    /// `SFX-AMBIG-003`: a repeated step matches its own text two ways.
    AmbiguousRepetition,
    /// `SFX-INT-001`: the compiler produced an invalid program. A bug here,
    /// never a user's mistake.
    CompilerInvariant,
}

impl DiagnosticId {
    /// The stable string form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MalformedIr => "SFX-IR-001",
            Self::UnknownVersion => "SFX-IR-002",
            Self::Placement => "SFX-IR-003",
            Self::CaptureInRepetition => "SFX-IR-004",
            Self::InconsistentPolicies => "SFX-IR-007",
            Self::OverlappingStops => "SFX-PRIM-004",
            Self::BadReference => "SFX-IR-005",
            Self::SameTextInSearch => "SFX-PRIM-003",
            Self::SameTextTooLong => "SFX-PRIM-005",
            Self::AmbiguousBeforeCapture => "SFX-PRIM-006",
            Self::CaptureNotPresent => "SFX-PRIM-008",
            Self::NotSupportedInM1 => "SFX-M1-001",
            Self::ParseLimit => "SFX-LIM-002",
            Self::RepeatLimit => "SFX-LIM-003",
            Self::CompileLimit => "SFX-LIM-004",
            Self::WorkspaceLimit => "SFX-LIM-006",
            Self::AmbiguityCheckLimit => "SFX-LIM-007",
            Self::AmbiguousSteps => "SFX-AMBIG-001",
            Self::AmbiguousChoice => "SFX-AMBIG-002",
            Self::AmbiguousRepetition => "SFX-AMBIG-003",
            Self::CompilerInvariant => "SFX-INT-001",
        }
    }
}

/// Why a pattern was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    /// Stable identifier.
    pub id: DiagnosticId,
    /// Child indices from the root to the node; empty for the root or for a
    /// whole-pattern problem.
    pub path: Vec<usize>,
    /// The front end's span for that node, if the problem has a node.
    pub span: Option<Span>,
    /// One sentence.
    pub explanation: &'static str,
    /// For `SFX-AMBIG-*`: the shortest witness and its two readings.
    ///
    /// The witness is input text made up by the checker from the pattern's
    /// own characters. `Display` never prints it; a front end that does must
    /// escape it (SAFEX20 §3).
    pub ambiguity: Option<Box<Ambiguity>>,
}

impl CompileError {
    pub(crate) fn global(id: DiagnosticId, explanation: &'static str) -> Self {
        Self {
            id,
            path: Vec::new(),
            span: None,
            explanation,
            ambiguity: None,
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.id.as_str(), self.explanation)
    }
}

impl std::error::Error for CompileError {}

/// The runtime resource that ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchResource {
    /// `max_input_bytes`.
    InputBytes,
    /// `max_decode_steps`.
    DecodeSteps,
    /// `max_match_steps`.
    MatchSteps,
    /// `max_live_threads`.
    LiveThreads,
    /// `max_vm_workspace_bytes`.
    WorkspaceBytes,
    /// `max_iteration_steps`.
    IterationSteps,
    /// `max_matches`.
    Matches,
    /// `max_output_bytes`.
    OutputBytes,
    /// `max_result_bytes`.
    ResultBytes,
    /// `max_template_parts`.
    TemplateParts,
}

/// An operation on a checked pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// [`crate::CheckedPattern::is_match`].
    Matches,
    /// [`crate::CheckedPattern::find`].
    Find,
    /// [`crate::CheckedPattern::find_all`].
    FindAll,
    /// [`crate::CheckedPattern::split`].
    Split,
    /// [`crate::CheckedPattern::replace`].
    Replace,
}

/// Why an operation stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchError {
    /// A budget ran out.
    LimitExceeded {
        /// Which one.
        resource: MatchResource,
        /// Its configured value.
        limit: u64,
    },
    /// `SFX-OP-001`: the pattern's allowed-operations set excludes this call.
    OperationNotAllowed {
        /// What was called.
        operation: Operation,
    },
    /// A replacement template names a capture the pattern does not have.
    UnknownCapture {
        /// Index of the template part.
        part: usize,
    },
    /// The allocator refused a workspace reservation.
    AllocationFailed,
    /// `SFX-INT-001`: the VM found its own state impossible (a referenced
    /// capture longer than the compiler allowed). A bug here, and the call
    /// stops rather than answer.
    Invariant,
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LimitExceeded { resource, limit } => {
                write!(f, "{resource:?} limit exceeded ({limit})")
            }
            Self::OperationNotAllowed { operation } => {
                write!(
                    f,
                    "SFX-OP-001: {operation:?} is not allowed for this pattern"
                )
            }
            Self::UnknownCapture { part } => {
                write!(f, "template part {part} names an unknown capture")
            }
            Self::AllocationFailed => f.write_str("could not reserve VM workspace"),
            Self::Invariant => f.write_str("SFX-INT-001: the VM reached an impossible state"),
        }
    }
}

impl std::error::Error for MatchError {}
