//! # The lexer: lines and single-space-separated tokens
//!
//! HNLF is a line format. A line is the bytes up to (not including) a `\n`.
//! The lexer enforces the *spelling* rules of spec section 2 and nothing else;
//! meaning (ranges, ordering, uniqueness) belongs to the reader.
//!
//! The rules, and the byte spelling each one stops:
//!
//! | Rule                                         | Rejects                               |
//! |----------------------------------------------|---------------------------------------|
//! | every line ends with exactly one `\n`        | missing final newline, `\r\n` (the    |
//! |                                              | `\r` stays in the last token and      |
//! |                                              | fails its grammar)                    |
//! | tokens are separated by exactly one space    | double space, leading space, tabs     |
//! | no token is empty                            | blank lines, trailing space           |
//! | an integer is `0` or `[1-9][0-9]*`, 1-10 dig | `+1`, `007`, `-1`, an 11-digit number |
//! | a name is `[A-Za-z_][A-Za-z0-9_.$]*`        | non-ASCII bytes, a BOM, spaces        |
//!
//! There is no state beyond a cursor into the line, no look-behind and no
//! recursion. Every function here is `O(token length)`, and a token is
//! consumed once.
//!
//! ## Why integers stop at 10 digits
//!
//! The longest value ever needed is below 2^23 (the hard ceilings). A 10-digit
//! number is below 10^10 < 2^34, so it fits `u64` with huge margin and the
//! sums and products in the header checks (`PI * max_port_width`, the
//! size-consistency sum) cannot overflow. An attacker cannot ask the lexer
//! for a bignum: the digit count is checked *before* any arithmetic.

use crate::error::{ErrorKind, HnlfError};
use crate::model::check_name;

/// A token and where it starts in the whole input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok<'a> {
    pub bytes: &'a [u8],
    pub off: usize,
}

/// An integer token, already range-checked for form.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Int<'a> {
    pub v: u64,
    pub tok: Tok<'a>,
}

/// One line, with a cursor over its tokens.
pub(crate) struct Line<'a> {
    b: &'a [u8],
    /// Offset of the line's first byte in the whole input.
    pub off: usize,
    /// 1-based line number.
    pub no: usize,
    pos: usize,
    first: bool,
}

impl<'a> Line<'a> {
    pub fn new(b: &'a [u8], off: usize, no: usize) -> Self {
        Line {
            b,
            off,
            no,
            pos: 0,
            first: true,
        }
    }

    /// An error positioned at `tok`.
    pub fn err(&self, kind: ErrorKind, tok: &Tok<'_>) -> HnlfError {
        HnlfError::at(kind, self.no, tok.off, tok.bytes)
    }

    /// An error positioned at the cursor (for "ran out of tokens").
    fn err_here(&self, kind: ErrorKind) -> HnlfError {
        let rest = &self.b[self.pos.min(self.b.len())..];
        HnlfError::at(kind, self.no, self.off + self.pos, rest)
    }

    /// The next token. Tokens are separated by exactly one space; an empty
    /// token (two spaces in a row, a leading space, a trailing space where a
    /// token is still required) is an error.
    pub fn word(&mut self) -> Result<Tok<'a>, HnlfError> {
        if !self.first {
            // After a token the cursor sits on a space or at the line end.
            if self.pos >= self.b.len() {
                return Err(self.err_here(ErrorKind::MissingToken));
            }
            self.pos += 1; // consume the one separating space
        }
        self.first = false;
        let start = self.pos;
        while self.pos < self.b.len() && self.b[self.pos] != b' ' {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(HnlfError::bare(
                ErrorKind::EmptyToken,
                self.no,
                self.off + start,
            ));
        }
        Ok(Tok {
            bytes: &self.b[start..self.pos],
            off: self.off + start,
        })
    }

    /// Require that the line is fully consumed. Anything left is an extra
    /// token, or a trailing space.
    pub fn finish(&self) -> Result<(), HnlfError> {
        if self.pos < self.b.len() {
            Err(self.err_here(ErrorKind::TrailingToken))
        } else {
            Ok(())
        }
    }

    /// A canonical decimal integer: `0` or `[1-9][0-9]*`, at most 10 digits.
    pub fn int(&mut self) -> Result<Int<'a>, HnlfError> {
        let tok = self.word()?;
        let b = tok.bytes;
        // Length first: a hostile 1 MB "integer" is rejected by one compare.
        // (`word` never returns an empty token, so `b` has a first byte.)
        let well_formed = b.len() <= 10
            && b.iter().all(u8::is_ascii_digit)
            && (b.first() != Some(&b'0') || b.len() == 1);
        if !well_formed {
            return Err(self.err(ErrorKind::BadInteger, &tok));
        }
        let v = b.iter().fold(0u64, |a, &d| a * 10 + u64::from(d - b'0'));
        Ok(Int { v, tok })
    }

    /// A name token (grammar and length, spec 2).
    pub fn name(&mut self, max_len: u64) -> Result<Tok<'a>, HnlfError> {
        let tok = self.word()?;
        match check_name(tok.bytes, max_len) {
            Ok(()) => Ok(tok),
            Err(kind) => Err(self.err(kind, &tok)),
        }
    }
}

/// Walks the lines of the input. Each call returns the next line, which must
/// end in `\n`.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
    lineno: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8], pos: usize, lineno: usize) -> Self {
        Cursor { bytes, pos, lineno }
    }

    /// Byte offset of the next unread byte.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Number of the last line returned.
    pub fn lineno(&self) -> usize {
        self.lineno
    }

    /// Total length of the input.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Return the next line (without its `\n`). `UnexpectedEof` when no
    /// bytes remain, `MissingNewline` when bytes remain but none is `\n`.
    ///
    /// Loop audit: the scan for `\n` visits each byte of the line once, and
    /// the cursor then moves past it, so the whole file is scanned once.
    pub fn next_line(&mut self) -> Result<Line<'a>, HnlfError> {
        let no = self.lineno + 1;
        if self.pos >= self.bytes.len() {
            return Err(HnlfError::bare(ErrorKind::UnexpectedEof, no, self.pos));
        }
        let rest = &self.bytes[self.pos..];
        match rest.iter().position(|&b| b == b'\n') {
            None => Err(HnlfError::at(ErrorKind::MissingNewline, no, self.pos, rest)),
            Some(n) => {
                let line = Line::new(&rest[..n], self.pos, no);
                self.pos += n + 1;
                self.lineno = no;
                Ok(line)
            }
        }
    }
}
