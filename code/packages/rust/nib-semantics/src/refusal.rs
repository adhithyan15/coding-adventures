//! The refusal catalogue of NIB00: every compile-time error has a stable id.
//!
//! A *refusal* is how `check` says "this is not a valid Nib program".  The id
//! string is what conformance tests compare (message wording is free).  Ids are
//! stable: a number is never reused, and a deleted rule leaves a gap.
//!
//! `nib.E28-mixed-precedence` is decision 14b of section N17 (accepted by the
//! owner on 2026-12-14); `nib.E29-port-selector` (section N18, port I/O) is
//! the last entry.

use std::fmt;

/// One entry of the refusal catalogue (E01 to E29).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RefusalId {
    /// A literal token does not fit its type.
    E01LiteralRange,
    /// Wrong type in an initialiser, assignment, `for` bound or operand pair.
    E02TypeMismatch,
    /// An operator is not defined for its operand type.
    E03OperatorType,
    /// An `if` condition is not `bool`.
    E04ConditionNotBool,
    /// `return` value has the wrong type (or a value in a void function).
    E05ReturnType,
    /// A non-void function has a path with no `return`.
    E06MissingReturn,
    /// A call passes too few or too many arguments.
    E07Arity,
    /// An argument's type is not the parameter's type.
    E08ArgType,
    /// A name is not a variable in scope.
    E09UnknownName,
    /// A call names no function.
    E10UnknownFunction,
    /// Two global declarations share a name.
    E11DuplicateGlobal,
    /// The same name twice in one scope, or a local named like a function.
    E12DuplicateLocal,
    /// Assignment to a `const`.
    E13AssignConst,
    /// Assignment to a `for` variable.
    E14AssignLoopVar,
    /// The call graph has a cycle.
    E15Recursion,
    /// The longest call path from `main` has more than 2 edges.
    E16CallDepth,
    /// Statics total more than 256 nibbles.
    E17StaticRam,
    /// A `for` bound is not a constant expression.
    E18ForBoundNonconst,
    /// A `for` variable has type `bool`.
    E19ForVarType,
    /// The program has no `main`.
    E20NoMain,
    /// `main` has parameters.
    E21MainSignature,
    /// Any call of `main`.
    E22CallMain,
    /// A void call is used as a value.
    E23VoidValue,
    /// A `const` or `static` initialiser is not a constant expression.
    E24NonconstInit,
    /// `while`, `*`, `/`, `%` or `let mut`: reserved for a later version.
    E25NotInV1,
    /// Every other lexical or syntax error.
    E26Syntax,
    /// The program exceeds a documented implementation limit.
    E27Limit,
    /// An operator of the additive, shift or bitwise level is an unparenthesised
    /// operand of an operator of another of those levels (N6, N17 14b).
    E28MixedPrecedence,
    /// The selector of a port built-in is not an in-range integer literal (N18).
    E29PortSelector,
}

