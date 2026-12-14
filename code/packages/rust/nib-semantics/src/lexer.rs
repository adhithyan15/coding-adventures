//! A hand-written lexer for Nib (NIB00 section N15).
//!
//! This crate does not use `nib-lexer`.  That lexer is driven by a grammar file
//! and, per the audit in NIB00's "Implementation status" (S10), panics on
//! several inputs the spec says must be `nib.E26-syntax`.  An oracle must never
//! panic, and must follow N15 byte for byte, so the lexer is written here by
//! hand, over `&str`, with no `unwrap` on input-dependent paths.
//!
//! ## What the lexer guarantees
//!
//! * Source is valid UTF-8 (the caller checks that first).
//! * Outside a comment every byte is ASCII.  Anything else is `E26`.
//! * Inside a `//` comment non-ASCII text is fine, except: the byte-order mark
//!   U+FEFF and the bidirectional format characters U+200E, U+200F,
//!   U+202A..U+202E, U+2066..U+2069 (the "Trojan Source" class, refused
//!   *everywhere*); every C0 control except tab (so a CR not followed by LF is
//!   refused), DEL, and the line breaks U+0085, U+2028, U+2029.  A line ends
//!   only at LF, optionally preceded by CR (NIB00 0.2.3).
//! * `*`, `/` and `%` are real tokens, so the E25 scan can see them.
//! * `+%` and `+?` are single tokens; `..` is a token; a lone `.` is stray.
//!
//! The lexer reports lexical errors as `E26`, or `E27` for an over-long name.

use crate::limits::MAX_IDENTIFIER_LEN;
use crate::refusal::{Refusal, RefusalId};

/// Token kinds.  Literals carry their value in [`Token::val`]; names are
/// recovered from the source text through the token's byte range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tk {
    Num,
    Name,
    // Keywords (N15): `nib.tokens` plus u4 u8 bcd bool break continue.
    Fn,
    Let,
    Static,
    Const,
    Return,
    For,
    While,
    In,
    If,
    Else,
    True,
    False,
    TyU4,
    TyU8,
    TyBcd,
    TyBool,
    Break,
    Continue,
    // Punctuation.
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Assign,
    Arrow,
    Plus,
    Minus,
    PlusWrap,
    PlusSat,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Bang,
    Lt,
    Gt,
    Le,
    Ge,
    EqEq,
    Ne,
    Shl,
    Shr,
    AndAnd,
    OrOr,
    DotDot,
}

/// One token: its kind, byte range in the source and (for numbers) its value.
///
/// Numeric values saturate at `u64::MAX`.  Any value of 256 or more is out of
/// range for every Nib type, so the exact value above that never matters; this
/// is what makes a 10,000-digit literal an `E01` and not a panic or overflow.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: Tk,
    pub start: u32,
    pub end: u32,
    pub val: u64,
}

/// True for the characters refused everywhere in the source (N15).
fn is_forbidden_format_char(c: char) -> bool {
    matches!(c,
        '\u{FEFF}'
        | '\u{200E}' | '\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2066}'..='\u{2069}')
}

