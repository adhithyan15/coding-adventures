//! Typed errors for the IIR wire format (LANG107 §2.13).
//!
//! # The rules these types follow
//!
//! * **One closed enum per layer.** [`DecodeError`] is everything that can go
//!   wrong reading bytes; [`EncodeError`] everything that can go wrong writing
//!   them. There is no `Other(String)`: a caller can match on every failure.
//! * **A stable code**, `IIR-<L><nnn>`. `D` is decoding, `W` is writing the
//!   wire format. Codes are append-only: a number is never reused.
//! * **Typed fields, not pre-formatted text**, plus a [`Location`] where there
//!   is one.
//! * **Two plain sentences** of `Display`: what happened, then the likely
//!   cause. Tests assert on the variant or the code, never on the wording.
//! * **No trap kind.** Neither layer runs a program, so neither error is a
//!   program fault (rule E5).
//!
//! # Why names are cut short
//!
//! A function name comes from the same untrusted stream as everything else and
//! may be megabytes long. An error that copied it whole would let a small
//! attack produce a huge log line, so [`Name`] keeps at most
//! [`MAX_ERROR_NAME_CHARS`](crate::module::MAX_ERROR_NAME_CHARS) characters
//! and records the real length.

use std::fmt;

use crate::module::MAX_ERROR_NAME_CHARS;

/// A stable error code such as `IIR-D001`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ErrorCode(pub &'static str);

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A bounded copy of a name, safe to put in an error message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    head: String,
    bytes: usize,
}

impl Name {
    /// Copy at most `MAX_ERROR_NAME_CHARS` characters of `name`.
    pub fn new(name: &str) -> Name {
        Name { head: name.chars().take(MAX_ERROR_NAME_CHARS).collect(), bytes: name.len() }
    }

    /// The kept characters (the whole name unless it was cut).
    pub fn as_str(&self) -> &str {
        &self.head
    }
}

impl fmt::Display for Name {
    // `{:?}` quotes and escapes, so a newline or terminal control sequence in
    // a hostile name cannot forge extra lines of output.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.head)?;
        if self.head.len() < self.bytes {
            write!(f, "… ({} bytes)", self.bytes)?;
        }
        Ok(())
    }
}

/// Where in a module something went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The function being read or written.
    pub function: Name,
    /// The instruction's index, when the failure is inside one.
    pub index: Option<usize>,
    /// The instruction's op, when it was known by then.
    pub op: Option<Name>,
}

impl Location {
    pub(crate) fn function(name: &str) -> Location {
        Location { function: Name::new(name), index: None, op: None }
    }

    pub(crate) fn instruction(name: &str, index: usize, op: Option<&str>) -> Location {
        Location { function: Name::new(name), index: Some(index), op: op.map(Name::new) }
    }
}

/// ` in function "f" at instruction 3 (op "add")`, or nothing.
struct At<'a>(&'a Option<Location>);

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(at) = self.0 else { return Ok(()) };
        write!(f, " in function {}", at.function)?;
        if let Some(index) = at.index {
            write!(f, " at instruction {index}")?;
        }
        if let Some(op) = &at.op {
            write!(f, " (op {op})")?;
        }
        Ok(())
    }
}

