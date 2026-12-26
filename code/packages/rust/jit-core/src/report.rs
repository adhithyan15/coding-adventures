//! Engine diagnostics: did the JIT actually run, and if not, why not?
//!
//! A JIT has a fallback: whatever it cannot compile, the interpreter runs.
//! The program prints the same thing either way — which is exactly what we
//! want for the program, and exactly what is wrong for us. Without evidence, a
//! "JIT test" or a "JIT benchmark" can measure the interpreter twice and never
//! find out (#21482, #22950).
//!
//! [`JITCore::report`](crate::core::JITCore::report) is that evidence.
//!
//! # Engine-private by design
//!
//! Nothing here is visible to a running program: there is no builtin, opcode
//! or output that reads it. Only the embedder, holding the `JITCore`, can ask.
//! That is deliberate. If a program could tell which tier ran it, someone
//! would come to rely on it, and the engine could never be swapped out. The
//! report is versioned on its own ([`JIT_REPORT_VERSION`]) so it can change
//! without touching anything a program can observe (LANG108 §16.3).
//!
//! # Reading it
//!
//! | field | question it answers |
//! |---|---|
//! | `compiled` | is there compiled code now? |
//! | `compiled_entries` | how often did compiled code run? |
//! | `interpreted_entries` | how often did the interpreter run it instead? |
//! | `interpreted_after_compile` | …even though compiled code existed? |
//! | `deopts` / `invalidated` | was the compiled code abandoned? |
//! | `refusal` | why is there no compiled code? |
//! | `entry_fallback` | why was existing compiled code not used for the entry? |
//! | `limit_hit` | did the compiled tier's own limit stop a run? |
//!
//! Counters are cumulative over the `JITCore`'s life. To measure one region,
//! take a report before and after and subtract.

use std::collections::BTreeMap;

/// Version of the report's shape.
pub const JIT_REPORT_VERSION: u32 = 1;

/// Why a function has no compiled code.
///
/// Every way of ending up in the interpreter has a variant, so "it fell back"
/// is never the whole story. `op`, `hint` and `name` carry the IIR (or CIR)
/// spelling of the thing that was refused; they are data, not messages.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefusalReason {
    /// The backend has no lowering for this operation (`call`, `mod`, …).
    UnsupportedOp { op: String },
    /// A parameter or result type the backend cannot carry (`any`, `str`, …).
    UnsupportedType { hint: String },
    /// A `call_builtin` of a name the embedder did not register on the backend.
    UnregisteredBuiltin { name: String },
    /// A memory operation, on a backend configured without linear memory.
    NoLinearMemory { op: String },
    /// An instruction that would read float bits as an integer, or the
    /// reverse.
    FloatRegisterMismatch { op: String },
    /// An instruction whose operands do not have the shape its op requires.
    MalformedInstruction { op: String },
    /// The function has parameters and the backend does not say it gives
    /// them the caller's arguments
    /// ([`Backend::binds_params`](crate::backend::Backend::binds_params)).
    ParamsNotBoundByTier,
    /// Two parameters share a name.
    DuplicateParameter { name: String },
    /// A raw-byte literal (the compiled tier has no string operations).
    RawByteLiteral,
    /// The function needs more registers than the backend has.
    RegisterLimit,
    /// The compiled code would exceed the backend's size limit.
    CodeSizeLimit,
    /// A `label`, `jmp`, `jmp_if_true` or `jmp_if_false` whose label operand
    /// is not a variable name. The interpreter defines no label for it and
    /// fails a branch on it; the lift to CIR would turn a string into a name,
    /// so the function stays on the interpreter.
    MalformedLabel { op: String },
    /// Operand `index` of an `op` is not of the kind the interpreter reads
    /// there: a `Str` where it reads a value (or reads nothing), or anything
    /// but the expected `Var` or `Str` where it reads a name. The lift to CIR
    /// spells a string and a variable the same way, so the compiled code could
    /// read the other one; the function stays on the interpreter.
    OperandKindMismatch { op: String, index: usize },
    /// An `op` with fewer operands than the interpreter needs (it fails when
    /// it reaches the instruction) or more than it reads. `expected` is the
    /// bound missed: the fewest or the most `op` takes. Compiled code could
    /// make up a missing operand, drop the instruction as dead, or read an
    /// extra one.
    OperandCountMismatch { op: String, expected: usize, got: usize },
    /// `name` is read where it may not have been written: no instruction
    /// assigns it, or some path from the entry reaches the read first. The
    /// interpreter fails there; compiled code would read a fresh register.
    MayReadUndefined { name: String },
    /// A `call_builtin` of `name` that the specialiser rewrites into a typed
    /// instruction. That skips the VM's builtin registry, and the typed op
    /// does not mean what the builtin means (width masking, operand types,
    /// which names exist).
    BuiltinLoweringMismatch { name: String },
    /// The VM has a handler of its own registered for `op`
    /// (`VMCore::register_opcode`), which the interpreter prefers to the
    /// standard one. Compiled code knows only the standard meaning.
    LanguageOpcode { op: String },
    /// Two `label`s share a name. The interpreter jumps to the first; a
    /// backend that keeps one position per name need not agree, so the
    /// function stays on the interpreter.
    DuplicateLabel { name: String },
    /// A branch names a label the function does not define.
    UndefinedLabel { label: String },
    /// A branch is too far to encode.
    BranchOutOfRange { label: String },
    /// The backend refused and does not say why (the default for a
    /// [`Backend`](crate::backend::Backend) that only implements
    /// `compile_function`).
    BackendDeclined,
    /// Not hot enough: its tier compiles only after this many interpreted
    /// calls. `None` means its tier is never promoted automatically.
    NotPromoted { calls_needed: Option<u32> },
    /// Compiled once, then discarded for deoptimising too often.
    Invalidated,
    /// The VM has a resource limit set (`max_instructions`, or a depth or heap
    /// limit other than the default) that compiled code does not enforce, so
    /// the function stays on the interpreter, which does.
    ///
    /// Temporary, until the compiled tier counts fuel itself (LANG109
    /// NJ09/NJ10).
    LimitsNotEnforcedByTier,
    /// The VM is in a mode (`u8_wrap`) that changes what instructions mean,
    /// and the backend does not say it honours it.
    VmModeNotSupportedByTier,
    /// The entry's arguments are not what its signature declares (wrong
    /// count, or a value of another kind). Compiled code would read them as
    /// declared; the interpreter takes them as they are, so it runs the call.
    EntryArgumentsMismatch,
    /// Control can run past the last instruction. The interpreter returns no
    /// value there, which compiled code cannot express.
    MayFallOffEnd,
    /// Some `ret` does not provably return a value of the declared kind.
    /// Compiled code converts what it returns to that kind (a `bool` returned
    /// by an `i64` function comes out as an integer); the interpreter returns
    /// the value as it is.
    ReturnKindMismatch,
}