/// Inside a `//` comment (N15, 0.2.3): every C0 control except tab (this
/// includes a CR not followed by LF), DEL, the other Unicode line breaks
/// U+0085, U+2028 and U+2029, plus the format characters refused everywhere.
fn is_forbidden_in_comment(c: char) -> bool {
    is_forbidden_format_char(c)
        || (c < ' ' && c != '\t')
        || matches!(c, '\u{7F}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn keyword(text: &str) -> Tk {
    match text {
        "fn" => Tk::Fn,
        "let" => Tk::Let,
        "static" => Tk::Static,
        "const" => Tk::Const,
        "return" => Tk::Return,
        "for" => Tk::For,
        "while" => Tk::While,
        "in" => Tk::In,
        "if" => Tk::If,
        "else" => Tk::Else,
        "true" => Tk::True,
        "false" => Tk::False,
        "u4" => Tk::TyU4,
        "u8" => Tk::TyU8,
        "bcd" => Tk::TyBcd,
        "bool" => Tk::TyBool,
        "break" => Tk::Break,
        "continue" => Tk::Continue,
        _ => Tk::Name,
    }
}

fn hex_value(b: u8) -> Option<u64> {
    match b {
        b'0'..=b'9' => Some(u64::from(b - b'0')),
        b'a'..=b'f' => Some(u64::from(b - b'a') + 10),
        b'A'..=b'F' => Some(u64::from(b - b'A') + 10),
        _ => None,
    }
}

/// Turn source text into tokens, or the first lexical refusal.
///
/// The whole source is lexed before anything else looks at it, because N13
/// says a lexical error beats E25 (`return 2 * $;` is E26, not E25).
pub(crate) fn lex(src: &str) -> Result<Vec<Token>, Refusal> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut toks: Vec<Token> = Vec::new();
    let mut i = 0usize;

    // A small helper closure would borrow `toks`; a macro-free function is
    // clearer: push with the range [s, e).
    fn push(toks: &mut Vec<Token>, kind: Tk, s: usize, e: usize, val: u64) {
        // Source size is capped far below u32::MAX by `limits`, so the casts
        // cannot truncate.
        toks.push(Token {
            kind,
            start: s as u32,
            end: e as u32,
            val,
        });
    }

    while i < n {
        let b = bytes[i];
        match b {
            // Whitespace (N15): space, tab, CR, LF only.
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,

            // `//` always starts a comment (N15) and runs to the end of the line.
            b'/' if i + 1 < n && bytes[i + 1] == b'/' => {
                let end = bytes[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(n, |p| i + p);
                // `end` is at a '\n' or the end, both char boundaries, and `i`
                // is at an ASCII '/', so this slice is valid UTF-8.
                //
                // A line ends only at LF, optionally preceded by CR (N15), so a
                // CR that is the last character before the LF belongs to the
                // line break and is not examined.
                let mut text = &src[i..end];
                if end < n && text.ends_with('\r') {
                    text = &text[..text.len() - 1];
                }
                for c in text.chars() {
                    if is_forbidden_in_comment(c) {
                        return Err(Refusal::new(
                            RefusalId::E26Syntax,
                            format!("forbidden character U+{:04X} in a comment", c as u32),
                            i,
                        ));
                    }
                }
                i = end;
            }

            // Numbers.  Hex first (first match wins in nib.tokens): lowercase
            // `0x` then at least one hex digit.  `0X1F` and `0x` alone are not
            // hex; they lex as INT then NAME and fail in the parser.
            b'0'..=b'9' => {
                let s = i;
                let is_hex = b == b'0'
                    && i + 2 < n
                    && bytes[i + 1] == b'x'
                    && hex_value(bytes[i + 2]).is_some();
                let mut val: u64 = 0;
                if is_hex {
                    i += 2;
                    while i < n {
                        let Some(d) = hex_value(bytes[i]) else { break };
                        val = val.saturating_mul(16).saturating_add(d);
                        i += 1;
                    }
                } else {
                    while i < n && bytes[i].is_ascii_digit() {
                        val = val
                            .saturating_mul(10)
                            .saturating_add(u64::from(bytes[i] - b'0'));
                        i += 1;
                    }
                }
                push(&mut toks, Tk::Num, s, i, val);
            }

            // Names and keywords: [a-zA-Z_][a-zA-Z0-9_]*
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let s = i;
                while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if i - s > MAX_IDENTIFIER_LEN {
                    return Err(Refusal::new(
                        RefusalId::E27Limit,
                        format!("identifier longer than {MAX_IDENTIFIER_LEN} characters"),
                        s,
                    ));
                }
                push(&mut toks, keyword(&src[s..i]), s, i, 0);
            }

            // Punctuation.  Multi-character tokens are tried before their
            // one-character prefixes (the first-match-wins order of N15).
            _ => {
                let two = if i + 1 < n { bytes[i + 1] } else { 0 };
                let (kind, len) = match (b, two) {
                    (b'-', b'>') => (Tk::Arrow, 2),
                    (b'+', b'%') => (Tk::PlusWrap, 2),
                    (b'+', b'?') => (Tk::PlusSat, 2),
                    (b'=', b'=') => (Tk::EqEq, 2),
                    (b'!', b'=') => (Tk::Ne, 2),
                    (b'<', b'=') => (Tk::Le, 2),
                    (b'>', b'=') => (Tk::Ge, 2),
                    (b'<', b'<') => (Tk::Shl, 2),
                    (b'>', b'>') => (Tk::Shr, 2),
                    (b'&', b'&') => (Tk::AndAnd, 2),
                    (b'|', b'|') => (Tk::OrOr, 2),
                    (b'.', b'.') => (Tk::DotDot, 2),
                    (b'(', _) => (Tk::LParen, 1),
                    (b')', _) => (Tk::RParen, 1),
                    (b'{', _) => (Tk::LBrace, 1),
                    (b'}', _) => (Tk::RBrace, 1),
                    (b',', _) => (Tk::Comma, 1),
                    (b';', _) => (Tk::Semi, 1),
                    (b':', _) => (Tk::Colon, 1),
                    (b'=', _) => (Tk::Assign, 1),
                    (b'+', _) => (Tk::Plus, 1),
                    (b'-', _) => (Tk::Minus, 1),
                    (b'*', _) => (Tk::Star, 1),
                    (b'/', _) => (Tk::Slash, 1),
                    (b'%', _) => (Tk::Percent, 1),
                    (b'&', _) => (Tk::Amp, 1),
                    (b'|', _) => (Tk::Pipe, 1),
                    (b'^', _) => (Tk::Caret, 1),
                    (b'~', _) => (Tk::Tilde, 1),
                    (b'!', _) => (Tk::Bang, 1),
                    (b'<', _) => (Tk::Lt, 1),
                    (b'>', _) => (Tk::Gt, 1),
                    _ => {
                        // A stray character: NUL, other control bytes, `$ # @ "`,
                        // brackets, a lone `.`, or any non-ASCII byte.
                        let what = if b >= 0x80 {
                            "non-ASCII character outside a comment".to_string()
                        } else {
                            format!("stray character {:?}", b as char)
                        };
                        return Err(Refusal::new(RefusalId::E26Syntax, what, i));
                    }
                };
                push(&mut toks, kind, i, i + len, 0);
                i += len;
            }
        }
    }
    Ok(toks)
}
