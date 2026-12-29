//! # A checked literal plan is data, not execution authority
//!
//! Recognize the actual reference instructions, bound the work and storage,
//! check an injected proposal, then fill owned storage ourselves. The builder
//! and allocator never receive the pattern's literal. Nothing here knows a CPU
//! vector width, probes a device, or changes how matching runs.

use crate::ir::Extent;
use crate::program::{Assertion, Inst, Program};
use std::fmt;

/// Preparation bounds, independent of per-call match budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanLimits {
    /// Maximum reference instructions inspected before any provider is called.
    pub max_instructions: usize,
    /// Maximum retained literal-buffer capacity, excluding allocator metadata.
    pub max_literal_bytes: usize,
}
impl Default for PlanLimits {
    fn default() -> Self {
        Self {
            max_instructions: 65_536,
            max_literal_bytes: 65_536,
        }
    }
}

/// A computation profile, independent of its eventual execution target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkProfile {
    /// Nonempty ASCII literal under WholeText, without captures or extra effects.
    WholeTextAsciiLiteral,
}

/// Engine-derived shape facts, with no pattern or input payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanFacts {
    isa_version: u32,
    instruction_count: usize,
    literal_bytes: usize,
}
impl PlanFacts {
    /// Reference instruction-set version, not a CPU ISA.
    pub const fn isa_version(self) -> u32 {
        self.isa_version
    }
    /// Total reference instructions.
    pub const fn instruction_count(self) -> usize {
        self.instruction_count
    }
    /// Bytes in the admitted ASCII literal.
    pub const fn literal_bytes(self) -> usize {
        self.literal_bytes
    }
}

/// Untrusted declarative proposal; the core checks every field before storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanProposal {
    /// Proposed computation profile, not an executable backend.
    pub profile: BulkProfile,
    /// Must match the owning reference program's version.
    pub isa_version: u32,
    /// Must match the owning reference program's instruction count.
    pub instruction_count: usize,
    /// Must match the actual instruction payload length.
    pub literal_bytes: usize,
}
impl From<PlanFacts> for PlanProposal {
    fn from(facts: PlanFacts) -> Self {
        Self {
            profile: BulkProfile::WholeTextAsciiLiteral,
            isa_version: facts.isa_version,
            instruction_count: facts.instruction_count,
            literal_bytes: facts.literal_bytes,
        }
    }
}

/// Injected planning policy. Work/panics belong to the caller, not match budgets.
pub trait PlanBuilder {
    /// Propose checked metadata, or decline. The provider is never retained.
    fn propose(&self, facts: PlanFacts) -> Option<PlanProposal>;
}
/// Propose the sole currently admitted profile.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultPlanBuilder;
impl PlanBuilder for DefaultPlanBuilder {
    fn propose(&self, facts: PlanFacts) -> Option<PlanProposal> {
        Some(facts.into())
    }
}

/// A storage provider's bounded refusal, without arbitrary diagnostic text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanRefusal;

/// Transfer an empty owned buffer with at least the requested capacity.
///
/// The engine checks the buffer independently. Provider allocations, work and
/// panics are caller-owned; a retained-capacity cap cannot bound arbitrary host
/// peak allocation. No provider is retained or used during matching.
pub trait PlanStorage {
    /// Allocate storage without receiving pattern/source/input payloads.
    fn allocate(&mut self, bytes: usize) -> Result<Vec<u8>, PlanRefusal>;
}
/// Fallible standard-vector storage, without any host I/O or target discovery.
#[derive(Clone, Copy, Debug, Default)]
pub struct VecPlanStorage;
impl PlanStorage for VecPlanStorage {
    fn allocate(&mut self, bytes: usize) -> Result<Vec<u8>, PlanRefusal> {
        let mut buffer = Vec::new();
        buffer.try_reserve_exact(bytes).map_err(|_| PlanRefusal)?;
        Ok(buffer)
    }
}

/// Immutable preparation metadata; this is not proof of accelerated execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulkPlanInfo {
    facts: PlanFacts,
    retained_literal_bytes: usize,
}
impl BulkPlanInfo {
    /// The admitted computation profile.
    pub const fn profile(self) -> BulkProfile {
        BulkProfile::WholeTextAsciiLiteral
    }
    /// Reference VM ISA version.
    pub const fn isa_version(self) -> u32 {
        self.facts.isa_version
    }
    /// Reference instruction count.
    pub const fn instruction_count(self) -> usize {
        self.facts.instruction_count
    }
    /// Actual literal length.
    pub const fn literal_bytes(self) -> usize {
        self.facts.literal_bytes
    }
    /// Retained vector capacity, not total process or allocator memory.
    pub const fn retained_literal_bytes(self) -> usize {
        self.retained_literal_bytes
    }
}

/// Why preparation was refused. No refusal changes existing configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanningFailure {
    /// Reference instruction inspection exceeds its cap.
    InstructionLimit,
    /// The actual reference program is outside the admitted profile.
    Unsupported,
    /// The literal length exceeds its cap.
    LiteralLimit,
    /// The builder declined the eligible facts.
    PlannerDeclined,
    /// Proposal fields disagree with engine-derived facts.
    ProposalMismatch,
    /// Storage allocation was refused.
    StorageRefused,
    /// Buffer length or capacity violates the storage contract.
    InvalidStorage,
}
/// A fixed-size preparation error with no raw pattern or input text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanningError(PlanningFailure);
impl PlanningError {
    /// Typed refusal reason.
    pub const fn failure(self) -> PlanningFailure {
        self.0
    }
    /// Stable preparation error identifier.
    pub const fn code(self) -> &'static str {
        match self.0 {
            PlanningFailure::InstructionLimit => "SFX-PLAN-001",
            PlanningFailure::Unsupported => "SFX-PLAN-002",
            PlanningFailure::LiteralLimit => "SFX-PLAN-003",
            PlanningFailure::PlannerDeclined => "SFX-PLAN-004",
            PlanningFailure::ProposalMismatch => "SFX-PLAN-005",
            PlanningFailure::StorageRefused => "SFX-PLAN-006",
            PlanningFailure::InvalidStorage => "SFX-PLAN-007",
        }
    }
}
impl fmt::Display for PlanningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: bulk plan preparation was refused", self.code())
    }
}
impl std::error::Error for PlanningError {}