/// Which part of a module a length, count or flag belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    ModuleName,
    Language,
    EntryPoint,
    Functions,
    FunctionName,
    ReturnType,
    Parameters,
    ParameterName,
    ParameterType,
    Instructions,
    RegisterCount,
    Op,
    HasDestination,
    Destination,
    TypeHint,
    Operands,
    VariableOperand,
    BoolOperand,
    StringOperand,
    BytesOperand,
    Exports,
    ExportName,
    ExportAlias,
    Imports,
    ImportModule,
    ImportName,
    ImportAlias,
    ImportParameterTypes,
    ImportParameterType,
    ImportReturnType,
    StringCeilingPresence,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Field::ModuleName => "module name",
            Field::Language => "language",
            Field::EntryPoint => "entry point",
            Field::Functions => "function count",
            Field::FunctionName => "function name",
            Field::ReturnType => "return type",
            Field::Parameters => "parameter count",
            Field::ParameterName => "parameter name",
            Field::ParameterType => "parameter type",
            Field::Instructions => "instruction count",
            Field::RegisterCount => "register count",
            Field::Op => "op",
            Field::HasDestination => "destination flag",
            Field::Destination => "destination",
            Field::TypeHint => "type hint",
            Field::Operands => "operand count",
            Field::VariableOperand => "variable operand",
            Field::BoolOperand => "boolean operand",
            Field::StringOperand => "string operand",
            Field::BytesOperand => "byte-string operand",
            Field::Exports => "export count",
            Field::ExportName => "export name",
            Field::ExportAlias => "export alias",
            Field::Imports => "import count",
            Field::ImportModule => "import module name",
            Field::ImportName => "import function name",
            Field::ImportAlias => "import alias",
            Field::ImportParameterTypes => "import parameter count",
            Field::ImportParameterType => "import parameter type",
            Field::ImportReturnType => "import return type",
            Field::StringCeilingPresence => "string-ceiling presence flag",
        })
    }
}

/// A tagged section that follows the functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Exports,
    Imports,
    StringCeiling,
}

impl fmt::Display for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Section::Exports => "exports",
            Section::Imports => "imports",
            Section::StringCeiling => "string-ceiling",
        })
    }
}

/// Why [`deserialise`](crate::serialise::deserialise) refused a stream.
///
/// `offset` is the byte position at which the problem was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// `IIR-D001`: the stream ends before a value does.
    Truncated { at: Option<Location>, offset: usize, need: usize, have: usize },
    /// `IIR-D002`: a count promises more entries than the rest of the stream
    /// could hold, even if every entry were as small as possible.
    CountExceedsInput { at: Option<Location>, offset: usize, field: Field, count: usize, remaining: usize },
    /// `IIR-D003`: the first four bytes are not `IIR\0`.
    BadMagic { found: [u8; 4] },
    /// `IIR-D004`: a version this reader does not know.
    UnsupportedVersion { major: u8, minor: u8 },
    /// `IIR-D005`: a text field that is not UTF-8.
    InvalidUtf8 { at: Option<Location>, offset: usize, field: Field },
    /// `IIR-D006`: an operand kind byte this version does not define.
    UnknownOperandKind { at: Option<Location>, offset: usize, got: u8 },
    /// `IIR-D007`: a type-status byte other than 0, 1 or 2.
    UnknownTypeStatus { at: Option<Location>, offset: usize, got: u8 },
    /// `IIR-D008`: a yes/no byte other than 0 or 1.
    BadFlag { at: Option<Location>, offset: usize, field: Field, got: u8 },
    /// `IIR-D009`: the wrong tag where a section should start.
    WrongSectionTag { offset: usize, section: Section, got: u8 },
    /// `IIR-D010`: bytes after the end of the module.
    TrailingBytes { offset: usize, count: usize },
    /// `IIR-D011`: the host would not give the reader memory.
    OutOfMemory { at: Option<Location>, offset: usize, requested: usize },
}

impl DecodeError {
    /// The stable code of this failure.
    pub fn code(&self) -> ErrorCode {
        ErrorCode(match self {
            DecodeError::Truncated { .. } => "IIR-D001",
            DecodeError::CountExceedsInput { .. } => "IIR-D002",
            DecodeError::BadMagic { .. } => "IIR-D003",
            DecodeError::UnsupportedVersion { .. } => "IIR-D004",
            DecodeError::InvalidUtf8 { .. } => "IIR-D005",
            DecodeError::UnknownOperandKind { .. } => "IIR-D006",
            DecodeError::UnknownTypeStatus { .. } => "IIR-D007",
            DecodeError::BadFlag { .. } => "IIR-D008",
            DecodeError::WrongSectionTag { .. } => "IIR-D009",
            DecodeError::TrailingBytes { .. } => "IIR-D010",
            DecodeError::OutOfMemory { .. } => "IIR-D011",
        })
    }

