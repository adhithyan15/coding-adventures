//! The closed list of ways the seam can say no.
//!
//! Every variant is a bare word. None carries a byte, a name, a value or a
//! position from the input, so an error can be logged or shown without
//! leaking what a person typed (CWE-209). The one exception,
//! [`SeamError::Rejected`], carries a `&'static str`: a sentence that was
//! written into the program, which therefore cannot quote the input.
//!
//! The order is the contract's order
//! (`code/specs/contracts/mosaic-app-seam`): variant 1 is MSEAM-001, and new
//! variants go at the end.

use std::fmt;

/// Why a document, a value or a step was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamError {
    /// The document is over its byte cap.
    TooLarge,
    /// The bytes are not UTF-8.
    NotUtf8,
    /// The document ends before its value does.
    Truncated,
    /// Not JSON, a number JSON cannot hold, or bytes after the value.
    Malformed,
    /// Arrays and objects nested past the depth cap.
    TooDeep,
    /// More values than the cap.
    TooManyValues,
    /// More string and member-name bytes than a cap.
    TooMuchText,
    /// One object holds a member name twice.
    DuplicateKey,
    /// A place that needs an object holds something else.
    NotAnObject,
    /// A required member is absent.
    MissingMember,
    /// A member that is not part of the shape.
    UnknownMember,
    /// A member of the wrong JSON type.
    WrongType,
    /// An event or slot name outside the name rule.
    BadName,
    /// A value built in memory with no canonical JSON form.
    BadNumber,
    /// The app core has no event of this name.
    UnknownEvent,
    /// The app core refused the event, with a fixed reason.
    Rejected(&'static str),
    /// An operation the seam does not offer.
    Unsupported,
}

impl fmt::Display for SeamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "document is over its byte limit",
            Self::NotUtf8 => "document is not UTF-8",
            Self::Truncated => "document is truncated",
            Self::Malformed => "document is not valid JSON",
            Self::TooDeep => "document is nested too deeply",
            Self::TooManyValues => "document holds too many values",
            Self::TooMuchText => "document holds too much text",
            Self::DuplicateKey => "object holds a member name twice",
            Self::NotAnObject => "expected an object",
            Self::MissingMember => "a required member is missing",
            Self::UnknownMember => "an unknown member is present",
            Self::WrongType => "a member has the wrong type",
            Self::BadName => "name is not allowed",
            Self::BadNumber => "number has no canonical JSON form",
            Self::UnknownEvent => "unknown event",
            Self::Rejected(reason) => reason,
            Self::Unsupported => "operation is not supported",
        })
    }
}

impl std::error::Error for SeamError {}