/// Private and stored only beside the immutable program from which it was made.
#[derive(Clone, Debug)]
pub(crate) struct BulkPlan {
    facts: PlanFacts,
    literal: Vec<u8>,
}
impl BulkPlan {
    pub(crate) fn literal(&self) -> &[u8] {
        &self.literal
    }
    pub(crate) fn info(&self) -> BulkPlanInfo {
        BulkPlanInfo {
            facts: self.facts,
            retained_literal_bytes: self.literal.capacity(),
        }
    }
}

// A newer VM ISA must not silently inherit this profile's charge schedule.
const LITERAL_PLAN_ISA_VERSION: u32 = 1;

fn literal_header(program: &Program) -> bool {
    // No `..`: adding a reference-header field forces an explicit eligibility
    // review. Policies are already validated and the literal has no competing
    // paths; the instruction shape is checked separately below.
    let Program {
        version,
        extent,
        policies: _,
        insts: _,
        classes,
        tables,
        scans,
        looks,
        obliging,
        slot_count,
        history,
        trimmed,
    } = program;
    *version == LITERAL_PLAN_ISA_VERSION
        && *extent == Extent::WholeText
        && *slot_count == 0
        && !*obliging
        && !*history
        && trimmed.is_empty()
        && classes.is_empty()
        && tables.is_empty()
        && scans.is_empty()
        && looks.is_empty()
}

pub(crate) fn prepare(
    program: &Program,
    limits: PlanLimits,
    builder: &dyn PlanBuilder,
    storage: &mut dyn PlanStorage,
) -> Result<BulkPlan, PlanningError> {
    use PlanningFailure as F;
    let count = program.insts.len();
    if count > limits.max_instructions {
        return Err(PlanningError(F::InstructionLimit));
    }
    // Subtraction and slicing happen only after the minimum shape is known.
    if !literal_header(program)
        || count < 4
        || !matches!(program.insts[0], Inst::Assert(Assertion::StartOfText))
        || !matches!(program.insts[count - 2], Inst::Assert(Assertion::EndOfText))
        || !matches!(program.insts[count - 1], Inst::Match)
        || !program.insts[1..count - 2]
            .iter()
            .all(|inst| matches!(inst, Inst::Char(c) if c.is_ascii()))
    {
        return Err(PlanningError(F::Unsupported));
    }
    let facts = PlanFacts {
        isa_version: program.version,
        instruction_count: count,
        literal_bytes: count - 3,
    };
    if facts.literal_bytes > limits.max_literal_bytes {
        return Err(PlanningError(F::LiteralLimit));
    }
    let proposal = builder
        .propose(facts)
        .ok_or(PlanningError(F::PlannerDeclined))?;
    if proposal != PlanProposal::from(facts) {
        return Err(PlanningError(F::ProposalMismatch));
    }
    let mut literal = storage
        .allocate(facts.literal_bytes)
        .map_err(|_| PlanningError(F::StorageRefused))?;
    if !literal.is_empty()
        || literal.capacity() < facts.literal_bytes
        || literal.capacity() > limits.max_literal_bytes
    {
        return Err(PlanningError(F::InvalidStorage));
    }
    // The exact shape was checked above. Filling uses only the program itself,
    // never bytes or instructions supplied by a planning/storage provider.
    for inst in &program.insts[1..count - 2] {
        if let Inst::Char(c) = inst {
            literal.push(*c as u8);
        }
    }
    Ok(BulkPlan { facts, literal })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CheckedPattern, Ir, Limits};

    #[test]
    fn payload_is_filled_from_the_owning_program_including_every_ascii_byte() {
        let text: String = (0..=127).map(char::from).collect();
        let mut ir = Ir::new();
        let root = ir.literal(&text);
        let checked =
            CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default())
                .unwrap();
        let plan = prepare(
            checked.program(),
            PlanLimits::default(),
            &DefaultPlanBuilder,
            &mut VecPlanStorage,
        )
        .unwrap();
        assert_eq!(plan.literal, text.as_bytes());
        assert_eq!(plan.info().literal_bytes(), text.len());
        let cloned = checked.with_limits(checked.limits());
        let other = prepare(
            cloned.program(),
            PlanLimits::default(),
            &DefaultPlanBuilder,
            &mut VecPlanStorage,
        )
        .unwrap();
        assert_eq!(other.literal, plan.literal);
    }

    #[test]
    fn a_future_isa_does_not_automatically_inherit_the_literal_profile() {
        let mut ir = Ir::new();
        let root = ir.literal("ab");
        let checked =
            CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default())
                .unwrap();
        // Owned fault fixture, not a new public unchecked-program constructor.
        let mut future = checked.program().clone();
        future.version = LITERAL_PLAN_ISA_VERSION + 1;
        let error = prepare(
            &future,
            PlanLimits::default(),
            &DefaultPlanBuilder,
            &mut VecPlanStorage,
        )
        .unwrap_err();
        assert_eq!(error.failure(), PlanningFailure::Unsupported);
    }
}