    /// Fill in the location, unless a more precise one is already there.
    pub(crate) fn locate(mut self, location: impl FnOnce() -> Location) -> DecodeError {
        match &mut self {
            DecodeError::Truncated { at, .. }
            | DecodeError::CountExceedsInput { at, .. }
            | DecodeError::InvalidUtf8 { at, .. }
            | DecodeError::UnknownOperandKind { at, .. }
            | DecodeError::UnknownTypeStatus { at, .. }
            | DecodeError::BadFlag { at, .. }
            | DecodeError::OutOfMemory { at, .. } => {
                if at.is_none() {
                    *at = Some(location());
                }
            }
            // Header and section failures are about the module as a whole.
            DecodeError::BadMagic { .. }
            | DecodeError::UnsupportedVersion { .. }
            | DecodeError::WrongSectionTag { .. }
            | DecodeError::TrailingBytes { .. } => {}
        }
        self
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated { at, offset, need, have } => write!(
                f,
                "The IIR data ends early{} at byte {offset}: {need} more bytes were needed and {have} remain. \
                 The file was probably cut short or a length in it is damaged.",
                At(at)
            ),
            DecodeError::CountExceedsInput { at, offset, field, count, remaining } => write!(
                f,
                "The {field}{} before byte {offset} is {count}, which cannot fit in the {remaining} bytes that remain. \
                 The count is probably damaged or the file was cut short.",
                At(at)
            ),
            DecodeError::BadMagic { found } => write!(
                f,
                "The data starts with the bytes {found:?} instead of the IIR signature. \
                 It is probably not a serialised IIR module."
            ),
            DecodeError::UnsupportedVersion { major, minor } => write!(
                f,
                "The data is IIR format version {major}.{minor}, and only versions 1.0 to 1.3 can be read. \
                 It was probably written by a newer toolchain or is damaged."
            ),
            DecodeError::InvalidUtf8 { at, offset, field } => write!(
                f,
                "The {field}{} at byte {offset} is not valid UTF-8. \
                 The file is probably damaged or was not written by this serialiser.",
                At(at)
            ),
            DecodeError::UnknownOperandKind { at, offset, got } => write!(
                f,
                "Operand kind {got}{} at byte {offset} is not defined for this format version. \
                 The file is probably damaged or its version byte is wrong.",
                At(at)
            ),
            DecodeError::UnknownTypeStatus { at, offset, got } => write!(
                f,
                "Type status {got}{} at byte {offset} is not 0, 1 or 2. \
                 The file is probably damaged.",
                At(at)
            ),
            DecodeError::BadFlag { at, offset, field, got } => write!(
                f,
                "The {field}{} at byte {offset} is {got} instead of 0 or 1. \
                 The file is probably damaged.",
                At(at)
            ),
            DecodeError::WrongSectionTag { offset, section, got } => write!(
                f,
                "Byte {offset} is {got} where the {section} section should start. \
                 The file is probably damaged or a count before it is wrong."
            ),
            DecodeError::TrailingBytes { offset, count } => write!(
                f,
                "The module ends at byte {offset} but {count} more bytes follow it. \
                 The file is probably damaged or has had data appended."
            ),
            DecodeError::OutOfMemory { at, offset, requested } => write!(
                f,
                "No memory was available{} at byte {offset} for {requested} more items. \
                 The module is probably too large for this host.",
                At(at)
            ),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Why [`serialise`](crate::serialise::serialise) refused a module.
///
/// Every length and count on the wire is a `u32`. A module that does not fit
/// is refused: writing `len as u32` would instead drop the high bits and
/// produce a stream that reads back as a different program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// `IIR-W001`: a name or literal longer than the format can record.
    StringTooLong { at: Option<Location>, field: Field, len: usize, max: u32 },
    /// `IIR-W002`: more entries (or registers) than the format can record.
    CountTooLarge { at: Option<Location>, field: Field, count: usize, max: u32 },
}

impl EncodeError {
    /// The stable code of this failure.
    pub fn code(&self) -> ErrorCode {
        ErrorCode(match self {
            EncodeError::StringTooLong { .. } => "IIR-W001",
            EncodeError::CountTooLarge { .. } => "IIR-W002",
        })
    }

