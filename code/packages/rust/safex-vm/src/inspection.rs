//! # Read-only VM instruction inspection, separately from execution
//!
//! The engine supplies the actual validated program; the host supplies a bounded
//! visitor. Records contain opcode names and logical charges, never raw pattern
//! literals, input or captures. A visitor can refuse delivery, but cannot alter
//! the program or authorize an executor. This is not native disassembly.

use crate::program::Program;
use std::fmt;

/// A bound on records delivered during one explicit inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionLimits {
    /// Checked before calling the visitor for the next instruction.
    pub max_instructions: usize,
}

impl Default for InspectionLimits {
    fn default() -> Self {
        Self {
            max_instructions: 65_536,
        }
    }
}

/// Immutable metadata for one instruction of the validated VM program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VmInstruction {
    pc: usize,
    opcode: &'static str,
    program_weight: u64,
    thread_charge: u64,
}

impl VmInstruction {
    /// Instruction index, starting at zero.
    pub const fn pc(self) -> usize {
        self.pc
    }

    /// VM opcode name; no literal, class contents or input payload is exposed.
    pub const fn opcode(self) -> &'static str {
        self.opcode
    }

    /// Weight in the modelled program bound, not a hardware instruction count.
    pub const fn program_weight(self) -> u64 {
        self.program_weight
    }

    /// The reference thread charge; scans/windows can charge other work elsewhere.
    pub const fn thread_charge(self) -> u64 {
        self.thread_charge
    }
}

/// A caller-owned visitor's explicit refusal; no unbounded diagnostic is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionRefusal;

/// An injected sink for ordered VM instruction records.
///
/// The visitor is not retained or used while matching. Its own work, allocations,
/// host services and panics are the caller's responsibility, outside VM budgets.
pub trait InstructionVisitor {
    /// Receive one record, or stop delivery with a typed refusal.
    fn visit(&mut self, instruction: VmInstruction) -> Result<(), InspectionRefusal>;
}

/// Completion information for the full VM program; this is not an execution trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionSummary {
    isa_version: u32,
    instruction_count: usize,
    delivered: usize,
}

impl InspectionSummary {
    /// Version of the VM's instruction set, not a CPU ISA identifier.
    pub const fn isa_version(self) -> u32 {
        self.isa_version
    }

    /// Total instructions in the inspected program.
    pub const fn instruction_count(self) -> usize {
        self.instruction_count
    }

    /// Successfully delivered instructions; full inspection returns the total.
    pub const fn delivered(self) -> usize {
        self.delivered
    }
}

/// Why inspection ended before complete delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionFailure {
    /// The next record would exceed `max_instructions`.
    InstructionLimit,
    /// The visitor refused a delivered record.
    VisitorRefused,
}

/// A bounded inspection failure, with no source or input text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InspectionError {
    failure: InspectionFailure,
    at: usize,
    delivered: usize,
    instruction_count: usize,
    limit: usize,
}

impl InspectionError {
    /// Stable identifier, distinct from matching/compilation failures.
    pub const fn code(self) -> &'static str {
        match self.failure {
            InspectionFailure::InstructionLimit => "SFX-INSPECT-001",
            InspectionFailure::VisitorRefused => "SFX-INSPECT-002",
        }
    }

    /// Whether the limit or visitor stopped delivery.
    pub const fn failure(self) -> InspectionFailure {
        self.failure
    }

    /// PC of the undelivered or refused instruction.
    pub const fn at(self) -> usize {
        self.at
    }

    /// Records delivered, including the record a visitor refused.
    pub const fn delivered(self) -> usize {
        self.delivered
    }

    /// Total instructions in the program, regardless of partial delivery.
    pub const fn instruction_count(self) -> usize {
        self.instruction_count
    }

    /// The configured record bound.
    pub const fn limit(self) -> usize {
        self.limit
    }
}

impl fmt::Display for InspectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        f.write_str(": ")?;
        f.write_str(match self.failure {
            InspectionFailure::InstructionLimit => "the instruction inspection limit was reached",
            InspectionFailure::VisitorRefused => "the instruction visitor refused a record",
        })
    }
}

impl std::error::Error for InspectionError {}

/// Visit the engine's program without copying or changing it. Limit checks occur
/// before the next callback; a visitor refusal includes that one delivery.
pub(crate) fn inspect(
    program: &Program,
    limits: InspectionLimits,
    visitor: &mut dyn InstructionVisitor,
) -> Result<InspectionSummary, InspectionError> {
    let count = program.insts.len();
    for (pc, &inst) in program.insts.iter().enumerate() {
        if pc >= limits.max_instructions {
            return Err(InspectionError {
                failure: InspectionFailure::InstructionLimit,
                at: pc,
                delivered: pc,
                instruction_count: count,
                limit: limits.max_instructions,
            });
        }
        let record = VmInstruction {
            pc,
            opcode: inst.name(),
            program_weight: program.weight(inst),
            thread_charge: program.thread_cost(inst),
        };
        if visitor.visit(record).is_err() {
            return Err(InspectionError {
                failure: InspectionFailure::VisitorRefused,
                at: pc,
                // `pc < count`, so this is at most the existing Vec length.
                delivered: pc + 1,
                instruction_count: count,
                limit: limits.max_instructions,
            });
        }
    }
    Ok(InspectionSummary {
        isa_version: program.version,
        instruction_count: count,
        delivered: count,
    })
}
