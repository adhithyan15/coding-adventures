//! The mandatory IIR verifier (LANG107 §2).
//!
//! # Why a verifier
//!
//! Every language front end hands the rest of the pipeline an [`IIRModule`].
//! The interpreter, the JIT and eight back ends then read it, and each one used
//! to make its own guess about a malformed module: which of two equal labels a
//! branch means, what a missing argument holds, what happens at the end of a
//! function with no `ret`. Different guesses give different answers for the
//! same program.
//!
//! This module decides those questions once. A module either passes every rule
//! below, or it is refused with a typed error that says what is wrong and
//! where. Nothing is repaired and nothing is guessed.
//!
//! # The rules
//!
//! | Rule | Meaning | Variant(s) |
//! |------|---------|------------|
//! | V01 | function names are unique | `DuplicateFunction` |
//! | V02 | the entry point exists | `MissingEntryPoint` |
//! | V03 | every export names a function | `ExportNotFound` |
//! | V04 | public export names are unique | `DuplicateExport` |
//! | V05 | the string ceiling is in range | `StrCeilingTooLarge` |
//! | V06 | no literal is longer than the ceiling | `StrLiteralTooLong` |
//! | V07 | raw bytes only in `str_const` | `MisplacedBytesOperand` |
//! | V08 | import local names are unambiguous | `BadImport` |
//! | V10 | every op exists and is allowed here | `UnknownOp`, `ExperimentalOp`, `LoweredOnlyOp`, `ExtensionShadowsStandardOp` |
//! | V11 | `call_builtin` names its builtin | `MalformedBuiltinCall` |
//! | V12 | operand count | `WrongArity` |
//! | V13 | operand kinds | `WrongOperandKind` |
//! | V14 | `dest` present or absent as required | `DestMissing`, `DestForbidden` |
//! | V15 | labels are well formed and unique | `MalformedLabel`, `DuplicateLabel` |
//! | V16 | branch operands: `jmp L`, `jmp_if_* cond, L` | `BadBranchOperand` |
//! | V17 | branch targets exist | `UndefinedLabel` |
//! | V18 | `catch` / `landingpad` structure | `MalformedCatch`, `MissingLandingpad`, `StrayLandingpad` |
//! | V19 | `call` targets exist | `UnknownCallee` |
//! | V20 | call arity matches | `CallArity` |
//! | V21 | closure and spawn targets exist | `UnknownCallee` |
//! | V22 | every variable is assigned before it is read, on every path | `UseBeforeDef` |
//! | V23 | no function falls off its end | `EmptyBody`, `FallsOffEnd` |
//! | V24 | type hints parse and fit the stage | `BadTypeHint` |
//! | V25 | resource ceilings | `LimitExceeded` |
//!
//! The shapes of ops (arity, operand kinds, `dest`) are not written here. They
//! are read from [`crate::op_registry`]: `STANDARD_OPS` for the computational
//! vocabulary and `STRUCTURAL_OPS` for control flow, calls, memory and the
//! rest.
//!
//! # Two ways in
//!
//! - [`verify`] / [`verify_with`] borrow a module and return every error found
//!   (up to a cap). Use these in tools and corpus reports.
//! - [`verify_portable`] takes ownership and returns a [`VerifiedModule`], a
//!   value that can only be made by passing the verifier. A consumer that asks
//!   for one in its signature cannot be handed an unchecked module.
//!
//! # Promises
//!
//! `verify` never panics, never mutates its input, returns errors in a
//! deterministic order (module rules, then function order, then instruction
//! index, then rule), and uses `O(n log n)` time apart from the flow analysis
//! of V22, whose memory and work are capped ([`MAX_FLOW_WORDS`],
//! [`MAX_FLOW_WORK`], [`MAX_EXCEPTION_EDGES`], and for the module as a whole
//! [`MAX_MODULE_FLOW_WORK`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;

use crate::exception_kind::{is_trap_kind, CATCH_ANY, TRAP_KIND};
use crate::function::{IIRFunction, MAX_FRAME_REGISTERS};
use crate::instr::{IIRInstr, Operand};
use crate::module::{IIRModule, STR_MAX_BYTES};
use crate::op_registry::{lookup, lookup_structural, DestRule, OpKind, OpSpec};
use crate::opcodes::is_terminator;

pub use crate::op_registry::OperandKind;

// ---------------------------------------------------------------------------
// Ceilings (LANG107 §2.10)
// ---------------------------------------------------------------------------

/// Most functions in one module.
pub const MAX_FUNCTIONS: usize = 1 << 16;
/// Most instructions in one function.
pub const MAX_INSTRUCTIONS: usize = 1 << 20;
/// Most operands on one instruction.
pub const MAX_OPERANDS: usize = 1 << 16;
/// Longest identifier (module, function, variable, label, op, …) in bytes.
pub const MAX_IDENTIFIER_BYTES: usize = 4096;
/// Longest type hint in bytes.
pub const MAX_TYPE_HINT_BYTES: usize = 4096;
/// Most parameters on one function.
pub const MAX_PARAMS: usize = 1 << 16;
/// Most type nodes in one hint: `ref<array<u8>>` has three.
pub const MAX_TYPE_DEPTH: usize = 16;
/// Most errors a [`VerifyReport`] stores; the rest are only counted.
pub const MAX_VERIFY_ERRORS: usize = 100;
/// V22 memory bound: basic blocks × 64-bit words per variable set.
pub const MAX_FLOW_WORDS: u64 = 1 << 22;
/// V22 time bound for one function, in 64-bit word operations.
pub const MAX_FLOW_WORK: u64 = 1 << 28;
/// V22 time bound for the whole module, in the same unit. Without it the work
/// would be [`MAX_FUNCTIONS`] times [`MAX_FLOW_WORK`].
pub const MAX_MODULE_FLOW_WORK: u64 = 1 << 29;
/// V22 bound on `catch`-to-handler edges.
pub const MAX_EXCEPTION_EDGES: u64 = 1 << 18;

// ---------------------------------------------------------------------------
// Stages and options
// ---------------------------------------------------------------------------

/// One way of running a module (LANG107 §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnId {
    /// The `vm-core` interpreter.
    Vm,
    /// The JIT.
    Jit,
    /// Native ahead-of-time code.
    NativeAot,
    /// LLVM.
    Llvm,
    /// WebAssembly.
    Wasm,
    /// The JVM.
    Jvm,
    /// The CLR.
    Clr,
    /// The BEAM.
    Beam,
}

/// Which stage to check (LANG107 §2.11).
///
/// `Portable` is what a front end emits. `Lowered` is what one column's
/// lowering produces; it may hold `lowered_only` ops, unregistered builtins
/// and the hint `any`. Per-column op-support, feature and limit tables are not
/// part of this crate yet, so `Lowered` checks only the generic rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageId {
    /// Front-end output and optimizer output.
    #[default]
    Portable,
    /// After a column's lowering.
    Lowered(ColumnId),
}

/// An opcode a consumer registers itself (`VMCore::register_opcode`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionOp {
    /// The mnemonic. It must not be a registry name.
    pub name: String,
    /// Fewest operands.
    pub min_srcs: usize,
    /// Most operands.
    pub max_srcs: usize,
    /// The `dest` rule.
    pub dest: DestRule,
}

/// What the caller allows. The default is the strictest: portable, no
/// extensions, no experimental ops.
#[derive(Debug, Clone, Copy, Default)]
pub struct VerifyOptions<'a> {
    /// Which stage to check.
    pub stage: StageId,
    /// Consumer-registered opcodes.
    pub extension_ops: &'a [ExtensionOp],
    /// Accept the reserved (experimental) ops.
    pub experimental: bool,
}

// ---------------------------------------------------------------------------
// Error building blocks
// ---------------------------------------------------------------------------

/// A bounded copy of a name taken from the module.
///
/// A hostile module can hold a name of any length. Errors keep at most 64
/// bytes of it, so a report's size does not depend on the input's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(String);

impl Name {
    /// Copy `s`, cutting it at a character boundary if it is long.
    pub fn new(s: &str) -> Self {
        const KEEP: usize = 64;
        if s.len() <= KEEP {
            return Name(s.to_string());
        }
        let mut end = KEEP;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        Name(format!("{}...({} bytes)", &s[..end], s.len()))
    }

