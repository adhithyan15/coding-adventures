//! Why a module was not loaded (LANG110 SM09).
//!
//! Three different things must never be confused:
//!
//! * [`LoadError::Rejected`]: the bytes are wrong. A back-end finding.
//! * [`LoadError::Unmodelled`]: the bytes may be fine; *this machine* does not
//!   know the construct. A conformance cell records `unmodelled`, never pass.
//! * [`LoadError::Limit`]: no verdict; the budget ran out.

use std::fmt;

/// Which load check fired. A closed list, so a test can name the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadCode {
    /// Truncated, bad magic, a wrong size or trailing bytes in the IFF form.
    Format,
    /// A required chunk is missing, or a chunk appears twice.
    ChunkSet,
    /// A table entry or an index into a table is wrong.
    Index,
    /// An instruction is truncated or an operand has the wrong kind.
    Instruction,
    /// A label is undefined, duplicated or out of the function, or control can
    /// run into the next function.
    Label,
    /// The `label, func_info, label` shape or the function table is wrong.
    Function,
    /// A call's arity does not match its target.
    Arity,
    /// A register is read before it is written, or is beyond the live count.
    Register,
    /// `allocate`, `deallocate` and `return` do not match, or a Y slot is bad.
    Frame,
    /// A list cell is built on heap that `test_heap` did not reserve.
    Heap,
}

/// Which load-time budget ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadLimit {
    /// Instructions checked by the dataflow.
    Work,
    /// Bytes the loader would keep, approximately.
    Memory,
}

/// A refused module. `offset` is a byte offset: into the file for container
/// errors, into the `Code` chunk for instruction errors. `function` is empty
/// outside code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Rejected { code: LoadCode, function: String, offset: usize, detail: String },
    Unmodelled { what: String, function: String, offset: usize },
    Limit { limit: LoadLimit, offset: usize },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Rejected { code, function, offset, detail } => {
                write!(f, "rejected ({code:?}) in `{function}` at {offset}: {detail}")
            }
            LoadError::Unmodelled { what, function, offset } => {
                write!(f, "unmodelled {what} in `{function}` at {offset}")
            }
            LoadError::Limit { limit, offset } => write!(f, "load {limit:?} limit reached at {offset}"),
        }
    }
}

impl std::error::Error for LoadError {}

pub(crate) fn reject<T>(code: LoadCode, offset: usize, detail: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Rejected { code, function: String::new(), offset, detail: detail.into() })
}

pub(crate) fn unmodelled<T>(what: impl Into<String>, offset: usize) -> Result<T, LoadError> {
    Err(LoadError::Unmodelled { what: what.into(), function: String::new(), offset })
}

impl LoadError {
    /// Name the function an error was found in.
    pub(crate) fn in_function(mut self, name: &str) -> Self {
        match &mut self {
            LoadError::Rejected { function, .. } | LoadError::Unmodelled { function, .. } => {
                *function = name.to_string();
            }
            LoadError::Limit { .. } => {}
        }
        self
    }
}
