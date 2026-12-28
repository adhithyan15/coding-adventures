//! Writing response lines.
//!
//! A response is `ok <verb> key=value ...` or `err <verb> kind=.. message=..`.
//! Values never contain spaces or line breaks: anything that came from
//! outside (board names, error text, a word the client sent) goes through
//! [`percent_encode`], so no input can forge a second response line.

use std::fmt::Write;

/// Longest piece of client or board text quoted back in a message.
const MAX_QUOTED: usize = 160;

/// Encode every byte outside `A-Z a-z 0-9 - . _ ~` as `%XX`.
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Cut text to a bounded length on a character boundary before quoting it.
pub fn clip(text: &str) -> &str {
    match text.char_indices().nth(MAX_QUOTED) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// A refused request: which verb, what kind of problem, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub verb: &'static str,
    pub kind: &'static str,
    /// Extra `key=value` pairs, such as a board error `code`.
    pub fields: Vec<(&'static str, String)>,
    pub message: String,
}

impl Failure {
    pub fn new(verb: &'static str, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            verb,
            kind,
            fields: Vec::new(),
            message: message.into(),
        }
    }

    /// The `err` line, without its newline.
    pub fn render(&self, extra: &[(&'static str, String)]) -> String {
        let mut line = format!("err {} kind={}", self.verb, self.kind);
        push_fields(&mut line, &self.fields);
        push_fields(&mut line, extra);
        line.push_str(" message=");
        line.push_str(&percent_encode(clip(&self.message)));
        line
    }
}

/// Append ` key=value` pairs. Values must already be free of spaces.
pub fn push_fields(line: &mut String, fields: &[(&'static str, String)]) {
    for (key, value) in fields {
        let _ = write!(line, " {key}={value}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_removes_every_separator_and_control_byte() {
        assert_eq!(percent_encode("aZ9-._~"), "aZ9-._~");
        assert_eq!(
            percent_encode("a b\n=,;:%\u{e9}"),
            "a%20b%0A%3D%2C%3B%3A%25%C3%A9"
        );
    }

    #[test]
    fn a_hostile_message_stays_on_one_bounded_line() {
        let failure = Failure::new("ping", "board", "x\nok ping ".repeat(1000));
        let line = failure.render(&[("events", "sleep:1".to_owned())]);
        assert!(line.starts_with("err ping kind=board events=sleep:1 message="));
        assert!(!line.contains('\n'));
        assert!(line.len() < 600);
        assert_eq!(clip("\u{e9}".repeat(200).as_str()).chars().count(), 160);
    }
}
