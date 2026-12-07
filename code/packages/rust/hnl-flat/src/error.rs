//! # Errors: closed kinds, a position, and a bounded echo
//!
//! The reader stops at the **first** error (spec section 3). It never
//! collects a list, so a hostile file cannot make the diagnostics grow with
//! the input. An error carries exactly four things:
//!
//! | Field    | Meaning                                                        |
//! |----------|----------------------------------------------------------------|
//! | `kind`   | a variant of the closed [`ErrorKind`] enum                     |
//! | `line`   | the 1-based line number (0 when there is no line, see below)   |
//! | `offset` | the byte offset of the offending token (or line) in the input  |
//! | `token`  | at most 32 bytes of the offending token, escaped to ASCII      |
//!
//! ## Why the echo is escaped and capped
//!
//! An error message is output. If a hostile file could put its own bytes into
//! a log line, it could forge log entries (CWE-117), inject terminal escape
//! codes, or make one tiny error print megabytes. So:
//!
//! * the echo is cut to the first [`MAX_ECHO`] (32) bytes of the token;
//! * every byte outside printable ASCII (`0x20..=0x7E`), and the backslash
//!   itself, is escaped: a byte outside the printable range becomes `\xNN`
//!   (two lowercase hex digits) and the backslash becomes `\\` (two
//!   backslashes).  The result can hold only characters `0x20..=0x7E`, so no
//!   newline, no ESC, no NUL, no UTF-8;
//! * the `Display` text is built from the kind, the numbers and that echo,
//!   never from the raw input.
//!
//! Errors raised by the *writer* about a hand-built value have no input
//! bytes. For those, `line` is the line the offending element would occupy in
//! the file, `offset` is 0, and `token` is empty or a decimal number.

use std::fmt;

/// The most input bytes an error will echo. Escaping can make the printed
/// text longer (each escaped byte becomes four characters), but it is always
/// derived from at most this many input bytes.
pub const MAX_ECHO: usize = 32;

/// Every way reading or writing can fail. The enum is closed on purpose:
/// callers can `match` it exhaustively, and a new failure is a visible,
/// versioned change rather than a free-form string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    // ---- limits and framing -------------------------------------------
    /// A [`crate::Limits`] field is above its hard ceiling (spec 3.1).
    LimitAboveCeiling,
    /// The input (or, in the writer, the output) is larger than `max_bytes`.
    InputTooLarge,
    /// A line has no terminating `\n` (a missing final newline, or an empty
    /// input). Bytes such as `\r` are not newlines; they fail in the lexer.
    MissingNewline,
    /// No `\n` within the first 341 bytes: the header cannot be that long.
    HeaderTooLong,
    /// The input ended where another line was required.
    UnexpectedEof,
    /// Bytes follow the `end` line.
    TrailingData,

    // ---- lexical -------------------------------------------------------
    /// An empty token: a leading space, a double space, a trailing space
    /// before a token that is required, or a blank line.
    EmptyToken,
    /// The line ended before all of its tokens were read.
    MissingToken,
    /// The line has bytes left after its last token (extra tokens, or a
    /// trailing space).
    TrailingToken,
    /// Not `0` or `[1-9][0-9]*`, or more than 10 digits.
    BadInteger,
    /// A name that does not match `[A-Za-z_][A-Za-z0-9_.$]*`.
    BadName,
    /// A name longer than the name-length limit (at most 256 bytes).
    NameTooLong,
    /// The first token of the file is not `hnlf`.
    BadMagic,
    /// The version token is not exactly `1`.
    BadVersion,
    /// The first token of a body line is not one of `i o f c n end`.
    UnknownLine,
    /// A cell or flop kind that is not in the closed tables of spec 1.1/1.2.
    BadKind,

    // ---- header --------------------------------------------------------
    /// A header count is above its limit.
    CountAboveLimit,
    /// The header counts contradict each other (`PI > IB`, `IB > PI*width`,
    /// `N > F + C`, ...).
    HeaderInconsistent,
    /// The declared counts need more bytes than the file has (spec 3, step 3).
    SizeInconsistent,

    // ---- body structure -----------------------------------------------
    /// A line of a kind other than the one the header's counts require next.
    CountMismatch,
    /// A port width of 0.
    WidthZero,
    /// A port width above `max_port_width`.
    WidthTooLarge,
    /// Port widths add up to more than (or, at the end, to something other
    /// than) the header's `IB` / `OB`.
    WidthSumMismatch,
    /// An id that is not below `T`.
    IdOutOfRange,
    /// A cell input that is not smaller than the cell's own output id.
    ForwardRead,
    /// A flop `CLK` pin that is not a primary-input id.
    ClockNotInput,
    /// Two different clock ids.
    ClockMismatch,
    /// The clock id appears on a pin other than a `CLK` pin, or in an output.
    ClockUsedAsData,
    /// An `R` or `S` pin whose id depends on a flop.
    ResetNotStateIndependent,
    /// A symbol id outside the flop/cell range `[Q0, T)`.
    SymbolIdRange,
    /// Symbol ids that are not strictly increasing.
    SymbolOrder,
    /// A symbol bit that is not below `max_port_width`.
    BitOutOfRange,
    /// A port name used twice (inputs and outputs share one namespace).
    DuplicatePortName,
    /// A symbol `(name, bit)` pair used twice.
    DuplicateSymbol,

    // ---- writer only ---------------------------------------------------
    /// A value whose list lengths do not fit its kind (a cell with the
    /// wrong number of inputs, `r`/`s` present or absent against the kind).
    ValueArity,
}

/// A reader or writer failure. See the module documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HnlfError {
    /// What went wrong.
    pub kind: ErrorKind,
    /// 1-based line number; 0 only for errors that precede any line
    /// (invalid `Limits`).
    pub line: usize,
    /// Byte offset of the offending token (or line) in the input.
    pub offset: usize,
    /// At most [`MAX_ECHO`] input bytes of the offending token, escaped to
    /// printable ASCII (see [`escape_token`]).
    pub token: String,
}

impl HnlfError {
    /// Build an error that echoes `token` (cut to 32 bytes, then escaped).
    pub(crate) fn at(kind: ErrorKind, line: usize, offset: usize, token: &[u8]) -> Self {
        HnlfError {
            kind,
            line,
            offset,
            token: escape_token(token),
        }
    }

    /// An error with no token to echo.
    pub(crate) fn bare(kind: ErrorKind, line: usize, offset: usize) -> Self {
        Self::at(kind, line, offset, b"")
    }
}

/// Cut `token` to its first [`MAX_ECHO`] bytes and escape it to printable
/// ASCII: bytes `0x20..=0x7E` pass through except `\`, which becomes `\\`;
/// every other byte becomes `\xNN`.
///
/// ```
/// assert_eq!(hnl_flat::escape_token(b"ab\r\n\xff\\"), "ab\\x0d\\x0a\\xff\\\\");
/// ```
pub fn escape_token(token: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let cut = &token[..token.len().min(MAX_ECHO)];
    let mut out = String::with_capacity(cut.len());
    for &b in cut {
        if b == b'\\' {
            out.push_str("\\\\");
        } else if (0x20..=0x7e).contains(&b) {
            out.push(b as char);
        } else {
            out.push_str("\\x");
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}

impl fmt::Display for HnlfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "hnlf: {:?} at line {} (byte {})",
            self.kind, self.line, self.offset
        )?;
        if !self.token.is_empty() {
            write!(f, ": `{}`", self.token)?;
        }
        Ok(())
    }
}

impl std::error::Error for HnlfError {}
