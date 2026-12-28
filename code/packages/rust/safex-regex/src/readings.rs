//! # One spelling, several engines
//!
//! The backtracking verdict for the Rust dialect is about the pattern **moved
//! to another engine**, and the engines do not read a class the same way:
//!
//! ```text
//!              Rust `regex`      PCRE2, UTF          PCRE2, UTF+UCP / Perl
//! \w           Unicode word      [0-9A-Za-z_]        letters, numbers, marks, ...
//! \d           Unicode Nd        [0-9]               Unicode Nd
//! \s           White_Space       [\t-\r ]            White_Space, U+180E
//! [[:alpha:]]  [A-Za-z]          [A-Za-z]            any letter
//! \v           U+000B            any vertical space  any vertical space
//! ```
//!
//! `^(?:\w|é)*$` has one reading of `é` under PCRE2 without UCP and two under
//! Rust's meaning; `^(?:\W|é)*$` is the other way round. Analysing one meaning
//! would call a pattern clean that is exponential under another.
//!
//! So the ambiguity analysis (and nothing else: matching keeps the dialect's
//! exact sets) reads each such class as a set that **contains every reading**.
//! A larger set can only add ways to read a text, never remove one, so the
//! error is a false warning, never a false silence.
//!
//! ## Bounds, not a list of engines
//!
//! For each shorthand two sets bound every reading `T`: `lowest` ⊆ `T` ⊆
//! `highest`. A complement turns the bounds round, so for a whole class
//!
//! ```text
//! most(S | neg(T))     = S ∪ ¬lowest(T)            (\W: all but ASCII word)
//! least(S | neg(T))    = S ∪ ¬highest(T)
//! most([^ ... ])       = ¬ least( ... )
//! ```
//!
//! which covers any engine, and any Unicode version, between the two bounds.
//! POSIX classes use "the ASCII set, and anything at all above ASCII" as their
//! upper bound: the engines disagree widely there, and the classes are rare.

use crate::ranges::{self, Ranges};
use crate::unicode_tables as unicode;

pub(crate) const ASCII_DIGIT: &[(u32, u32)] = &[(0x30, 0x39)];
pub(crate) const ASCII_WORD: &[(u32, u32)] =
    &[(0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A)];
pub(crate) const ASCII_SPACE: &[(u32, u32)] = &[(0x09, 0x0D), (0x20, 0x20)];
/// PCRE2's and Perl's `\v`. Rust's `\v` is U+000B alone.
const VERTICAL_SPACE: &[(u32, u32)] = &[(0x0A, 0x0D), (0x85, 0x85), (0x2028, 0x2029)];
/// PCRE2's UCP `\s` also takes U+180E, which left `White_Space` in 6.3.
const MONGOLIAN_VOWEL_SEPARATOR: (u32, u32) = (0x180E, 0x180E);
const NOT_ASCII: (u32, u32) = (0x80, 0x10_FFFF);

/// Which shorthand a set was written as, which decides its other readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Family {
    /// Every engine reads it the same (`\p{..}`, `[[:ascii:]]`).
    Exact,
    /// `\d`.
    Digit,
    /// `\w`.
    Word,
    /// `\s`.
    Space,
    /// `[[:name:]]`, other than `ascii`.
    Posix,
}

/// A shorthand as written: its family, the dialect's own set, and whether it
/// is complemented.
pub(crate) type Shorthand = (Family, &'static [(u32, u32)], bool);

fn lowest(family: Family, own: &[(u32, u32)]) -> Ranges {
    match family {
        Family::Digit => ASCII_DIGIT,
        Family::Word => ASCII_WORD,
        Family::Space => ASCII_SPACE,
        Family::Exact | Family::Posix => own,
    }
    .to_vec()
}

fn highest(family: Family, own: &[(u32, u32)]) -> Ranges {
    let mut set = match family {
        Family::Exact => return own.to_vec(),
        Family::Digit => unicode::DECIMAL_NUMBER.to_vec(),
        Family::Word => [unicode::WORD, unicode::NUMBER].concat(),
        Family::Space => {
            let mut set = unicode::WHITE_SPACE.to_vec();
            set.push(MONGOLIAN_VOWEL_SEPARATOR);
            set
        }
        Family::Posix => {
            let mut set = own.to_vec();
            set.push(NOT_ASCII);
            set
        }
    };
    set.extend_from_slice(own);
    ranges::canonical(set)
}

/// What a class holds besides its shorthands, and the flags it is under.
pub(crate) struct Written<'a> {
    /// The characters and ranges written, before case folding.
    pub(crate) characters: &'a [(u32, u32)],
    /// `\v` is among them.
    pub(crate) vertical: bool,
    pub(crate) ignore_case: bool,
    /// Rust's `u` flag.
    pub(crate) unicode: bool,
}

/// The most any engine could read with `[...]` (or one shorthand) spelled so,
/// given `own`, what the dialect reads.
pub(crate) fn widest(
    written: &Written<'_>,
    shorthands: &[Shorthand],
    negated: bool,
    own: &[(u32, u32)],
) -> Ranges {
    let mut most = written.characters.to_vec();
    let mut least = written.characters.to_vec();
    if written.ignore_case {
        // The other engines fold by Unicode's rules whatever `u` says here.
        most = ranges::fold_ascii(most, true);
        least = ranges::fold_ascii(least, written.unicode);
        if !written.unicode && most.iter().any(|&(_, high)| high > 0x7F) {
            most.extend_from_slice(unicode::CASED_NON_ASCII);
        }
    }
    if written.vertical {
        most.extend_from_slice(VERTICAL_SPACE);
    }
    for &(family, set, complemented) in shorthands {
        // The upper bound is folded, the lower one is not: escapes such as
        // `\W` are not folded by PCRE2.
        let mut high = highest(family, set);
        if written.ignore_case {
            high = ranges::fold_ascii(high, true);
        }
        let low = lowest(family, set);
        if complemented {
            most.extend(ranges::negate(&low));
            least.extend(ranges::negate(&high));
        } else {
            most.extend(high);
            least.extend(low);
        }
    }
    let mut set = if negated {
        ranges::negate(&ranges::canonical(least))
    } else {
        most
    };
    set.extend_from_slice(own);
    ranges::canonical(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_table_is_the_regex_crate_s() {
        let number = regex::Regex::new(r"\p{N}").unwrap();
        let mut buffer = [0; 4];
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            let v = u32::from(c);
            let mine = unicode::NUMBER
                .iter()
                .any(|&(low, high)| (low..=high).contains(&v));
            assert_eq!(
                mine,
                number.is_match(c.encode_utf8(&mut buffer)),
                "U+{v:04X}"
            );
        }
    }

    #[test]
    fn every_bound_contains_the_dialect_s_own_set() {
        for (family, own) in [
            (Family::Digit, unicode::DECIMAL_NUMBER),
            (Family::Word, unicode::WORD),
            (Family::Space, unicode::WHITE_SPACE),
            (Family::Posix, ASCII_WORD),
        ] {
            let high = highest(family, own);
            let low = lowest(family, own);
            for set in [own, &low] {
                let mut joined = high.clone();
                joined.extend_from_slice(set);
                assert_eq!(ranges::canonical(joined), high, "{family:?}");
            }
        }
    }
}