    /// The (possibly shortened) text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

/// Where an error is. A fault in a function's signature (a parameter type, a
/// function-wide ceiling) has `op` = `"<signature>"` and `index` 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The function's name.
    pub function: Name,
    /// Instruction index within the function.
    pub index: usize,
    /// The instruction's op.
    pub op: Name,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "function {} at {} ({})", self.function, self.index, self.op)
    }
}

/// The rule an error breaks. V09 is not assigned by LANG107.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[allow(missing_docs)] // The table at the top of this module documents each.
#[rustfmt::skip]
pub enum RuleId {
    V01, V02, V03, V04, V05, V06, V07, V08, V10, V11, V12, V13, V14, V15, V16,
    V17, V18, V19, V20, V21, V22, V23, V24, V25,
}

impl RuleId {
    /// The stable error code, `IIR-V022` for V22. Codes are append-only.
    pub fn code(self) -> ErrorCode {
        use RuleId::*;
        ErrorCode(match self {
            V01 => "IIR-V001", V02 => "IIR-V002", V03 => "IIR-V003", V04 => "IIR-V004",
            V05 => "IIR-V005", V06 => "IIR-V006", V07 => "IIR-V007", V08 => "IIR-V008",
            V10 => "IIR-V010", V11 => "IIR-V011", V12 => "IIR-V012", V13 => "IIR-V013",
            V14 => "IIR-V014", V15 => "IIR-V015", V16 => "IIR-V016", V17 => "IIR-V017",
            V18 => "IIR-V018", V19 => "IIR-V019", V20 => "IIR-V020", V21 => "IIR-V021",
            V22 => "IIR-V022", V23 => "IIR-V023", V24 => "IIR-V024", V25 => "IIR-V025",
        })
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// A stable error code (LANG107 §2.13 E4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ErrorCode(pub &'static str);

/// A trap kind name. No verifier error is a program trap, so
/// [`VerifyError::trap_kind`] always returns `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrapKind(pub &'static str);

/// Which ceiling a [`VerifyError::LimitExceeded`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitId {
    /// Distinct registers named by a function (parameters plus `dest`s).
    RegistersPerFunction,
    /// A function's `register_count` field.
    RegisterCount,
    /// The literal index of `load_reg` / `store_reg`.
    RegisterIndex,
    /// Functions in the module.
    Functions,
    /// Instructions in a function.
    InstructionsPerFunction,
    /// Operands on an instruction.
    OperandsPerInstruction,
    /// Bytes in an identifier.
    IdentifierBytes,
    /// Bytes in a type hint.
    TypeHintBytes,
    /// Parameters of a function.
    ParamsPerFunction,
    /// The V22 flow analysis budget of one function.
    FlowAnalysis,
    /// The V22 flow analysis budget of the whole module. Reported once, on the
    /// function that passed it; the flow rules are not run after that.
    ModuleFlowAnalysis,
}

// ---------------------------------------------------------------------------
// VerifyError
// ---------------------------------------------------------------------------

/// One broken rule, with the values that broke it (LANG107 §2.2).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)] // Fields are named for the values they hold.
pub enum VerifyError {
    /// V01: two functions share a name.
    DuplicateFunction { name: Name },
    /// V02: `entry_point` names no function.
    MissingEntryPoint { name: Name },
    /// V03: an export names no function.
    ExportNotFound { name: Name },
    /// V04: two exports share a public name.
    DuplicateExport { public_name: Name },
    /// V05: `str_max_bytes` is above the registry ceiling.
    StrCeilingTooLarge { got: u64, max: u64 },
    /// V06: a `str_const` literal is longer than the module's ceiling.
    StrLiteralTooLong { at: Location, len: u64, max: u64 },
    /// V07: a raw-byte operand outside `str_const`'s literal.
    MisplacedBytesOperand { at: Location, operand: usize },
    /// V08: an import's local name is repeated or equals a local function.
    BadImport { local_name: Name },
    /// V10: the op is not in any table.
    UnknownOp { at: Location },
    /// V10: a reserved op without the opt-in.
    ExperimentalOp { at: Location },
    /// V10: a lowered-only form in a portable module.
    LoweredOnlyOp { at: Location },
    /// V10: an extension op uses a registry name.
    ExtensionShadowsStandardOp { name: Name },
    /// V11: `call_builtin` without a builtin name.
    MalformedBuiltinCall { at: Location },
    /// V12: wrong number of operands. `max` is `usize::MAX` if unbounded.
    WrongArity { at: Location, got: usize, min: usize, max: usize },
    /// V13: an operand of the wrong kind.
    WrongOperandKind { at: Location, operand: usize, want: OperandKind, got: OperandKind },
    /// V14: the op writes a result but names no `dest`.
    DestMissing { at: Location },
    /// V14: the op writes no result but names a `dest`.
    DestForbidden { at: Location, dest: Name },
    /// V15: `label` without exactly one `Var` operand.
    MalformedLabel { at: Location },
    /// V15: a label defined twice.
    DuplicateLabel { at: Location, label: Name, first: usize },
    /// V16: a branch condition or label operand that is not a `Var`.
    BadBranchOperand { at: Location, operand: usize },
    /// V17: a branch to a label the function does not define.
    UndefinedLabel { at: Location, label: Name },
    /// V18: a `catch` with a bad kind, bad or misordered labels.
    MalformedCatch { at: Location },
    /// V18: a handler label not followed by `landingpad`.
    MissingLandingpad { at: Location, handler: Name },
    /// V18: a `landingpad` that no `catch` leads to.
    StrayLandingpad { at: Location },
    /// V19, V21: a call, closure or spawn target that does not exist.
    UnknownCallee { at: Location, callee: Name },
    /// V20: a local call with the wrong number of arguments.
    CallArity { at: Location, callee: Name, got: usize, want: usize },
    /// V22: a variable read on a path that never assigned it.
    UseBeforeDef { at: Location, variable: Name },
    /// V23: a function with no instructions.
    EmptyBody { function: Name },
    /// V23: control can run past the last instruction.
    FallsOffEnd { at: Location },
    /// V24: a type hint outside the grammar, or not allowed here.
    BadTypeHint { at: Option<Location>, hint: Name },
    /// V25: a ceiling exceeded.
    LimitExceeded { at: Option<Location>, limit: LimitId, got: u64, max: u64 },
}

impl VerifyError {
    /// The rule this error breaks.
    pub fn rule(&self) -> RuleId {
        use VerifyError::*;
        match self {
            DuplicateFunction { .. } => RuleId::V01,
            MissingEntryPoint { .. } => RuleId::V02,
            ExportNotFound { .. } => RuleId::V03,
            DuplicateExport { .. } => RuleId::V04,
            StrCeilingTooLarge { .. } => RuleId::V05,
            StrLiteralTooLong { .. } => RuleId::V06,
            MisplacedBytesOperand { .. } => RuleId::V07,
            BadImport { .. } => RuleId::V08,
            UnknownOp { .. }
            | ExperimentalOp { .. }
            | LoweredOnlyOp { .. }
            | ExtensionShadowsStandardOp { .. } => RuleId::V10,
            MalformedBuiltinCall { .. } => RuleId::V11,
            WrongArity { .. } => RuleId::V12,
            WrongOperandKind { .. } => RuleId::V13,
            DestMissing { .. } | DestForbidden { .. } => RuleId::V14,
            MalformedLabel { .. } | DuplicateLabel { .. } => RuleId::V15,
            BadBranchOperand { .. } => RuleId::V16,
            UndefinedLabel { .. } => RuleId::V17,
            MalformedCatch { .. } | MissingLandingpad { .. } | StrayLandingpad { .. } => RuleId::V18,
            // V19 and V21 share a variant; the op says which one it was.
            UnknownCallee { at, .. } if at.op.as_str() == "call" => RuleId::V19,
            UnknownCallee { .. } => RuleId::V21,
            CallArity { .. } => RuleId::V20,
            UseBeforeDef { .. } => RuleId::V22,
            EmptyBody { .. } | FallsOffEnd { .. } => RuleId::V23,
            BadTypeHint { .. } => RuleId::V24,
            LimitExceeded { .. } => RuleId::V25,
        }
    }

    /// The stable code of [`VerifyError::rule`].
    pub fn code(&self) -> ErrorCode {
        self.rule().code()
    }

