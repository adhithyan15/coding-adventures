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

/// Whether removing what stood between `previous` and `next` would form a new
/// grapheme, flag, syllable or conjunct. (A mark, variation selector or joiner
/// as `next` is checked separately, as `Reattach`.) `after_virama` says that
/// the text ends in a virama, or one followed only by marks and joiners.
///
/// | What would form | `previous`, `next` |
/// |---|---|
/// | a flag | two regional indicators |
/// | a skin-toned emoji | anything, an emoji modifier |
/// | one grapheme | anything, a halfwidth sound mark or Thai/Lao SARA AM |
/// | a joined emoji | ZWJ, anything not ASCII |
/// | one grapheme | a prepending sign, anything |
/// | a conjunct | after a virama, anything not ASCII |
/// | a Korean syllable | conjoining jamo and syllables, as UAX 29 GB6 to GB8 |
/// | a Kirat Rai vowel | two of its vowel signs |
///
/// White space on either side keeps them apart. Plain letters, of any script,
/// are not in the table: they join, as `a` and `b` do.
pub(crate) fn could_combine(previous: char, next: char, after_virama: bool) -> bool {
    if previous.is_whitespace() || next.is_whitespace() {
        return false;
    }
    (is_flag_letter(previous) && is_flag_letter(next))
        || matches!(
            next,
            '\u{1f3fb}'..='\u{1f3ff}' | '\u{ff9e}' | '\u{ff9f}' | '\u{e33}' | '\u{eb3}'
        )
        || (previous == '\u{200d}' && !next.is_ascii())
        || is_prepend(previous)
        || (after_virama && !next.is_ascii())
        || hangul_joins(previous, next)
}

/// The Korean syllable rules: a leading consonant takes anything, a vowel or a
/// syllable takes a vowel or a trailing consonant. (Slightly stricter than
/// UAX 29, which does not let a trailing consonant take a vowel.)
///
/// The Kirat Rai vowel signs U+16D63 to U+16D6A break like Korean vowels
/// (`Grapheme_Cluster_Break=V`), so they are counted with them. That range is
/// hand-written from Unicode 16.0's `GraphemeBreakProperty`. **No test guards
/// it against drift:** the repository has no grapheme-break table yet.
fn hangul_joins(previous: char, next: char) -> bool {
    let leading = |c| matches!(c, '\u{1100}'..='\u{115f}' | '\u{a960}'..='\u{a97f}');
    let syllable = |c| matches!(c, '\u{ac00}'..='\u{d7a3}');
    let after_vowel = |c| {
        matches!(
            c,
            '\u{1160}'..='\u{11ff}' | '\u{d7b0}'..='\u{d7ff}' | '\u{16d63}'..='\u{16d6a}'
        )
    };
    (leading(previous) && (leading(next) || after_vowel(next) || syllable(next)))
        || ((after_vowel(previous) || syllable(previous)) && after_vowel(next))
}

/// `Grapheme_Cluster_Break=Prepend`: these attach to what **follows** them.
///
/// Hand-written from Unicode 16.0's `GraphemeBreakProperty`. **No test guards
/// this list against drift:** the repository has no grapheme-break table yet.
fn is_prepend(c: char) -> bool {
    matches!(
        u32::from(c),
        0x600..=0x605
            | 0x6DD
            | 0x70F
            | 0x890
            | 0x891
            | 0x8E2
            | 0xD4E
            | 0x110BD
            | 0x110CD
            | 0x111C2
            | 0x111C3
            | 0x113D1
            | 0x1193F
            | 0x11941
            | 0x11A3A
            | 0x11A84..=0x11A89
            | 0x11D46
            | 0x11F02
    )
}

/// Every character of canonical combining class 9 (virama, killer, conjoiner)
/// in Unicode 17.0, as the repository's `unicode-normalize` crate has it. The
/// list is a copy, so that the library needs no table; the test
/// `the_virama_list_agrees_with_unicode_normalize` fails if the two disagree
/// about any scalar value.
pub(crate) fn is_virama(c: char) -> bool {
    matches!(
        u32::from(c),
        0x94D
            | 0x9CD
            | 0xA4D
            | 0xACD
            | 0xB4D
            | 0xBCD
            | 0xC4D
            | 0xCCD
            | 0xD3B..=0xD3C
            | 0xD4D
            | 0xDCA
            | 0xE3A
            | 0xEBA
            | 0xF84
            | 0x1039..=0x103A
            | 0x1714..=0x1715
            | 0x1734
            | 0x17D2
            | 0x1A60
            | 0x1B44
            | 0x1BAA..=0x1BAB
            | 0x1BF2..=0x1BF3
            | 0x2D7F
            | 0xA806
            | 0xA82C
            | 0xA8C4
            | 0xA953
            | 0xA9C0
            | 0xAAF6
            | 0xABED
            | 0x10A3F
            | 0x11046
            | 0x11070
            | 0x1107F
            | 0x110B9
            | 0x11133..=0x11134
            | 0x111C0
            | 0x11235
            | 0x112EA
            | 0x1134D
            | 0x113CE..=0x113D0
            | 0x11442
            | 0x114C2
            | 0x115BF
            | 0x1163F
            | 0x116B6
            | 0x1172B
            | 0x11839
            | 0x1193D..=0x1193E
            | 0x119E0
            | 0x11A34
            | 0x11A47
            | 0x11A99
            | 0x11C3F
            | 0x11D44..=0x11D45
            | 0x11D97
            | 0x11F41..=0x11F42
            | 0x1612F
    )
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

#[cfg(test)]
mod tests {
    use super::is_virama;

    /// `is_virama` is a copy of combining class 9. Every scalar value is
    /// compared, so a missing entry and an extra one both fail.
    #[test]
    fn the_virama_list_agrees_with_unicode_normalize() {
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            assert_eq!(
                is_virama(c),
                unicode_normalize::char::canonical_combining_class(c) == 9,
                "U+{:04X}",
                u32::from(c)
            );
        }
    }
}
