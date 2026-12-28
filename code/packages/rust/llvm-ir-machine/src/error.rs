//! Every way the machine can say no, as a typed value (LANG110 SM06, SM09).
//!
//! Three families, and they never mix:
//!
//! | Family | When | Meaning |
//! |--------|------|---------|
//! | [`LoadError::Rejected`] | before anything runs | the text is malformed or ill-typed: a defect in the back end (SM10) |
//! | [`LoadError::Unmodelled`] | before anything runs | the text uses something this machine does not model (SM13) |
//! | [`Outcome::Ub`](crate::Outcome::Ub) | while running | LLVM calls this undefined behaviour or poison, and the program *observed* it (SM29a) |

use std::fmt;

/// The closed set of load-check failures (SM09).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadCode {
    /// A line that is not in the grammar of the subset.
    Syntax,
    /// An operand or instruction with the wrong type.
    Type,
    /// A name used and never defined.
    UndefinedValue,
    /// A name (value, label or global) defined twice.
    Redefinition,
    /// A use its definition does not dominate.
    Dominance,
    /// `phi` entries that are not exactly the predecessor edges.
    Phi,
    /// A block without a terminator, or code after one.
    Terminator,
    /// A call or a declaration with the wrong signature.
    Signature,
    /// A branch to a label that does not exist, or to the entry block.
    Label,
    /// A target triple other than the pinned one (SM03a).
    Triple,
}

/// Why a module did not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The module is wrong.
    Rejected { code: LoadCode, function: String, line: u32, detail: String },
    /// The module may be fine; this machine cannot judge it.
    Unmodelled { what: String, line: u32 },
    /// The text is bigger than the loader accepts (SM18).
    Limit { what: &'static str, line: u32 },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected { code, function, line, detail } => {
                write!(f, "load-rejected:{code:?} in `{function}` line {line}: {detail}")
            }
            Self::Unmodelled { what, line } => write!(f, "unmodelled: {what} (line {line})"),
            Self::Limit { what, line } => write!(f, "load limit: {what} (line {line})"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Where a poison value was born. Carried with it so the fault that finally
/// observes it can say why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poison {
    /// A load of bytes nothing wrote. LLVM gives `undef`; SM29a treats it as
    /// poison, which is stricter.
    Uninitialised,
    /// `shl`/`lshr`/`ashr` by the width or more.
    ShiftAmount,
    /// `fptosi` of NaN, an infinity or a value outside the result type.
    FpToInt,
    /// `getelementptr inbounds` that left its allocation or overflowed.
    InboundsGep,
}

/// The conditions that fault at once (SM29a "UB"), plus the observations of a
/// poison value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UbKind {
    /// `udiv`/`sdiv`/`urem`/`srem` by zero.
    DivideByZero,
    /// `sdiv`/`srem` of `MIN` by `-1`.
    DivideOverflow,
    /// A poison divisor, or a poison dividend that could be `MIN` by `-1`.
    PoisonDivisor(Poison),
    /// `br` on poison.
    PoisonBranch(Poison),
    /// A poison argument to a call.
    PoisonArgument(Poison),
    /// `ret` of poison.
    PoisonReturn(Poison),
    /// A load or store through a poison pointer.
    PoisonPointer(Poison),
    /// An output or other library effect reading a poison byte.
    PoisonByte(Poison),
    /// An access through null.
    NullAccess,
    /// An access outside every allocation, or past the pointer's own.
    OutOfBounds,
    /// An access to a returned-from stack frame.
    UseAfterFree,
    /// An address that is not a multiple of the type's alignment.
    Misaligned,
    /// A store into a `constant` global.
    StoreToConstant,
    /// Control reached `unreachable`.
    Unreachable,
    /// A `noreturn` function returned.
    NoReturnReturned,
    /// `printf` whose arguments do not match its format.
    BadFormat,
    /// `main` is `void`: the process's exit status is left over in a register.
    /// C17 5.1.2.2.3 calls the status of a `main` with a non-`int` return type
    /// unspecified, not undefined behaviour. Reporting it here is a deliberate
    /// choice about the IR: nothing may rely on that value (SM14).
    NoExitStatus,
}