/// A limit that belongs to the compiled tier alone, and that a run hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TierLimit {
    /// The backend's opted-in cap on backward jumps in one run.
    BackwardJumps { cap: u64 },
}

/// What one function did.
///
/// Non-exhaustive: new evidence is added as new fields, which readers of the
/// old ones need not notice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FunctionReport {
    /// The IIR function name.
    pub function: String,
    /// Compiled code exists now.
    pub compiled: bool,
    /// Entries that ran as compiled code.
    pub compiled_entries: u64,
    /// Entries that ran in the interpreter (in runs this `JITCore` drove).
    pub interpreted_entries: u64,
    /// The subset of `interpreted_entries` made while compiled code existed.
    pub interpreted_after_compile: u64,
    /// Fallbacks from compiled code to the interpreter.
    pub deopts: u64,
    /// The compiled code was discarded.
    pub invalidated: bool,
    /// Time spent compiling it, successful or not.
    pub compile_time_ns: u64,
    /// Why there is no compiled code; `None` exactly when `compiled`.
    pub refusal: Option<RefusalReason>,
    /// The last time this function was the entry, compiled code existed but
    /// was not used, for this reason. Cleared when it next runs compiled.
    pub entry_fallback: Option<RefusalReason>,
    /// A run of this function's compiled code was stopped by the tier's own
    /// limit. The run failed with an `Err`.
    pub limit_hit: Option<TierLimit>,
}

/// Which tier did the running.
///
/// ```text
///                        interpreted entries
///                        = 0            > 0
/// compiled entries = 0   NotRun         Interpreted
///                  > 0   Compiled       PartialJit
/// ```
///
/// Only `Compiled` is evidence that a result came from compiled code alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExecutionTier {
    /// Every function entered ran compiled.
    Compiled,
    /// Some entries ran compiled, some interpreted.
    PartialJit,
    /// Nothing ran compiled.
    Interpreted,
    /// No function was entered at all.
    NotRun,
}

impl ExecutionTier {
    /// A short stable label, for test output and tables.
    pub fn label(self) -> &'static str {
        match self {
            ExecutionTier::Compiled => "compiled",
            ExecutionTier::PartialJit => "partial-jit",
            ExecutionTier::Interpreted => "interpreted",
            ExecutionTier::NotRun => "not-run",
        }
    }
}

/// The whole report: one entry per function the `JITCore` has seen, in name
/// order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JitReport {
    /// [`JIT_REPORT_VERSION`].
    pub version: u32,
    /// Keyed by function name.
    pub functions: BTreeMap<String, FunctionReport>,
}

impl JitReport {
    /// The entry for `name`, if the JIT has seen it.
    pub fn function(&self, name: &str) -> Option<&FunctionReport> {
        self.functions.get(name)
    }

    /// Which tier ran, over every function together.
    pub fn tier(&self) -> ExecutionTier {
        let ran = |count: fn(&FunctionReport) -> u64| self.functions.values().any(|f| count(f) > 0);
        match (ran(|f| f.compiled_entries), ran(|f| f.interpreted_entries)) {
            (true, false) => ExecutionTier::Compiled,
            (true, true) => ExecutionTier::PartialJit,
            (false, true) => ExecutionTier::Interpreted,
            (false, false) => ExecutionTier::NotRun,
        }
    }
}