    /// Always `None`: a malformed module is not a program fault.
    pub fn trap_kind(&self) -> Option<TrapKind> {
        None
    }
}

/// Two sentences: what happened, with the values, then the likely cause
/// (LANG107 §2.13 E3).
impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use VerifyError::*;
        write!(f, "{}: ", self.code().0)?;
        match self {
            DuplicateFunction { name } => write!(f, "Two functions are named {name}. The front end emitted a function twice."),
            MissingEntryPoint { name } => write!(f, "The entry point {name} is not a function in this module. The entry function was not emitted or was renamed."),
            ExportNotFound { name } => write!(f, "The export {name} is not a function in this module. The export list is out of date."),
            DuplicateExport { public_name } => write!(f, "The name {public_name} is exported twice. Two exports chose the same alias."),
            StrCeilingTooLarge { got, max } => write!(f, "The string ceiling {got} is above {max}. The module was built with a bad budget."),
            StrLiteralTooLong { at, len, max } => write!(f, "In {at}, a {len}-byte literal exceeds the ceiling of {max}. The source holds a string the module's budget forbids."),
            MisplacedBytesOperand { at, operand } => write!(f, "In {at}, operand {operand} is a raw-byte literal. Only str_const may hold one."),
            BadImport { local_name } => write!(f, "The import local name {local_name} is ambiguous. It repeats another import or a local function."),
            UnknownOp { at } => write!(f, "In {at}, the op is not registered. A front end invented a mnemonic or left a pseudo-op in place."),
            ExperimentalOp { at } => write!(f, "In {at}, the op is experimental. The caller did not opt into reserved ops."),
            LoweredOnlyOp { at } => write!(f, "In {at}, the form is allowed only after column lowering. A front end emitted a back-end detail."),
            ExtensionShadowsStandardOp { name } => write!(f, "The extension op {name} has a registry name. It would change what a standard op means."),
            MalformedBuiltinCall { at } => write!(f, "In {at}, the first operand is not a builtin name. call_builtin needs a Var naming the builtin."),
            WrongArity { at, got, min, max } => write!(f, "In {at}, there are {got} operands but {min} to {max} are allowed. The emitter passed the wrong number."),
            WrongOperandKind { at, operand, want, got } => write!(f, "In {at}, operand {operand} is {got:?} but {want:?} is required. The emitter passed the wrong kind of operand."),
            DestMissing { at } => write!(f, "In {at}, no destination is named. The op produces a value that needs one."),
            DestForbidden { at, dest } => write!(f, "In {at}, the destination {dest} is named. The op produces no value."),
            MalformedLabel { at } => write!(f, "In {at}, the label does not have exactly one name. The emitter built the label wrongly."),
            DuplicateLabel { at, label, first } => write!(f, "In {at}, label {label} was already defined at {first}. A label generator repeated a name."),
            BadBranchOperand { at, operand } => write!(f, "In {at}, branch operand {operand} is not a Var. jmp takes a label and jmp_if takes a condition then a label."),
            UndefinedLabel { at, label } => write!(f, "In {at}, label {label} does not exist in this function. The target was never emitted."),
            MalformedCatch { at } => write!(f, "In {at}, the catch is not (kind, try_end, handler). Its kind or labels are wrong or out of order."),
            MissingLandingpad { at, handler } => write!(f, "In {at}, handler {handler} has no landingpad after it. The handler block was emitted incompletely."),
            StrayLandingpad { at } => write!(f, "In {at}, no catch leads to this landingpad. A handler was emitted without its catch."),
            UnknownCallee { at, callee } => write!(f, "In {at}, {callee} is neither a function nor an import here. The callee was never emitted or declared."),
            CallArity { at, callee, got, want } => write!(f, "In {at}, {callee} takes {want} arguments but {got} were passed. The call and the definition disagree."),
            UseBeforeDef { at, variable } => write!(f, "In {at}, {variable} may be read before it is assigned. At least one path to this point never writes it."),
            EmptyBody { function } => write!(f, "Function {function} has no instructions. Its body was never emitted."),
            FallsOffEnd { at } => write!(f, "In {at}, control can run past the end of the function. A ret or jmp is missing."),
            BadTypeHint { at, hint } => {
                if let Some(at) = at {
                    write!(f, "In {at}, ")?;
                }
                write!(f, "The type hint {hint} is not allowed here. It is outside the grammar or belongs to a later stage.")
            }
            LimitExceeded { at, limit, got, max } => {
                if let Some(at) = at {
                    write!(f, "In {at}, ")?;
                }
                // A negative register index arrives as its two's complement.
                // Every other value is a count and prints unsigned.
                let got = match limit {
                    LimitId::RegisterIndex => i128::from(*got as i64),
                    _ => i128::from(*got),
                };
                write!(f, "{limit:?} is {got} which exceeds {max}. The module is far larger than any front end should emit.")
            }
        }
    }
}

impl std::error::Error for VerifyError {}

// ---------------------------------------------------------------------------
// VerifyReport and the collector
// ---------------------------------------------------------------------------

/// Every error found, in report order, up to [`MAX_VERIFY_ERRORS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    /// Never empty.
    pub errors: Vec<VerifyError>,
    /// How many more were found but not stored.
    pub suppressed: usize,
}

impl fmt::Display for VerifyReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for error in &self.errors {
            writeln!(f, "{error}")?;
        }
        if self.suppressed > 0 {
            writeln!(f, "and {} more", self.suppressed)?;
        }
        Ok(())
    }
}

impl std::error::Error for VerifyReport {}

/// Position in the report: `(function, instruction, rule, arrival)`.
///
/// Module errors use function 0; function `i` uses `i + 1`. A signature error
/// uses instruction 0; instruction `j` uses `j + 1`.
type SortKey = (usize, usize, RuleId, usize);

/// Keeps the `MAX_VERIFY_ERRORS` smallest errors by [`SortKey`].
///
/// Phases find errors out of order (the flow analysis runs after the per
/// instruction checks), so keeping "the first N found" would not keep "the
/// first N of the report". A sorted map that drops its largest entry does, in
/// bounded memory.
#[derive(Default)]
struct Sink {
    kept: BTreeMap<SortKey, VerifyError>,
    seen: usize,
}

impl Sink {
    fn push(&mut self, function: usize, position: usize, error: VerifyError) {
        let key = (function, position, error.rule(), self.seen);
        self.seen += 1;
        self.kept.insert(key, error);
        if self.kept.len() > MAX_VERIFY_ERRORS {
            self.kept.pop_last();
        }
    }

    fn finish(self) -> Result<(), VerifyReport> {
        if self.kept.is_empty() {
            return Ok(());
        }
        let suppressed = self.seen - self.kept.len();
        Err(VerifyReport { errors: self.kept.into_values().collect(), suppressed })
    }
}

// ---------------------------------------------------------------------------
// VerifiedModule (LANG107 §2.11)
// ---------------------------------------------------------------------------

mod sealed {
    pub trait Sealed {}
}

/// A verification stage carried in a type. Sealed: only this crate adds one.
pub trait Stage: sealed::Sealed {}

/// The stage of front-end and optimizer output.
///
/// LANG107 also names a `Lowered` stage. Its constructor, `lower_verify`,
/// needs per-column support tables that do not exist yet, so there is no
/// `VerifiedModule<Lowered>` in this slice rather than one that proves less
/// than its name says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Portable;
impl sealed::Sealed for Portable {}
impl Stage for Portable {}

/// A module that passed the verifier.
///
/// The fields are private, so [`verify_portable`] is the only way to make one:
///
/// ```compile_fail
/// use interpreter_ir::{IIRModule, Portable, VerifiedModule};
/// let forged: VerifiedModule<Portable> = VerifiedModule {
///     module: IIRModule::new("m", "iir"),
///     stage: std::marker::PhantomData,
/// };
/// ```
///
/// There is no mutable access. To change the module, take it back with
/// [`VerifiedModule::into_module`], which gives up the proof, then verify
/// again.
#[derive(Debug, Clone)]
pub struct VerifiedModule<S: Stage> {
    module: IIRModule,
    stage: PhantomData<S>,
}

impl<S: Stage> VerifiedModule<S> {
    /// Read the module.
    pub fn module(&self) -> &IIRModule {
        &self.module
    }

    /// Take the module back, giving up the proof.
    pub fn into_module(self) -> IIRModule {
        self.module
    }
}

