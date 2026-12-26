//! One line of `.ll` text to tokens.
//!
//! The back end writes one construct per line, so the reader never needs a
//! multi-line token and never recurses.

/// One token, borrowing the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok<'a> {
    /// A keyword, type name, label or number: `add`, `i64`, `-7`, `0x3FF…`.
    Word(&'a str),
    /// `%name` or `%"name"`, without the sigil.
    Local(String),
    /// `@name` or `@"name"`, without the sigil.
    Global(String),
    /// `c"…"`, unescaped.
    Bytes(Vec<u8>),
    /// `"…"`, unescaped.
    Str(Vec<u8>),
    Punct(char),
    /// `...`
    Ellipsis,
}

fn word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'$' | b'.' | b'_' | b'-' | b'+')
}

/// Read a quoted string whose opening quote is at `at`; returns the bytes and
/// the index after the closing quote. LLVM escapes are `\\` and `\XX`.
fn quoted(line: &[u8], at: usize) -> Result<(Vec<u8>, usize), &'static str> {
    let mut out = Vec::new();
    let mut i = at + 1;
    while let Some(&c) = line.get(i) {
        match c {
            b'"' => return Ok((out, i + 1)),
            b'\\' if line.get(i + 1) == Some(&b'\\') => {
                out.push(b'\\');
                i += 2;
            }
            b'\\' => {
                let hex = |k: usize| line.get(k).and_then(|c| (*c as char).to_digit(16));
                let (Some(h), Some(l)) = (hex(i + 1), hex(i + 2)) else {
                    return Err("bad escape");
                };
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    Err("unterminated string")
}

/// Why a line has no tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexError {
    /// Not in the grammar.
    Bad(&'static str),
    /// More tokens than the caller's bound.
    TooMany,
}

impl From<&'static str> for LexError {
    fn from(why: &'static str) -> Self {
        LexError::Bad(why)
    }
}

/// At most `max` tokens of `line`, comment removed. The bound is checked as
/// they are made, so a hostile line never builds a longer list.
pub fn tokenize(line: &str, max: usize) -> Result<Vec<Tok<'_>>, LexError> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let word_end = |mut k: usize| {
        while bytes.get(k).is_some_and(|c| word_char(*c)) {
            k += 1;
        }
        k
    };
    while let Some(&c) = bytes.get(i) {
        if out.len() > max {
            return Err(LexError::TooMany);
        }
        match c {
            b' ' | b'\t' | b'\r' => i += 1,
            b';' => break,
            b'%' | b'@' => {
                let (name, next) = if bytes.get(i + 1) == Some(&b'"') {
                    let (raw, next) = quoted(bytes, i + 1)?;
                    (String::from_utf8(raw).map_err(|_| LexError::Bad("name is not UTF-8"))?, next)
                } else {
                    let end = word_end(i + 1);
                    (line[i + 1..end].to_string(), end)
                };
                if name.is_empty() {
                    return Err("empty name".into());
                }
                out.push(if c == b'%' { Tok::Local(name) } else { Tok::Global(name) });
                i = next;
            }
            b'c' if bytes.get(i + 1) == Some(&b'"') => {
                let (s, next) = quoted(bytes, i + 1)?;
                out.push(Tok::Bytes(s));
                i = next;
            }
            b'"' => {
                let (s, next) = quoted(bytes, i)?;
                out.push(Tok::Str(s));
                i = next;
            }
            b'.' if bytes[i..].starts_with(b"...") => {
                out.push(Tok::Ellipsis);
                i += 3;
            }
            b'=' | b',' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'*' | b':' | b'#' | b'!' => {
                out.push(Tok::Punct(c as char));
                i += 1;
            }
            _ if word_char(c) => {
                let end = word_end(i);
                out.push(Tok::Word(&line[i..end]));
                i = end;
            }
            _ => return Err("unexpected character".into()),
        }
    }
    if out.len() > max {
        return Err(LexError::TooMany);
    }
    Ok(out)
}