impl RefusalId {
    /// The stable id string, e.g. `"nib.E01-literal-range"`.
    pub fn as_str(self) -> &'static str {
        match self {
            RefusalId::E01LiteralRange => "nib.E01-literal-range",
            RefusalId::E02TypeMismatch => "nib.E02-type-mismatch",
            RefusalId::E03OperatorType => "nib.E03-operator-type",
            RefusalId::E04ConditionNotBool => "nib.E04-condition-not-bool",
            RefusalId::E05ReturnType => "nib.E05-return-type",
            RefusalId::E06MissingReturn => "nib.E06-missing-return",
            RefusalId::E07Arity => "nib.E07-arity",
            RefusalId::E08ArgType => "nib.E08-arg-type",
            RefusalId::E09UnknownName => "nib.E09-unknown-name",
            RefusalId::E10UnknownFunction => "nib.E10-unknown-function",
            RefusalId::E11DuplicateGlobal => "nib.E11-duplicate-global",
            RefusalId::E12DuplicateLocal => "nib.E12-duplicate-local",
            RefusalId::E13AssignConst => "nib.E13-assign-const",
            RefusalId::E14AssignLoopVar => "nib.E14-assign-loop-var",
            RefusalId::E15Recursion => "nib.E15-recursion",
            RefusalId::E16CallDepth => "nib.E16-call-depth",
            RefusalId::E17StaticRam => "nib.E17-static-ram",
            RefusalId::E18ForBoundNonconst => "nib.E18-for-bound-nonconst",
            RefusalId::E19ForVarType => "nib.E19-for-var-type",
            RefusalId::E20NoMain => "nib.E20-no-main",
            RefusalId::E21MainSignature => "nib.E21-main-signature",
            RefusalId::E22CallMain => "nib.E22-call-main",
            RefusalId::E23VoidValue => "nib.E23-void-value",
            RefusalId::E24NonconstInit => "nib.E24-nonconst-init",
            RefusalId::E25NotInV1 => "nib.E25-not-in-v1",
            RefusalId::E26Syntax => "nib.E26-syntax",
            RefusalId::E27Limit => "nib.E27-limit",
            RefusalId::E28MixedPrecedence => "nib.E28-mixed-precedence",
            RefusalId::E29PortSelector => "nib.E29-port-selector",
        }
    }

    /// Every id in the catalogue, in order.  Used by the test-suite to prove
    /// that every refusal has at least one test.
    pub const ALL: [RefusalId; 29] = [
        RefusalId::E01LiteralRange,
        RefusalId::E02TypeMismatch,
        RefusalId::E03OperatorType,
        RefusalId::E04ConditionNotBool,
        RefusalId::E05ReturnType,
        RefusalId::E06MissingReturn,
        RefusalId::E07Arity,
        RefusalId::E08ArgType,
        RefusalId::E09UnknownName,
        RefusalId::E10UnknownFunction,
        RefusalId::E11DuplicateGlobal,
        RefusalId::E12DuplicateLocal,
        RefusalId::E13AssignConst,
        RefusalId::E14AssignLoopVar,
        RefusalId::E15Recursion,
        RefusalId::E16CallDepth,
        RefusalId::E17StaticRam,
        RefusalId::E18ForBoundNonconst,
        RefusalId::E19ForVarType,
        RefusalId::E20NoMain,
        RefusalId::E21MainSignature,
        RefusalId::E22CallMain,
        RefusalId::E23VoidValue,
        RefusalId::E24NonconstInit,
        RefusalId::E25NotInV1,
        RefusalId::E26Syntax,
        RefusalId::E27Limit,
        RefusalId::E28MixedPrecedence,
        RefusalId::E29PortSelector,
    ];
}

impl fmt::Display for RefusalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A refused program: the stable id, a human message, and (when known) the
/// byte offset in the source where the problem was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The catalogue id.  This is what tests compare.
    pub id: RefusalId,
    /// Free-form explanation.  Wording is not part of the contract.
    pub message: String,
    /// Byte offset into the source, when the refusal has a location.
    pub offset: Option<usize>,
}

impl Refusal {
    pub(crate) fn new(id: RefusalId, message: impl Into<String>, offset: usize) -> Refusal {
        Refusal {
            id,
            message: message.into(),
            offset: Some(offset),
        }
    }

    pub(crate) fn no_pos(id: RefusalId, message: impl Into<String>) -> Refusal {
        Refusal {
            id,
            message: message.into(),
            offset: None,
        }
    }

    /// The stable id string, e.g. `"nib.E02-type-mismatch"`.
    pub fn id_str(&self) -> &'static str {
        self.id.as_str()
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.offset {
            Some(o) => write!(f, "{} at byte {}: {}", self.id, o, self.message),
            None => write!(f, "{}: {}", self.id, self.message),
        }
    }
}

impl std::error::Error for Refusal {}