/// Verify with the strictest options and wrap the module.
///
/// The error is the first one of the report. Use [`verify_with`] for all of
/// them.
///
/// ```
/// use interpreter_ir::{verify_portable, IIRFunction, IIRInstr, IIRModule};
/// let mut module = IIRModule::new("m", "iir");
/// module.functions.push(IIRFunction::new("main", vec![], "void", vec![
///     IIRInstr::new("ret_void", None, vec![], "void"),
/// ]));
/// let verified = verify_portable(module).unwrap();
/// assert_eq!(verified.module().functions.len(), 1);
/// ```
#[allow(clippy::result_large_err)] // The signature LANG107 §2.11 gives.
pub fn verify_portable(module: IIRModule) -> Result<VerifiedModule<Portable>, VerifyError> {
    match verify(&module) {
        Ok(()) => Ok(VerifiedModule { module, stage: PhantomData }),
        // A report is never empty, so the fallback is unreachable; it is
        // written out so that this function has no panic path at all.
        Err(report) => Err(report.errors.into_iter().next().unwrap_or(VerifyError::EmptyBody {
            function: Name::new(""),
        })),
    }
}

/// Check a module at the portable stage with no extensions.
pub fn verify(module: &IIRModule) -> Result<(), VerifyReport> {
    verify_with(module, &VerifyOptions::default())
}

/// Check a module under the given options.
pub fn verify_with(module: &IIRModule, options: &VerifyOptions<'_>) -> Result<(), VerifyReport> {
    let mut sink = Sink::default();
    let context = check_module(module, options, &mut sink);
    if let Some(context) = context {
        let mut budget = FlowBudget::default();
        for (index, function) in module.functions.iter().enumerate() {
            budget.function = 0;
            FunctionCheck {
                context: &context,
                function,
                order: index + 1,
                sink: &mut sink,
                budget: &mut budget,
            }
            .run();
        }
    }
    sink.finish()
}

// ---------------------------------------------------------------------------
// Module rules: V01–V05, V08, V10 (extensions), V25
// ---------------------------------------------------------------------------

/// What the per-function checks need to know about the whole module.
struct Context<'m> {
    stage: StageId,
    experimental: bool,
    str_ceiling: usize,
    /// Function name → parameter count of its first definition (the one
    /// `vm-core` runs).
    functions: BTreeMap<&'m str, usize>,
    imports: BTreeSet<&'m str>,
    extensions: BTreeMap<&'m str, &'m ExtensionOp>,
}

/// Run the module-level rules. `None` means the module is too large for the
/// per-function checks to be worth running.
fn check_module<'m>(
    module: &'m IIRModule,
    options: &VerifyOptions<'m>,
    sink: &mut Sink,
) -> Option<Context<'m>> {
    let mut module_error = |error| sink.push(0, 0, error);

    if module.functions.len() > MAX_FUNCTIONS {
        module_error(limit(None, LimitId::Functions, module.functions.len(), MAX_FUNCTIONS));
        return None;
    }

    // Module-level identifiers obey the same ceiling as local ones.
    let identifiers = std::iter::once(module.name.as_str())
        .chain(module.entry_point.as_deref())
        .chain(module.exports.iter().flat_map(|e| [Some(e.function_name.as_str()), e.alias.as_deref()]).flatten())
        .chain(module.imports.iter().flat_map(|i| [i.local_name(), &i.module_name, &i.function_name]));
    for name in identifiers {
        if name.len() > MAX_IDENTIFIER_BYTES {
            module_error(limit(None, LimitId::IdentifierBytes, name.len(), MAX_IDENTIFIER_BYTES));
        }
    }

    let mut functions = BTreeMap::new();
    for function in &module.functions {
        let name = function.name.as_str();
        if functions.contains_key(name) {
            module_error(VerifyError::DuplicateFunction { name: Name::new(name) });
        } else {
            functions.insert(name, function.params.len());
        }
    }

    if let Some(entry) = &module.entry_point {
        if !functions.contains_key(entry.as_str()) {
            module_error(VerifyError::MissingEntryPoint { name: Name::new(entry) });
        }
    }

    let mut public_names = BTreeSet::new();
    for export in &module.exports {
        if !functions.contains_key(export.function_name.as_str()) {
            module_error(VerifyError::ExportNotFound { name: Name::new(&export.function_name) });
        }
        if !public_names.insert(export.public_name()) {
            module_error(VerifyError::DuplicateExport {
                public_name: Name::new(export.public_name()),
            });
        }
    }

    if let Some(max) = module.str_max_bytes {
        if max > STR_MAX_BYTES {
            module_error(VerifyError::StrCeilingTooLarge {
                got: max.into(),
                max: STR_MAX_BYTES.into(),
            });
        }
    }

    let mut imports = BTreeSet::new();
    for import in &module.imports {
        let local = import.local_name();
        if !imports.insert(local) || functions.contains_key(local) {
            module_error(VerifyError::BadImport { local_name: Name::new(local) });
        }
    }

    let mut extensions = BTreeMap::new();
    for extension in options.extension_ops {
        let name = extension.name.as_str();
        if lookup(name).is_some() || lookup_structural(name).is_some() {
            module_error(VerifyError::ExtensionShadowsStandardOp { name: Name::new(name) });
        } else {
            extensions.entry(name).or_insert(extension);
        }
    }

    Some(Context {
        stage: options.stage,
        experimental: options.experimental,
        str_ceiling: module.str_ceiling() as usize,
        functions,
        imports,
        extensions,
    })
}

fn limit(at: Option<Location>, limit: LimitId, got: usize, max: usize) -> VerifyError {
    VerifyError::LimitExceeded { at, limit, got: got as u64, max: max as u64 }
}

// ---------------------------------------------------------------------------
// Shapes: what an instruction is allowed to look like
// ---------------------------------------------------------------------------

/// The shape the tables give one instruction.
struct Shape {
    min: usize,
    max: usize,
    dest: DestRule,
    /// Operands before the first one the shape describes: 1 for the builtin
    /// name of a `call_builtin` that invokes a registry entry.
    skip: usize,
    kinds: Kinds,
}

