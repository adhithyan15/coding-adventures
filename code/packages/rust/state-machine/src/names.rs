//! The one grammar for names that become code.
//!
//! A `control/v1` definition is a file somebody else may have written, and its
//! names are pasted into generated Rust (as enum variants and string
//! literals), into the shared vector file and into diagrams. So a name is
//! either plain enough to be harmless in all of them, or the definition is
//! refused. Nothing is escaped or rewritten into shape.
//!
//! ```text
//! name = letter { letter | digit | "_" | "-" }     at most 128 bytes
//! letter = "A".."Z" | "a".."z"      digit = "0".."9"
//! ```
//!
//! Only ASCII: a Cyrillic "a" looks like a Latin one and is refused. The
//! TypeScript package (`table.ts`) accepts exactly the same language.

/// The longest name, in bytes.
pub const MAX_IDENTIFIER_BYTES: usize = 128;

/// Whether `name` matches the grammar above.
pub fn is_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_IDENTIFIER_BYTES
        && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
