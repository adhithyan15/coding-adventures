//! Error types and O(1) bounded error formatting for `indian-music-theory`.
//!
//! All error messages are truncated to at most [`MAX_ERROR_MESSAGE_BYTES`] on a
//! UTF-8 scalar boundary so hostile inputs cannot trigger unbounded error string
//! allocations (`CWE-400`).

use std::error::Error;
use std::fmt;

/// Maximum UTF-8 byte length stored in any [`MusicTheoryError`] message.
pub const MAX_ERROR_MESSAGE_BYTES: usize = 256;

/// Truncate an error message to at most [`MAX_ERROR_MESSAGE_BYTES`] on a UTF-8 boundary.
pub(crate) fn bound_error_message(message: impl Into<String>) -> String {
    let raw = message.into();
    if raw.len() <= MAX_ERROR_MESSAGE_BYTES {
        return raw;
    }
    let ellipsis = "...";
    let max_prefix = MAX_ERROR_MESSAGE_BYTES.saturating_sub(ellipsis.len());
    let mut end = max_prefix;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    let mut bounded = String::with_capacity(end + ellipsis.len());
    bounded.push_str(&raw[..end]);
    bounded.push_str(ellipsis);
    bounded
}

/// Errors produced by `indian-music-theory` validation, parsing, and synthesis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicTheoryError {
    /// Parameter out of range, non-finite floating-point value, or invalid index (`CWE-20`).
    InvalidInput(String),
    /// Checked integer or rational arithmetic overflow (`CWE-190`).
    Overflow(String),
    /// Malformed Scala `.scl` document or syntax error (`CWE-20`).
    MalformedScale(String),
    /// Pre-flight size or event capacity limit exceeded (`CWE-400`).
    CapacityExceeded(String),
}

impl MusicTheoryError {
    /// Construct an [`MusicTheoryError::InvalidInput`] with O(1) bounded message length.
    pub fn invalid_input(msg: impl Into<String>) -> Self {
        Self::InvalidInput(bound_error_message(msg))
    }

    /// Construct a [`MusicTheoryError::Overflow`] with O(1) bounded message length.
    pub fn overflow(msg: impl Into<String>) -> Self {
        Self::Overflow(bound_error_message(msg))
    }

    /// Construct a [`MusicTheoryError::MalformedScale`] with O(1) bounded message length.
    pub fn malformed_scale(msg: impl Into<String>) -> Self {
        Self::MalformedScale(bound_error_message(msg))
    }

    /// Construct a [`MusicTheoryError::CapacityExceeded`] with O(1) bounded message length.
    pub fn capacity_exceeded(msg: impl Into<String>) -> Self {
        Self::CapacityExceeded(bound_error_message(msg))
    }
}

impl fmt::Display for MusicTheoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::Overflow(msg) => write!(f, "arithmetic overflow: {msg}"),
            Self::MalformedScale(msg) => write!(f, "malformed scale: {msg}"),
            Self::CapacityExceeded(msg) => write!(f, "capacity exceeded: {msg}"),
        }
    }
}

impl Error for MusicTheoryError {}