/// Where operand kinds come from.
enum Kinds {
    /// A `STANDARD_OPS` row's descriptive strings.
    Registry(&'static OpSpec),
    /// A `STRUCTURAL_OPS` row.
    Structural(&'static [OperandKind], OperandKind),
    /// Unregistered builtins: every argument is a value.
    Any,
    /// Extension ops. Their operands are not kind-checked: only the
    /// consumer's own `vm-core` handler reads them, so no second engine can
    /// read them differently.
    Extension,
}

impl Shape {
    /// The kind required of operand `index` (counted over all of `srcs`).
    fn want(&self, index: usize) -> OperandKind {
        if index < self.skip {
            return OperandKind::BuiltinName;
        }
        let index = index - self.skip;
        match &self.kinds {
            Kinds::Registry(spec) => match spec.operand_types.get(index).copied() {
                Some("int") | Some("i64") => OperandKind::IntValue,
                Some("f64") => OperandKind::FloatValue,
                Some("num") if matches!(spec.name, "cmp_eq" | "cmp_ne") => OperandKind::NumberOrBool,
                Some("num") => OperandKind::Number,
                Some("str") => OperandKind::StrValue,
                Some("dyn") => OperandKind::DynValue,
                Some("literal") => OperandKind::Literal,
                Some("kind") => OperandKind::TrapKind,
                _ => OperandKind::Value,
            },
            Kinds::Structural(kinds, rest) => kinds.get(index).copied().unwrap_or(*rest),
            Kinds::Any | Kinds::Extension => OperandKind::Value,
        }
    }
}

fn registry_shape(spec: &'static OpSpec, skip: usize) -> Shape {
    Shape {
        min: spec.arity,
        max: spec.arity,
        dest: if spec.dest { DestRule::Required } else { DestRule::Forbidden },
        skip,
        kinds: Kinds::Registry(spec),
    }
}

/// Which `Operand` variant this is.
fn kind_of(operand: &Operand) -> OperandKind {
    match operand {
        Operand::Var(_) => OperandKind::Var,
        Operand::Int(_) => OperandKind::Int,
        Operand::Float(_) => OperandKind::Float,
        Operand::Bool(_) => OperandKind::Bool,
        Operand::Str(_) => OperandKind::Str,
        Operand::Bytes(_) => OperandKind::Bytes,
    }
}

/// Does `operand` satisfy a slot that requires `want`?
///
/// | want         | Var | Int | Float | Bool | Str | Bytes |
/// |--------------|-----|-----|-------|------|-----|-------|
/// | Value        |  y  |  y  |   y   |  y   |     |       |
/// | IntValue     |  y  |  y  |       |      |     |       |
/// | FloatValue   |  y  |     |   y   |      |     |       |
/// | Number       |  y  |  y  |   y   |      |     |       |
/// | StrValue     |  y  |     |       |      |     |       |
/// | DynValue     |  y  |     |       |      |     |       |
/// | Literal      |     |     |       |      |  y  |       |
/// | Name         |     |     |       |      |  y  |       |
/// | FunctionOrStr|  y  |     |       |      |  y  |       |
/// | TypeName     |  y  |     |       |      |     |       |
/// | TrapKind     |     |     |       |      | known kind | |
///
/// # Why a value is never a `Str`
///
/// `vm-core` resolves `Str("x")` in a value slot to the *string* `"x"`. The
/// lift to CIR that `jit-core` and `aot-core` use turns the same operand into
/// `Var("x")`, a *register read*:
///
/// ```text
///   ret Str("x")      interpreter: returns the string "x"
///                     compiled:    returns whatever register x holds
/// ```
///
/// So a `Str` is accepted only where every engine reads the operand itself: a
/// literal or a name. A string *value* is made with `str_const` and then
/// passed around in a register (LANG107 2.4).
fn fits(operand: &Operand, want: OperandKind) -> bool {
    use OperandKind as K;
    let got = kind_of(operand);
    match want {
        K::Value => !matches!(got, K::Str | K::Bytes),
        K::IntValue => matches!(got, K::Var | K::Int),
        K::FloatValue => matches!(got, K::Var | K::Float),
        K::Number => matches!(got, K::Var | K::Int | K::Float),
        K::NumberOrBool => matches!(got, K::Var | K::Int | K::Float | K::Bool),
        K::FunctionOrStr => matches!(got, K::Var | K::Str),
        K::StrValue | K::DynValue | K::Label | K::Function | K::BuiltinName | K::TypeName => got == K::Var,
        K::Literal | K::Name => got == K::Str,
        K::TrapKind => operand.as_str_lit().is_some_and(is_trap_kind),
        exact => got == exact,
    }
}

/// Is a `Var` in a slot of this kind a read of a register?
fn is_read(want: OperandKind) -> bool {
    use OperandKind as K;
    !matches!(
        want,
        K::Label | K::Function | K::FunctionOrStr | K::Name | K::TypeName | K::BuiltinName | K::Literal | K::TrapKind
    )
}

// ---------------------------------------------------------------------------
// Per-function checks
// ---------------------------------------------------------------------------

struct FunctionCheck<'a, 'm> {
    context: &'a Context<'m>,
    function: &'m IIRFunction,
    /// This function's place in the report order (1-based).
    order: usize,
    sink: &'a mut Sink,
    budget: &'a mut FlowBudget,
}

/// The work the flow rules have done, in 64-bit word operations.
///
/// ```text
///   charged                          cost
///   exception edge built             1
///   variable name looked up          1 + its length / 8
///   block state allocated            words + 1
///   block taken off the worklist     words            (a copy of its IN set)
///   edge followed                    2 words + instructions scanned + 1
///                                    (a copy, then the intersection)
/// ```
///
/// `words` is the number of tracked variables divided by 64, rounded up.
#[derive(Default)]
struct FlowBudget {
    function: u64,
    module: u64,
    /// The module budget is spent; no later function is analysed.
    exhausted: bool,
}

/// A spent budget: which one, how much was asked for, and the ceiling.
type OverBudget = (LimitId, u64, u64);

impl FlowBudget {
    fn charge(&mut self, cost: u64) -> Result<(), OverBudget> {
        self.function = self.function.saturating_add(cost);
        self.module = self.module.saturating_add(cost);
        if self.module > MAX_MODULE_FLOW_WORK {
            self.exhausted = true;
            return Err((LimitId::ModuleFlowAnalysis, self.module, MAX_MODULE_FLOW_WORK));
        }
        if self.function > MAX_FLOW_WORK {
            return Err((LimitId::FlowAnalysis, self.function, MAX_FLOW_WORK));
        }
        Ok(())
    }
}

impl<'m> FunctionCheck<'_, 'm> {
    fn at(&self, index: usize) -> Location {
        let op = self.function.instructions.get(index).map_or("", |i| i.op.as_str());
        Location { function: Name::new(&self.function.name), index, op: Name::new(op) }
    }

    fn signature(&self) -> Option<Location> {
        Some(Location {
            function: Name::new(&self.function.name),
            index: 0,
            op: Name::new("<signature>"),
        })
    }

    /// Report against instruction `index`.
    fn report(&mut self, index: usize, error: VerifyError) {
        self.sink.push(self.order, index + 1, error);
    }

    fn report_signature(&mut self, error: VerifyError) {
        self.sink.push(self.order, 0, error);
    }

    fn run(mut self) {
        let function = self.function;
        self.check_signature();

        if function.instructions.len() > MAX_INSTRUCTIONS {
            let at = self.signature();
            self.report_signature(limit(
                at,
                LimitId::InstructionsPerFunction,
                function.instructions.len(),
                MAX_INSTRUCTIONS,
            ));
            return;
        }
        if function.instructions.is_empty() {
            let name = Name::new(&function.name);
            self.report_signature(VerifyError::EmptyBody { function: name });
            return;
        }

        let labels = self.collect_labels();
        let mut registers: BTreeSet<&str> = function.params.iter().map(|(n, _)| n.as_str()).collect();
        // Which operands of each instruction read a register; V22 uses this.
        let mut reads: Vec<Vec<&'m str>> = Vec::with_capacity(function.instructions.len());
        // Handler labels named by some `catch`, for V18's landingpad rule.
        let handlers: BTreeSet<&str> = function
            .instructions
            .iter()
            .filter(|i| i.op == "catch")
            .filter_map(|i| i.srcs.get(2)?.as_var())
            .collect();

        for (index, instr) in function.instructions.iter().enumerate() {
            if let Some(dest) = &instr.dest {
                registers.insert(dest);
            }
            reads.push(self.check_instruction(index, instr, &labels));
            if instr.op == "landingpad" {
                let follows_handler = index
                    .checked_sub(1)
                    .and_then(|i| function.instructions.get(i))
                    .filter(|i| i.op == "label")
                    .and_then(|i| i.srcs.first()?.as_var())
                    .is_some_and(|label| handlers.contains(label));
                if !follows_handler {
                    let at = self.at(index);
                    self.report(index, VerifyError::StrayLandingpad { at });
                }
            }
        }

        if registers.len() > MAX_FRAME_REGISTERS {
            let at = self.signature();
            self.report_signature(limit(
                at,
                LimitId::RegistersPerFunction,
                registers.len(),
                MAX_FRAME_REGISTERS,
            ));
        }

        self.check_flow(&labels, &reads);
    }

    /// V24 on the signature, and the V25 ceilings that belong to it.
    fn check_signature(&mut self) {
        let function = self.function;
        if function.name.len() > MAX_IDENTIFIER_BYTES {
            let at = self.signature();
            self.report_signature(limit(at, LimitId::IdentifierBytes, function.name.len(), MAX_IDENTIFIER_BYTES));
        }
        if function.register_count > MAX_FRAME_REGISTERS {
            let at = self.signature();
            self.report_signature(limit(at, LimitId::RegisterCount, function.register_count, MAX_FRAME_REGISTERS));
        }
        if function.params.len() > MAX_PARAMS {
            let at = self.signature();
            self.report_signature(limit(at, LimitId::ParamsPerFunction, function.params.len(), MAX_PARAMS));
            return;
        }
        for (name, hint) in &function.params {
            if name.len() > MAX_IDENTIFIER_BYTES {
                let at = self.signature();
                self.report_signature(limit(at, LimitId::IdentifierBytes, name.len(), MAX_IDENTIFIER_BYTES));
            }
            self.check_hint(None, hint);
        }
        self.check_hint(None, &function.return_type);
    }

    /// V24/V25 for one hint. `index` is `None` for the signature.
    fn check_hint(&mut self, index: Option<usize>, hint: &str) {
        let at = match index {
            Some(i) => Some(self.at(i)),
            None => self.signature(),
        };
        let error = if hint.len() > MAX_TYPE_HINT_BYTES {
            limit(at, LimitId::TypeHintBytes, hint.len(), MAX_TYPE_HINT_BYTES)
        } else if !parses(hint, self.context.stage) {
            VerifyError::BadTypeHint { at, hint: Name::new(hint) }
        } else {
            return;
        };
        self.sink.push(self.order, index.map_or(0, |i| i + 1), error);
    }

    /// V15: build label → first definition, which is the one `vm-core` takes.
    fn collect_labels(&mut self) -> BTreeMap<&'m str, usize> {
        let mut labels = BTreeMap::new();
        for (index, instr) in self.function.instructions.iter().enumerate() {
            if instr.op != "label" {
                continue;
            }
            let Some(label) = instr.srcs.first().and_then(Operand::as_var).filter(|_| instr.srcs.len() == 1)
            else {
                let at = self.at(index);
                self.report(index, VerifyError::MalformedLabel { at });
                continue;
            };
            if let Some(&first) = labels.get(label) {
                let at = self.at(index);
                let label = Name::new(label);
                self.report(index, VerifyError::DuplicateLabel { at, label, first });
            } else {
                labels.insert(label, index);
            }
        }
        labels
    }

