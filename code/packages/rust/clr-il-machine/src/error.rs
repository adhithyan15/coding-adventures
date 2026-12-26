//! Load errors (LANG110 SM09): typed, with the method and the source line.

use std::fmt;

/// Why a text was refused. A closed set, so a test can name the exact check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadCode {
    /// The text is not the Partition II grammar.
    Syntax,
    /// An instruction would pop more values than the stack holds.
    StackUnderflow,
    /// The stack would grow past `.maxstack` (8 when absent, as `ilasm`).
    StackOverflow,
    /// A stack value has the wrong type for its use (Partition III §1.8).
    TypeMismatch,
    /// Two paths reach a label with different stacks.
    StackDisagreement,
    /// A branch names a label the method does not define.
    UnknownLabel,
    /// Control can run off the end of a method.
    FallsOffEnd,
    /// A name is defined twice.
    Duplicate,
    /// A local or argument index that was not declared.
    BadIndex,
    /// `.locals` without `init`: not verifiable.
    UninitialisedLocals,
    /// A call or field reference that matches no definition.
    UnknownMember,
    /// A type where it cannot stand: a byref field or method return (a managed
    /// pointer that could outlive the frame it points into), or `void` as
    /// anything but a whole return type.
    BadType,
    /// The `.entrypoint` method is missing, repeated or has the wrong shape.
    BadEntryPoint,
}

/// A refusal to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The artifact is wrong.
    Rejected {
        /// Which check failed.
        code: LoadCode,
        /// The method being loaded, or empty outside a method.
        method: String,
        /// 1-based source line.
        line: u32,
        /// What was found.
        detail: String,
    },
    /// The machine does not model this (SM13). Not a claim that it is wrong.
    Unmodelled {
        /// The construct.
        what: String,
        /// The method being loaded, or empty outside a method.
        method: String,
        /// 1-based source line.
        line: u32,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Rejected {
                code,
                method,
                line,
                detail,
            } => {
                write!(f, "line {line}, method `{method}`: {code:?}: {detail}")
            }
            LoadError::Unmodelled { what, method, line } => {
                write!(f, "line {line}, method `{method}`: unmodelled: {what}")
            }
        }
    }
}

impl std::error::Error for LoadError {}
