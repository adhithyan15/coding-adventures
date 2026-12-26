//! Tokens of the Partition II text, each with its line.
//!
//! ```text
//!   ldc.i4.s 63          Word("ldc.i4.s") Word("63")
//!   call int32 X::'neg'  Word Word Word("X") Punct("::") Quoted("neg")
//!   ldstr "a\tb"         Word Str("a<TAB>b")
//! ```

use crate::error::{LoadCode, LoadError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    /// An unquoted identifier, keyword, directive or number.
    Word(String),
    /// A `'single quoted'` identifier: never a keyword.
    Quoted(String),
    /// A `"double quoted"` string literal, escapes applied.
    Str(String),
    /// `{ } ( ) [ ] , : :: & = *`
    Punct(&'static str),
}

/// Hostile-input bound: the largest source the machine reads.
pub(crate) const MAX_SOURCE: usize = 4 * 1024 * 1024;

fn syntax(line: u32, detail: &str) -> LoadError {
    LoadError::Rejected {
        code: LoadCode::Syntax,
        method: String::new(),
        line,
        detail: detail.to_string(),
    }
}

fn unmodelled(line: u32, what: impl Into<String>) -> LoadError {
    LoadError::Unmodelled {
        what: what.into(),
        method: String::new(),
        line,
    }
}

pub(crate) fn lex(source: &str) -> Result<Vec<(Tok, u32)>, LoadError> {
    if source.len() > MAX_SOURCE {
        return Err(unmodelled(1, "source larger than 4 MiB"));
    }
    let mut out = Vec::new();
    let mut line = 1u32;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => line += 1,
            c if c.is_whitespace() => {}
            '/' if chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|&n| n != '\n') {
                    chars.next();
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                return Err(unmodelled(line, "`/* */` comment"))
            }
            '"' | '\'' => {
                let mut s = String::new();
                loop {
                    match chars.next() {
                        None | Some('\n') => return Err(syntax(line, "unterminated quoted text")),
                        Some(q) if q == c => break,
                        // ilasm escapes: \n \t \r, and any other character
                        // stands for itself. `\a \b \f \v`, octal escapes and
                        // line continuations are not modelled: the back end
                        // writes only `\t \n \r \\ \"`.
                        Some('\\') => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some('r') => s.push('\r'),
                            Some(d @ ('a' | 'b' | 'f' | 'v')) => {
                                return Err(unmodelled(line, format!("escape \\{d}")))
                            }
                            Some(d) if d.is_ascii_digit() || d == '\n' => {
                                return Err(unmodelled(
                                    line,
                                    "octal or line-continuation escape",
                                ))
                            }
                            Some(d) => s.push(d),
                            None => return Err(syntax(line, "unterminated escape")),
                        },
                        Some(d) => s.push(d),
                    }
                }
                out.push((
                    if c == '"' {
                        Tok::Str(s)
                    } else {
                        Tok::Quoted(s)
                    },
                    line,
                ));
            }
            ':' => {
                let p = if chars.peek() == Some(&':') {
                    chars.next();
                    "::"
                } else {
                    ":"
                };
                out.push((Tok::Punct(p), line));
            }
            '{' | '}' | '(' | ')' | '[' | ']' | ',' | '&' | '=' | '*' => {
                let p = match c {
                    '{' => "{",
                    '}' => "}",
                    '(' => "(",
                    ')' => ")",
                    '[' => "[",
                    ']' => "]",
                    ',' => ",",
                    '&' => "&",
                    '=' => "=",
                    _ => "*",
                };
                out.push((Tok::Punct(p), line));
            }
            c if is_word(c) => {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if !is_word(n) {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push((Tok::Word(s), line));
            }
            // Valid somewhere in the `ilasm` grammar (generics, nested types,
            // `+` in numbers and string concatenation), but not modelled.
            other @ ('<' | '>' | '!' | '+' | '/' | '|' | '^' | '~') => {
                return Err(unmodelled(line, format!("`{other}`")))
            }
            other => return Err(syntax(line, &format!("unexpected character {other:?}"))),
        }
    }
    Ok(out)
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '$' | '-')
}
