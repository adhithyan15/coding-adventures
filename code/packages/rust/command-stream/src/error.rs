//! Typed errors. An error says *where* and *why* using offsets, table
//! identifiers and numbers. It never carries input bytes, so it is always safe
//! to log: a print job holds someone's label, a descriptor a serial number.

/// What was wrong. `field` is an index into the record's field table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorKind {
    /// The input ended inside a command or record.
    Truncated,
    /// No command prefix matches these bytes.
    UnknownCommand,
    /// A declared length or count is above its limit.
    LengthTooLarge { declared: u64, max: u64 },
    /// A record length too small to make progress, or one that disagrees with
    /// the record's layout or its container.
    BadLength,
    /// A field's value is not allowed.
    BadValue { field: u8 },
    /// A reserved field is not zero.
    Reserved { field: u8 },
    /// Two fields that must agree do not.
    Mismatch { field: u8 },
    /// Bytes left over after a complete record.
    Trailing,
    /// This command may not appear here.
    WrongOrder { id: u16 },
    /// A declared count and the number of things present differ.
    CountMismatch { expected: u64, got: u64 },
    /// Nesting beyond the schema's depth.
    TooDeep,
    /// More nodes than the limit.
    TooManyNodes,
    /// More bytes in total than the limit.
    TooLong,
    /// A record that needs a parent has none.
    Orphan { tag: u8 },
    /// An unknown record type where the schema rejects them.
    WrongType { tag: u8 },
    /// Two siblings share a value that must be unique.
    Duplicate { field: u8 },
    /// Values given to an encoder do not fit the schema.
    BadInput,
    /// The parser already failed; call `reset`.
    Failed,
    /// The schema itself is inconsistent (a programming error, found by
    /// `check`, reported rather than panicking).
    BadSchema,
}

/// An [`ErrorKind`] and the byte offset it was found at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Error {
    /// Offset from the start of the stream or record.
    pub at: u64,
    pub kind: ErrorKind,
}

impl Error {
    pub const fn new(at: u64, kind: ErrorKind) -> Self {
        Error { at, kind }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "at byte {}: {:?}", self.at, self.kind)
    }
}