    /// Every rule that looks at one instruction. Returns the registers it
    /// reads.
    fn check_instruction(
        &mut self,
        index: usize,
        instr: &'m IIRInstr,
        labels: &BTreeMap<&str, usize>,
    ) -> Vec<&'m str> {
        // V25: identifiers, operand count.
        let names = instr
            .srcs
            .iter()
            .filter_map(|s| s.as_var())
            .chain(instr.dest.as_deref())
            .chain(std::iter::once(instr.op.as_str()));
        if let Some(long) = names.map(str::len).find(|&n| n > MAX_IDENTIFIER_BYTES) {
            let at = Some(self.at(index));
            self.report(index, limit(at, LimitId::IdentifierBytes, long, MAX_IDENTIFIER_BYTES));
        }
        if instr.srcs.len() > MAX_OPERANDS {
            let at = Some(self.at(index));
            self.report(index, limit(at, LimitId::OperandsPerInstruction, instr.srcs.len(), MAX_OPERANDS));
            return Vec::new();
        }

        // V24.
        self.check_hint(Some(index), &instr.type_hint);
        if instr.dest.is_some() && instr.type_hint == "void" {
            let at = Some(self.at(index));
            self.report(index, VerifyError::BadTypeHint { at, hint: Name::new("void") });
        }

        // V07: raw bytes are a string literal and nothing else.
        for (operand, src) in instr.srcs.iter().enumerate() {
            if matches!(src, Operand::Bytes(_)) && !(instr.op == "str_const" && operand == 0) {
                let at = self.at(index);
                self.report(index, VerifyError::MisplacedBytesOperand { at, operand });
            }
        }

        // V24's op-specific rules go by name, so they apply even to names that
        // are not registered yet (the wrap and overflow families).
        let effective = match instr.op.as_str() {
            "call_builtin" => instr.srcs.first().and_then(Operand::as_var).unwrap_or(""),
            op => op,
        };
        self.check_width(index, instr, effective);

        let Some(shape) = self.shape_of(index, instr) else {
            // Unknown op or nameless builtin call: nothing else is knowable.
            return Vec::new();
        };
        self.check_count_and_dest(index, instr, &shape);
        self.check_operands(index, instr, &shape);
        self.check_literals(index, instr, effective, shape.skip);
        match instr.op.as_str() {
            "jmp" | "jmp_if_true" | "jmp_if_false" => self.check_branch(index, instr, labels),
            "catch" => self.check_catch(index, instr, labels),
            "call" | "alloc_closure" | "task_spawn" | "group_spawn" => self.check_callee(index, instr),
            _ => {}
        }