    pub(crate) fn locate(mut self, location: impl FnOnce() -> Location) -> EncodeError {
        match &mut self {
            EncodeError::StringTooLong { at, .. } | EncodeError::CountTooLarge { at, .. } => {
                if at.is_none() {
                    *at = Some(location());
                }
            }
        }
        self
    }
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::StringTooLong { at, field, len, max } => write!(
                f,
                "The {field}{} is {len} bytes long, over the format's limit of {max}. \
                 The compiler that built this module probably produced a runaway string.",
                At(at)
            ),
            EncodeError::CountTooLarge { at, field, count, max } => write!(
                f,
                "The {field}{} is {count}, over the format's limit of {max}. \
                 The compiler that built this module probably produced a runaway value.",
                At(at)
            ),
        }
    }
}

impl std::error::Error for EncodeError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// One of every variant of both enums, with unremarkable values.
    fn all() -> Vec<(ErrorCode, String)> {
        let at = Some(Location::instruction("f", 3, Some("add")));
        let field = Field::Op;
        let decode = [
            DecodeError::Truncated { at: at.clone(), offset: 1, need: 4, have: 0 },
            DecodeError::CountExceedsInput { at: at.clone(), offset: 1, field, count: 9, remaining: 0 },
            DecodeError::BadMagic { found: *b"nope" },
            DecodeError::UnsupportedVersion { major: 9, minor: 9 },
            DecodeError::InvalidUtf8 { at: at.clone(), offset: 1, field },
            DecodeError::UnknownOperandKind { at: at.clone(), offset: 1, got: 9 },
            DecodeError::UnknownTypeStatus { at: at.clone(), offset: 1, got: 9 },
            DecodeError::BadFlag { at: at.clone(), offset: 1, field, got: 9 },
            DecodeError::WrongSectionTag { offset: 1, section: Section::Exports, got: 9 },
            DecodeError::TrailingBytes { offset: 1, count: 1 },
            DecodeError::OutOfMemory { at: at.clone(), offset: 1, requested: 1 },
        ];
        let encode = [
            EncodeError::StringTooLong { at: at.clone(), field, len: 9, max: 1 },
            EncodeError::CountTooLarge { at, field, count: 9, max: 1 },
        ];
        decode
            .iter()
            .map(|e| (e.code(), e.to_string()))
            .chain(encode.iter().map(|e| (e.code(), e.to_string())))
            .collect()
    }

    #[test]
    fn codes_are_unique_and_every_message_is_two_sentences() {
        let all = all();
        let codes: std::collections::HashSet<_> = all.iter().map(|(c, _)| *c).collect();
        assert_eq!(codes.len(), all.len());
        for (code, message) in all {
            assert!(code.0.starts_with("IIR-D") || code.0.starts_with("IIR-W"), "{code}");
            assert_eq!(code.0.len(), 8, "{code}");
            assert_eq!(message.matches(". ").count(), 1, "{code}: {message}");
            assert!(message.ends_with('.'), "{code}: {message}");
        }
    }

    #[test]
    fn a_long_or_hostile_name_is_cut_and_escaped() {
        let name = format!("a\n{}", "é".repeat(10_000));
        let shown = Name::new(&name).to_string();
        assert!(!shown.contains('\n'));
        assert!(shown.ends_with("… (20002 bytes)"), "{shown}");
        assert!(shown.chars().count() < MAX_ERROR_NAME_CHARS + 30);
        assert_eq!(Name::new("main").to_string(), "\"main\"");
    }
}
