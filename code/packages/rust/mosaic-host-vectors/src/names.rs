//! # The accessible-name rule
//!
//! A name is what a person hears or reads, and what an agent is shown when it
//! chooses a target. So it must not be able to look like something else, and it
//! must have something in it to see:
//!
//! | refused                                   | why                         |
//! |-------------------------------------------|-----------------------------|
//! | controls, line and paragraph separators   | break lines, drive terminals|
//! | format characters (Unicode Cf), incl. bidi| reorder or hide text        |
//! | noncharacters                             | not text                    |
//! | only blanks, fillers, private use, marks  | nothing to see or say       |
//!
//! This mirrors the rule of the semantic-tree brick (`mosaic-semantics`),
//! which this crate does not yet depend on. **The two must converge.** This
//! one is stricter: every Cf character is refused, the zero-width joiner and
//! non-joiner included.

use crate::marks::MARK;

/// Controls, format characters, separators and noncharacters.
fn forbidden(c: u32) -> bool {
    matches!(
        c,
        0x00..=0x1F
            | 0x7F..=0x9F
            | 0xAD
            | 0x600..=0x605
            | 0x61C
            | 0x6DD
            | 0x70F
            | 0x890..=0x891
            | 0x8E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFDD0..=0xFDEF
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    ) || (c & 0xFFFE) == 0xFFFE
}

/// Characters that show or say nothing, though they are not forbidden:
/// white space, other default-ignorables, blank glyphs and private use.
fn invisible(c: u32) -> bool {
    matches!(
        c,
        0x20 | 0xA0
            | 0x34F
            | 0x115F..=0x1160
            | 0x1680
            | 0x17B4..=0x17B5
            | 0x180B..=0x180D
            | 0x180F
            | 0x2000..=0x200A
            | 0x202F
            | 0x205F
            | 0x2065
            | 0x2800
            | 0x3000
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFFA0
            | 0xFFF0..=0xFFF8
            | 0xE000..=0xF8FF
            | 0x16FE4
            | 0x1D159
            | 0xE0000..=0xE0FFF
            | 0xF0000..=0x10FFFF
    )
}

/// A combining mark. It decorates a letter and is nothing on its own.
fn mark(c: u32) -> bool {
    MARK.binary_search_by(|&(first, last)| {
        if last < c {
            std::cmp::Ordering::Less
        } else if first > c {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

/// Whether `text` may be an accessible name.
pub(crate) fn accessible_name(text: &str) -> bool {
    let codes = || text.chars().map(u32::from);
    !codes().any(forbidden) && codes().any(|c| !invisible(c) && !mark(c))
}
