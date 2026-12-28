//! Why text was not taken in. Every variant holds numbers and closed
//! vocabularies only, so an error can be logged without logging what was typed
//! (CWE-209, CWE-532), and its size does not depend on the input.

use std::fmt;

/// The kind of character that was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// NUL or another C0 or C1 control that is not a line break or a tab.
    Control,
    /// A bidirectional embedding, override, isolate or the Arabic letter mark.
    BidiControl,
    /// Another character that draws nothing.
    InvisibleFormat,
    /// A code point Unicode says is never a character.
    Noncharacter,
    /// A private-use character.
    PrivateUse,
    /// A removed invisible character was holding a mark or joiner apart from a
    /// new neighbour.
    Reattach,
    /// A removed invisible character was holding two characters apart that
    /// could combine.
    Fusion,
}

impl Category {
    fn describe(self) -> &'static str {
        match self {
            Category::Control => "a control character",
            Category::BidiControl => "a bidirectional control",
            Category::InvisibleFormat => "an invisible format character",
            Category::Noncharacter => "a noncharacter",
            Category::PrivateUse => "a private-use character",
            Category::Reattach => "a mark that would move to another character",
            Category::Fusion => "characters that would join",
        }
    }
}

/// What a cap counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Bytes of UTF-8.
    Bytes,
    /// Unicode scalar values (`char`).
    Chars,
}

/// Why text was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IngestError {
    /// The raw input is over `max_input_bytes`. Nothing was read.
    InputTooLong {
        /// The cap, in bytes.
        limit: usize,
    },
    /// The text is over an output cap, and truncation was not asked for.
    TooLong {
        /// Which cap.
        unit: Unit,
        /// Its value.
        limit: usize,
    },
    /// The bytes are not UTF-8, and replacement was not asked for.
    NotUtf8 {
        /// Offset into the **input** of the first bad byte.
        at: usize,
    },
    /// A character that may not enter.
    Forbidden {
        /// What kind.
        category: Category,
        /// Byte offset into the **cleaned** text, which is not the input.
        at: usize,
    },
    /// The memory for the text was not granted.
    OutOfMemory,
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            IngestError::InputTooLong { limit } => {
                write!(f, "input is longer than {limit} bytes")
            }
            IngestError::TooLong { unit, limit } => {
                let unit = match unit {
                    Unit::Bytes => "bytes",
                    Unit::Chars => "characters",
                };
                write!(f, "text is longer than {limit} {unit}")
            }
            IngestError::NotUtf8 { at } => write!(f, "input is not UTF-8 at byte {at}"),
            IngestError::Forbidden { category, at } => {
                write!(f, "text holds {} at byte {at}", category.describe())
            }
            IngestError::OutOfMemory => f.write_str("no memory for the text"),
        }
    }
}

impl std::error::Error for IngestError {}
