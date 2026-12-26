//! Why a class was not loaded (LANG110 SM09).
//!
//! Two different things must never be confused:
//!
//! * [`LoadError::Rejected`]: the bytes are wrong. A real JVM should refuse
//!   them too, so this is a back-end finding.
//! * [`LoadError::Unmodelled`]: the bytes may be fine; *this machine* does not
//!   know the construct. A conformance cell records `unmodelled`, never pass.

use std::fmt;

/// Which load check fired. A closed list, so a test can name the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadCode {
    /// Truncated, bad magic, bad version or trailing bytes (JVMS §4.1).
    Format,
    /// A constant-pool tag or index is wrong (§4.4).
    ConstantPool,
    /// A name or descriptor is malformed (§4.2, §4.3).
    Descriptor,
    /// Access flags, duplicate members or a bad `Code` shape (§4.5, §4.6).
    Structure,
    /// An instruction is truncated or an operand is out of range (§4.9.1).
    Instruction,
    /// A branch or handler does not land on an instruction (§4.9.1).
    BranchTarget,
    /// Control can run past the last instruction (§4.9.2).
    FallsOffEnd,
    /// The stack would be deeper than `max_stack`, or shallower than empty.
    StackDepth,
    /// A local index is outside `max_locals`, or a local is unusable.
    Local,
    /// A value has the wrong type for its use (§4.10.2).
    Type,
    /// An uninitialised object is used before `<init>` (§4.10.2.4).
    Uninitialised,
    /// A member of this class that does not exist (§5.4.3).
    Unresolved,
}

/// Which load-time budget ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadLimit {
    /// Instructions decoded and type-state words checked.
    Work,
    /// Bytes the loader would keep, approximately.
    Memory,
}

/// A refused class file. `offset` is a byte offset: into the file for format
/// errors, into the method's code for instruction errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Rejected { code: LoadCode, method: String, offset: usize, detail: String },
    Unmodelled { what: String, method: String, offset: usize },
    /// The class needs more than the [`crate::LoadLimits`] allow. No verdict on
    /// the bytes, and never a pass.
    Limit { limit: LoadLimit, method: String, offset: usize },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Rejected { code, method, offset, detail } => {
                write!(f, "rejected ({code:?}) in `{method}` at {offset}: {detail}")
            }
            LoadError::Unmodelled { what, method, offset } => {
                write!(f, "unmodelled {what} in `{method}` at {offset}")
            }
            LoadError::Limit { limit, method, offset } => {
                write!(f, "load {limit:?} limit reached in `{method}` at {offset}")
            }
        }
    }
}

impl std::error::Error for LoadError {}

pub(crate) fn reject<T>(code: LoadCode, method: &str, offset: usize, detail: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Rejected { code, method: method.to_string(), offset, detail: detail.into() })
}

pub(crate) fn unmodelled<T>(what: impl Into<String>, method: &str, offset: usize) -> Result<T, LoadError> {
    Err(LoadError::Unmodelled { what: what.into(), method: method.to_string(), offset })
}