        instr
            .srcs
            .iter()
            .enumerate()
            // Operands past the arity are V12's error, not reads.
            .take(shape.skip.saturating_add(shape.max))
            .filter(|(i, _)| {
                // `const name : symbol` holds a name, not a register.
                is_read(shape.want(*i)) && instr.op != "label" && !(instr.op == "const" && instr.type_hint == "symbol")
            })
            .filter_map(|(_, s)| s.as_var())
            .collect()
    }

    /// V10 and V11: find the instruction's shape, or report why it has none.
    fn shape_of(&mut self, index: usize, instr: &IIRInstr) -> Option<Shape> {
        let portable = self.context.stage == StageId::Portable;
        let op = instr.op.as_str();

        if op == "call_builtin" {
            let Some(name) = instr.srcs.first().and_then(Operand::as_var) else {
                let at = self.at(index);
                self.report(index, VerifyError::MalformedBuiltinCall { at });
                return None;
            };
            return Some(match lookup(name) {
                Some(spec) => {
                    let mut shape = registry_shape(spec, 1);
                    // V11: the result of a builtin call may be dropped.
                    if shape.dest == DestRule::Required {
                        shape.dest = DestRule::Optional;
                    }
                    // #22862: twig-aot appends the string ceiling.
                    if name == "str_concat"
                        && self.context.stage == StageId::Lowered(ColumnId::NativeAot)
                        && matches!(instr.srcs.get(3), Some(Operand::Int(_)))
                    {
                        shape.max += 1;
                    }
                    shape
                }
                None => {
                    if portable {
                        let at = self.at(index);
                        self.report(index, VerifyError::LoweredOnlyOp { at });
                    }
                    Shape { min: 0, max: usize::MAX, dest: DestRule::Optional, skip: 1, kinds: Kinds::Any }
                }
            });
        }

        if let Some(spec) = lookup(op).filter(|s| s.kind == OpKind::Op) {
            return Some(registry_shape(spec, 0));
        }
        if let Some(row) = lookup_structural(op) {
            if row.experimental && !self.context.experimental {
                let at = self.at(index);
                self.report(index, VerifyError::ExperimentalOp { at });
            }
            if row.lowered_only && portable {
                let at = self.at(index);
                self.report(index, VerifyError::LoweredOnlyOp { at });
            }
            return Some(Shape {
                min: row.min_srcs,
                max: row.max_srcs.unwrap_or(usize::MAX),
                dest: row.dest,
                skip: 0,
                kinds: Kinds::Structural(row.operands, row.rest),
            });
        }
        if let Some(extension) = self.context.extensions.get(op) {
            return Some(Shape {
                min: extension.min_srcs,
                max: extension.max_srcs,
                dest: extension.dest,
                skip: 0,
                kinds: Kinds::Extension,
            });
        }
        let at = self.at(index);
        self.report(index, VerifyError::UnknownOp { at });
        None
    }

    /// V12 and V14.
    fn check_count_and_dest(&mut self, index: usize, instr: &IIRInstr, shape: &Shape) {
        // `label` arity is V15's business.
        let got = instr.srcs.len().saturating_sub(shape.skip);
        if instr.op != "label" && (got < shape.min || got > shape.max) {
            let at = self.at(index);
            self.report(index, VerifyError::WrongArity { at, got, min: shape.min, max: shape.max });
        }
        match (&instr.dest, shape.dest) {
            (None, DestRule::Required) => {
                let at = self.at(index);
                self.report(index, VerifyError::DestMissing { at });
            }
            (Some(dest), DestRule::Forbidden) => {
                let at = self.at(index);
                let dest = Name::new(dest);
                self.report(index, VerifyError::DestForbidden { at, dest });
            }
            _ => {}
        }
    }

    /// V13. Labels and branches are V15/V16's, `catch` is V18's, and a
    /// misplaced `Bytes` was already reported by V07.
    fn check_operands(&mut self, index: usize, instr: &IIRInstr, shape: &Shape) {
        if matches!(instr.op.as_str(), "label" | "jmp" | "jmp_if_true" | "jmp_if_false" | "catch") {
            return;
        }
        for (operand, src) in instr.srcs.iter().enumerate().skip(shape.skip) {
            let mut want = shape.want(operand);
            let ok = if matches!(src, Operand::Bytes(_)) || matches!(shape.kinds, Kinds::Extension) {
                true // str_const's literal, already reported by V07, or an extension op's own.
            } else if instr.op == "const" && matches!(src, Operand::Var(_)) {
                // `const` takes a literal; a `Var` there is a symbol's name.
                want = OperandKind::Literal;
                instr.type_hint == "symbol"
            } else {
                fits(src, want)
            };
            // A `Str` naming a global or a function is an identifier too.
            if matches!(want, OperandKind::Name | OperandKind::FunctionOrStr) {
                if let Some(name) = src.as_str_lit().filter(|n| n.len() > MAX_IDENTIFIER_BYTES) {
                    let at = Some(self.at(index));
                    self.report(index, limit(at, LimitId::IdentifierBytes, name.len(), MAX_IDENTIFIER_BYTES));
                }
            }
            if !ok {
                let at = self.at(index);
                let got = kind_of(src);
                self.report(index, VerifyError::WrongOperandKind { at, operand, want, got });
            }
        }
    }

    /// V24's rules that depend on the op.
    fn check_width(&mut self, index: usize, instr: &IIRInstr, op: &str) {
        let hint = instr.type_hint.as_str();
        let integer_op = matches!(
            op,
            "add" | "sub" | "mul" | "div" | "mod" | "neg" | "shl" | "shr" | "i64_div_floor" | "i64_mod_floor"
        ) || op.starts_with("cmp_")
            || (op.starts_with("i64_") && op.ends_with("_ovf"));
        let wraps = op.starts_with("int_") && op.ends_with("_wrap");
        let overflows = op.starts_with("i64_") && op.ends_with("_overflows");
        let bad = (integer_op && hint == "u64")
            || (wraps && !matches!(hint, "u4" | "u8" | "u16" | "u32" | "i8" | "i16" | "i32" | "i64"))
            || (overflows && hint != "bool");
        if bad {
            let at = Some(self.at(index));
            self.report(index, VerifyError::BadTypeHint { at, hint: Name::new(hint) });
        }
    }

    /// V06 and the V25 register-index ceiling.
    fn check_literals(&mut self, index: usize, instr: &IIRInstr, op: &str, skip: usize) {
        let first = instr.srcs.get(skip);
        if op == "str_const" {
            if let Some(literal) = first.and_then(Operand::as_lit_bytes) {
                let max = self.context.str_ceiling;
                if literal.len() > max {
                    let at = self.at(index);
                    let len = literal.len() as u64;
                    self.report(index, VerifyError::StrLiteralTooLong { at, len, max: max as u64 });
                }
            }
        }
        if matches!(op, "load_reg" | "store_reg") {
            if let Some(&Operand::Int(n)) = first {
                if n < 0 || n >= MAX_FRAME_REGISTERS as i64 {
                    let at = Some(self.at(index));
                    self.report(
                        index,
                        VerifyError::LimitExceeded {
                            at,
                            limit: LimitId::RegisterIndex,
                            got: n as u64,
                            max: MAX_FRAME_REGISTERS as u64 - 1,
                        },
                    );
                }
            }
        }
    }

    /// V16 and V17. The label is `srcs[0]` of `jmp` and `srcs[1]` of
    /// `jmp_if_*`, which is what `vm-core` reads (#22827).
    fn check_branch(&mut self, index: usize, instr: &IIRInstr, labels: &BTreeMap<&str, usize>) {
        let position = usize::from(instr.op != "jmp");
        for operand in 0..=position {
            match instr.srcs.get(operand) {
                // A missing operand is V12's error.
                None | Some(Operand::Var(_)) => {}
                Some(_) => {
                    let at = self.at(index);
                    self.report(index, VerifyError::BadBranchOperand { at, operand });
                }
            }
        }
        if let Some(label) = instr.srcs.get(position).and_then(Operand::as_var) {
            if !labels.contains_key(label) {
                let at = self.at(index);
                let label = Name::new(label);
                self.report(index, VerifyError::UndefinedLabel { at, label });
            }
        }
    }

    /// V18.
    fn check_catch(&mut self, index: usize, instr: &IIRInstr, labels: &BTreeMap<&str, usize>) {
        let kind_ok = instr
            .srcs
            .first()
            .and_then(Operand::as_str_lit)
            .is_some_and(|k| k == CATCH_ANY || k == TRAP_KIND || is_trap_kind(k));
        let target = |i: usize| instr.srcs.get(i).and_then(Operand::as_var).and_then(|l| labels.get(l).copied());
        let (try_end, handler) = (target(1), target(2));
        if !kind_ok || handler.is_none() || !try_end.is_some_and(|end| end > index) {
            let at = self.at(index);
            self.report(index, VerifyError::MalformedCatch { at });
        }
        if let (Some(label), Some(at_label)) = (instr.srcs.get(2).and_then(Operand::as_var), handler) {
            if self.function.instructions.get(at_label + 1).is_none_or(|i| i.op != "landingpad") {
                let at = self.at(index);
                let handler = Name::new(label);
                self.report(index, VerifyError::MissingLandingpad { at, handler });
            }
        }
    }

    /// V19, V20 and V21.
    fn check_callee(&mut self, index: usize, instr: &IIRInstr) {
        let slot = usize::from(instr.op == "group_spawn");
        let callee = match instr.srcs.get(slot) {
            Some(Operand::Var(name)) => name.as_str(),
            Some(Operand::Str(name)) if instr.op != "call" => name.as_str(),
            _ => return, // V12 or V13 already said so.
        };
        match self.context.functions.get(callee) {
            Some(&want) => {
                let got = instr.srcs.len() - slot - 1;
                if instr.op == "call" && got != want {
                    let at = self.at(index);
                    let callee = Name::new(callee);
                    self.report(index, VerifyError::CallArity { at, callee, got, want });
                }
            }
            // An import's parameters are unknown here; the linker checks them.
            None if self.context.imports.contains(callee) => {}
            None => {
                let at = self.at(index);
                let callee = Name::new(callee);
                self.report(index, VerifyError::UnknownCallee { at, callee });
            }
        }
    }

    // -----------------------------------------------------------------------
    // Flow rules: V22 and V23
    // -----------------------------------------------------------------------

    fn check_flow(&mut self, labels: &BTreeMap<&str, usize>, reads: &[Vec<&'m str>]) {
        if self.budget.exhausted {
            return;
        }
        let instructions = &self.function.instructions;
        let graph = match Graph::build(instructions, labels) {
            Ok(graph) => graph,
            Err(edges) => {
                // The refused work counts against the module too.
                if let Err(over) = self.budget.charge(edges) {
                    self.over_budget(over);
                }
                let limit_id = LimitId::FlowAnalysis;
                self.over_budget((limit_id, edges, MAX_EXCEPTION_EDGES));
                return;
            }
        };
        if let Err(over) = self.budget.charge(graph.exception_edges) {
            self.over_budget(over);
            return;
        }
        let reachable = graph.reachable();

        // V23: the last instruction, if it can run, must not fall through.
        let last = instructions.len() - 1;
        if reachable.last() == Some(&true) && !is_terminator(&instructions[last].op) {
            let at = self.at(last);
            self.report(last, VerifyError::FallsOffEnd { at });
        }

        // V22. Only variables read somewhere before their block assigns them
        // need to be tracked across blocks; temporaries never do.
        let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
        let mut lookups = 0u64;
        let cost = |name: &str| 1 + name.len() as u64 / 8;
        for block in graph.blocks.iter() {
            let mut local = BTreeSet::new();
            for i in block.clone() {
                lookups += instructions[i].dest.as_deref().map_or(0, cost);
                for &name in &reads[i] {
                    lookups += cost(name);
                    if !local.contains(name) {
                        let next = ids.len();
                        ids.entry(name).or_insert(next);
                    }
                }
                local.extend(instructions[i].dest.as_deref());
            }
        }

        let states = match self.budget.charge(lookups).and_then(|()| self.solve(&graph, &ids)) {
            Ok(states) => states,
            Err(over) => {
                self.over_budget(over);
                return;
            }
        };

        for (block, state) in graph.blocks.iter().zip(&states) {
            let Some(state) = state else { continue };
            let mut local = BTreeSet::new();
            for i in block.clone() {
                let mut reported = BTreeSet::new();
                for &name in &reads[i] {
                    let on_entry = ids.get(name).is_some_and(|&id| state.contains(id));
                    if !on_entry && !local.contains(name) && reported.insert(name) {
                        let at = self.at(i);
                        let variable = Name::new(name);
                        self.report(i, VerifyError::UseBeforeDef { at, variable });
                    }
                }
                local.extend(instructions[i].dest.as_deref());
            }
        }
    }

    /// Report that a flow-analysis budget ran out.
    fn over_budget(&mut self, (limit_id, got, max): OverBudget) {
        let at = self.signature();
        self.report_signature(VerifyError::LimitExceeded { at, limit: limit_id, got, max });
    }

    /// Definite assignment as a worklist fixed point:
    ///
    /// ```text
    ///   IN(entry) = parameters
    ///   IN(b)     = ∩ over predecessors p of ( IN(p) ∪ assigned in p )
    /// ```
    ///
    /// `None` is "⊤, not yet reached", the identity of `∩`. Sets only shrink,
    /// so the loop ends. An exception edge leaves its block early, so it
    /// carries only the assignments made before that point.
    ///
    /// Bound: at most `blocks × words` memory, [`MAX_FLOW_WORK`] word
    /// operations for this function and [`MAX_MODULE_FLOW_WORK`] for the
    /// module (see [`FlowBudget`]); past any of them the function is refused,
    /// not half-checked.
    fn solve(
        &mut self,
        graph: &Graph,
        ids: &BTreeMap<&str, usize>,
    ) -> Result<Vec<Option<Bits>>, OverBudget> {
        let words = ids.len().div_ceil(64);
        let memory = graph.blocks.len() as u64 * words as u64;
        if memory > MAX_FLOW_WORDS {
            return Err((LimitId::FlowAnalysis, memory, MAX_FLOW_WORDS));
        }
        self.budget.charge(memory + graph.blocks.len() as u64)?;
        // The id each instruction assigns, looked up once. The loop below may
        // scan an instruction many times and must not repeat a string search.
        let assigns: Vec<Option<usize>> = self
            .function
            .instructions
            .iter()
            .map(|i| ids.get(i.dest.as_deref()?).copied())
            .collect();

        let mut entry = Bits(vec![0; words]);
        for (name, _) in &self.function.params {
            if let Some(&id) = ids.get(name.as_str()) {
                entry.insert(id);
            }
        }
        let mut states: Vec<Option<Bits>> = vec![None; graph.blocks.len()];
        states[0] = Some(entry);
        let mut work = BTreeSet::from([0usize]);

        while let Some(b) = work.pop_first() {
            self.budget.charge(words as u64)?;
            let Some(input) = states[b].clone() else { continue };
            for edge in &graph.edges[b] {
                // The entry block's IN is fixed: a back edge can only add.
                if edge.to == 0 {
                    self.budget.charge(1)?;
                    continue;
                }
                let start = graph.blocks[b].start;
                let upto = edge.leaves_before.unwrap_or(graph.blocks[b].end);
                self.budget.charge(2 * words as u64 + (upto - start) as u64 + 1)?;
                let mut out = input.clone();
                for &id in assigns[start..upto].iter().flatten() {
                    out.insert(id);
                }
                let changed = match &mut states[edge.to] {
                    Some(current) => current.intersect(&out),
                    empty @ None => {
                        *empty = Some(out);
                        true
                    }
                };
                if changed {
                    work.insert(edge.to);
                }
            }
        }
        Ok(states)
    }
}

