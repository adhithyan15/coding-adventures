//! # What happens to each character
//!
//! Text from outside is mostly ordinary. The trouble is the small set of
//! characters that do something without being seen: end a line in a log,
//! reverse the order a sentence is read in, or hide a second message inside the
//! first. Every scalar value gets exactly one of the verdicts below.
//!
//! | Characters | Verdict | Why |
//! |---|---|---|
//! | LF, CR, VT, FF, NEL, U+2028, U+2029 | line break | kept as `\n` in a block, otherwise a space |
//! | TAB | tab | kept in a block, otherwise a space |
//! | U+200B zero-width space | space | it *separates words*; removing it would fuse them |
//! | U+00AD soft hyphen, U+180E | removed | breaks or shapes *inside* one word |
//! | U+200E, U+200F (LRM, RLM) | removed | direction hints |
//! | U+E0000 to U+E007F tags | removed | invisible; can carry a hidden message |
//! | NUL, other C0, DEL, C1 | refused, `Control` | forges log and terminal lines |
//! | U+061C, U+202A to U+202E, U+2066 to U+2069 | refused, `BidiControl` | reorders what a person reads |
//! | other invisible format characters | refused, `InvisibleFormat` | carries or hides text no one sees |
//! | U+FDD0 to U+FDEF, U+xxFFFE, U+xxFFFF | refused, `Noncharacter` | never valid text |
//! | private use | refused, `PrivateUse` | means whatever one font says |
//! | everything else | kept | |
//!
//! **Kept although invisible:** ZWNJ and ZWJ (words and emoji are spelt with
//! them), variation selectors, and the blank letters (Hangul fillers, blank
//! braille). A name is held to a stricter rule by `mosaic-semantics`; a value
//! a person typed is not.
//!
//! **Kept although "format" characters:** the Arabic number signs, the Syriac
//! and Kaithi signs. They draw something.

use crate::Category;

/// The verdict for one character, before the shape of the text is applied.
#[derive(Clone, Copy)]
pub(crate) enum Verdict {
    Keep,
    Break,
    Tab,
    Space,
    Remove,
    Refuse(Category),
}

/// The table above. Arms are tried in order, so a specific range comes before
/// the wider one that contains it.
pub(crate) fn verdict(c: char) -> Verdict {
    match u32::from(c) {
        0x0A..=0x0D | 0x85 | 0x2028 | 0x2029 => Verdict::Break,
        0x09 => Verdict::Tab,
        0x00..=0x1F | 0x7F..=0x9F => Verdict::Refuse(Category::Control),
        0x200B => Verdict::Space,
        0xAD | 0x180E | 0x200E | 0x200F | 0xE0000..=0xE007F => Verdict::Remove,
        0x61C | 0x202A..=0x202E | 0x2066..=0x2069 => Verdict::Refuse(Category::BidiControl),
        0x34F
        | 0x17B4
        | 0x17B5
        | 0x2060..=0x2065
        | 0x206A..=0x206F
        | 0xFEFF
        | 0xFFF0..=0xFFFC
        | 0x13430..=0x1343F
        | 0x16FE4
        | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A
        | 0xE0080..=0xE00FF
        | 0xE01F0..=0xE0FFF => Verdict::Refuse(Category::InvisibleFormat),
        0xFDD0..=0xFDEF => Verdict::Refuse(Category::Noncharacter),
        n if n & 0xFFFE == 0xFFFE => Verdict::Refuse(Category::Noncharacter),
        0xE000..=0xF8FF | 0xF0000..=0x10FFFF => Verdict::Refuse(Category::PrivateUse),
        _ => Verdict::Keep,
    }
}

/// Whether two characters on either side of a removed one could combine into
/// something else: two flag letters into a flag, a thumb and a skin tone, the
/// parts of a Korean syllable, a consonant after a virama.
///
/// Listing every such pair needs Unicode tables this crate does not carry, so
/// the rule is stricter than it has to be: ASCII never combines with a
/// neighbour (marks are checked separately), and white space keeps two
/// characters apart. Anything else is assumed able to combine.
pub(crate) fn could_combine(c: char) -> bool {
    !c.is_ascii() && !c.is_whitespace()
}

/// Whether cutting the text between `previous` and `next` would split what a
/// reader sees as one character. `flags` is the number of regional indicators
/// (flag letters) that end the text so far; a flag is two of them.
///
/// This is an approximation of Unicode's grapheme rules (UAX 29) without their
/// tables. It covers marks, selectors, joiners, emoji modifiers, flags and
/// Hangul jamo; it does not cover every Indic conjunct.
pub(crate) fn glued(previous: Option<char>, next: char, flags: usize) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    mosaic_semantics::attaches_to_previous(next)
        || previous == '\u{200d}'
        || matches!(next, '\u{1f3fb}'..='\u{1f3ff}' | '\u{1160}'..='\u{11ff}' | '\u{d7b0}'..='\u{d7ff}')
        || (is_flag_letter(next) && flags % 2 == 1)
        || (matches!(previous, '\u{1100}'..='\u{115f}' | '\u{a960}'..='\u{a97f}')
            && matches!(next, '\u{1100}'..='\u{115f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7a3}'))
}

pub(crate) fn is_flag_letter(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}