/// A set of variable ids, one bit each.
#[derive(Clone)]
struct Bits(Vec<u64>);

impl Bits {
    fn insert(&mut self, id: usize) {
        self.0[id / 64] |= 1 << (id % 64);
    }

    fn contains(&self, id: usize) -> bool {
        self.0[id / 64] & (1 << (id % 64)) != 0
    }

    /// Keep only what is also in `other`; say whether anything was lost.
    fn intersect(&mut self, other: &Bits) -> bool {
        let mut changed = false;
        for (mine, theirs) in self.0.iter_mut().zip(&other.0) {
            let kept = *mine & *theirs;
            changed |= kept != *mine;
            *mine = kept;
        }
        changed
    }
}

/// A control-flow edge between basic blocks.
struct Edge {
    to: usize,
    /// For an exception edge: the instruction index where control may leave,
    /// so only earlier assignments are certain.
    leaves_before: Option<usize>,
}

/// The control-flow graph: basic blocks as instruction ranges.
///
/// A block starts at instruction 0, at every `label`, and after every
/// terminator or conditional branch.
struct Graph {
    blocks: Vec<std::ops::Range<usize>>,
    edges: Vec<Vec<Edge>>,
    exception_edges: u64,
}

impl Graph {
    /// Build the graph, or return the number of exception edges it would need
    /// if that is over the per-function bound.
    fn build(instructions: &[IIRInstr], labels: &BTreeMap<&str, usize>) -> Result<Graph, u64> {
        let mut starts = BTreeSet::from([0]);
        for (i, instr) in instructions.iter().enumerate() {
            if instr.op == "label" {
                starts.insert(i);
            }
            let splits = is_terminator(&instr.op) || matches!(instr.op.as_str(), "jmp_if_true" | "jmp_if_false");
            if splits && i + 1 < instructions.len() {
                starts.insert(i + 1);
            }
        }
        let starts: Vec<usize> = starts.into_iter().collect();
        let ends = starts.iter().skip(1).copied().chain(std::iter::once(instructions.len()));
        let blocks: Vec<_> = starts.iter().copied().zip(ends).map(|(a, b)| a..b).collect();
        // The block holding instruction `i`: the last one starting at or
        // before it.
        let block_of = |i: usize| starts.partition_point(|&s| s <= i) - 1;
        let target = |instr: &IIRInstr, at: usize| {
            instr.srcs.get(at).and_then(Operand::as_var).and_then(|l| labels.get(l).copied())
        };

        let mut edges: Vec<Vec<Edge>> = blocks.iter().map(|_| Vec::new()).collect();
        for (b, block) in blocks.iter().enumerate() {
            let Some(last) = instructions.get(block.end.wrapping_sub(1)) else { continue };
            let jump = match last.op.as_str() {
                "jmp" => target(last, 0),
                "jmp_if_true" | "jmp_if_false" => target(last, 1),
                _ => None,
            };
            if let Some(to) = jump {
                edges[b].push(Edge { to: block_of(to), leaves_before: None });
            }
            if !is_terminator(&last.op) && block.end < instructions.len() {
                edges[b].push(Edge { to: b + 1, leaves_before: None });
            }
        }

        // `catch` protects [catch, try_end); any instruction in it may transfer
        // to the handler. Within one block the state only grows, so the first
        // protected instruction of each block is the weakest one.
        let mut exception_edges = 0u64;
        for (i, instr) in instructions.iter().enumerate() {
            if instr.op != "catch" {
                continue;
            }
            let (Some(end), Some(handler)) = (target(instr, 1), target(instr, 2)) else { continue };
            if end <= i {
                continue;
            }
            let (first, last) = (block_of(i), block_of(end - 1));
            exception_edges += (last - first + 1) as u64;
            if exception_edges > MAX_EXCEPTION_EDGES {
                return Err(exception_edges);
            }
            for b in first..=last {
                let leaves_before = Some(blocks[b].start.max(i));
                edges[b].push(Edge { to: block_of(handler), leaves_before });
            }
        }
        Ok(Graph { blocks, edges, exception_edges })
    }

    /// For each instruction, whether control can reach it from the entry.
    fn reachable(&self) -> Vec<bool> {
        let mut seen = vec![false; self.blocks.len()];
        let mut stack = vec![0];
        while let Some(b) = stack.pop() {
            if std::mem::replace(&mut seen[b], true) {
                continue;
            }
            stack.extend(self.edges[b].iter().map(|e| e.to).filter(|&to| !seen[to]));
        }
        self.blocks
            .iter()
            .zip(seen)
            .flat_map(|(block, yes)| block.clone().map(move |_| yes))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// V24: the type grammar
// ---------------------------------------------------------------------------

/// Scalar and opaque types that may stand alone.
const LEAF_TYPES: &[&str] = &[
    "u4", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f32", "f64", "bool", "str", "any", "dyn", "void",
    "symbol", "closure", "task_group", "select_set", "cancel_token", "deadline",
];

/// Does `hint` parse under LANG107 §2.9 for this stage?
///
/// The wrappers are peeled in a loop, not by recursion, so no input can
/// exhaust the stack.
///
/// | hint              | Portable | Lowered |
/// |-------------------|----------|---------|
/// | `ref<array<u8>>`  | yes      | yes     |
/// | `any`, `array<any>` | no     | yes     |
/// | `ref<any>`        | yes      | yes     |
/// | `ref<LispyPair>`  | no       | yes     |
fn parses(hint: &str, stage: StageId) -> bool {
    let portable = stage == StageId::Portable;
    let mut rest = hint;
    let mut in_ref = false;
    for _ in 0..MAX_TYPE_DEPTH {
        let wrapper = ["ref<", "array<", "task<", "channel<", "option<"]
            .into_iter()
            .find_map(|prefix| Some((prefix, rest.strip_prefix(prefix)?.strip_suffix('>')?)));
        if let Some((prefix, inner)) = wrapper {
            in_ref = prefix == "ref<";
            rest = inner;
            continue;
        }
        if rest == "any" {
            return !portable || in_ref;
        }
        if LEAF_TYPES.contains(&rest) {
            return true;
        }
        // A heap-kind name, only inside `ref<>`. A portable module has no way
        // to declare record types yet, so only `exception` is portable.
        return in_ref
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && (!portable || rest == "exception");
    }
    false
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
