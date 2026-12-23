//! # Character sets as ranges of scalar values
//!
//! The IR wants a set as **sorted, disjoint, non-touching** inclusive ranges.
//! Union and difference are computed here on those ranges, so
//! `letter except one of "a"` becomes plain data and costs the VM nothing
//! extra.
//!
//! ```text
//!   [a-z] ∪ [0-9]  = [0-9][a-z]
//!   [a-z] − [m]    = [a-l][n-z]
//! ```

use crate::ast::NamedSet;
use crate::unicode_tables::{LETTER, LOWERCASE_LETTER, UPPERCASE_LETTER};

/// Inclusive ranges of code points.
pub type Ranges = Vec<(u32, u32)>;

/// Sort, and merge ranges that overlap or touch.
pub fn normalize(mut ranges: Ranges) -> Ranges {
    ranges.sort_unstable();
    let mut out: Ranges = Vec::with_capacity(ranges.len());
    for (low, high) in ranges {
        match out.last_mut() {
            Some(last) if low <= last.1.saturating_add(1) => last.1 = last.1.max(high),
            _ => out.push((low, high)),
        }
    }
    // The capacity was that of the unmerged input, which can be a thousand
    // times the result, and the result is stored in the IR.
    out.shrink_to_fit();
    out
}

/// `a − b`, both normalized. One forward walk over each.
pub fn difference(a: &[(u32, u32)], b: &[(u32, u32)]) -> Ranges {
    let mut out = Vec::new();
    let mut first = 0;
    for &(mut low, high) in a {
        while first < b.len() && b[first].1 < low {
            first += 1;
        }
        let mut i = first;
        let mut alive = true;
        while alive && i < b.len() && b[i].0 <= high {
            let (from, to) = b[i];
            if from > low {
                out.push((low, from - 1));
            }
            if to >= high {
                alive = false;
            } else {
                low = to + 1;
            }
            i += 1;
        }
        if alive {
            out.push((low, high));
        }
    }
    out
}

/// Every Unicode scalar value: all code points but the surrogates.
const ANY: [(u32, u32); 2] = [(0, 0xD7FF), (0xE000, 0x10_FFFF)];

/// The ranges of a named set (SAFEX20 §4.4).
pub fn named(set: NamedSet) -> Ranges {
    let c = |ch: char| ch as u32;
    let range = |a: char, b: char| (c(a), c(b));
    match set {
        NamedSet::Digit => vec![range('0', '9')],
        NamedSet::AsciiLetter => vec![range('A', 'Z'), range('a', 'z')],
        NamedSet::UppercaseAsciiLetter => vec![range('A', 'Z')],
        NamedSet::LowercaseAsciiLetter => vec![range('a', 'z')],
        NamedSet::Letter => LETTER.to_vec(),
        NamedSet::UppercaseLetter => UPPERCASE_LETTER.to_vec(),
        NamedSet::LowercaseLetter => LOWERCASE_LETTER.to_vec(),
        NamedSet::Space => vec![(0x20, 0x20)],
        NamedSet::Tab => vec![(0x09, 0x09)],
        NamedSet::Whitespace => vec![(0x09, 0x0D), (0x20, 0x20)],
        // The White_Space property.
        NamedSet::UnicodeWhitespace => vec![
            (0x09, 0x0D),
            (0x20, 0x20),
            (0x85, 0x85),
            (0xA0, 0xA0),
            (0x1680, 0x1680),
            (0x2000, 0x200A),
            (0x2028, 0x2029),
            (0x202F, 0x202F),
            (0x205F, 0x205F),
            (0x3000, 0x3000),
        ],
        NamedSet::HexDigit => vec![range('0', '9'), range('A', 'F'), range('a', 'f')],
        NamedSet::AnyCharacter => ANY.to_vec(),
        NamedSet::AnyExceptLineBreak => difference(&ANY, &[(0x0A, 0x0A), (0x0D, 0x0D)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_merges_overlapping_and_touching_ranges() {
        assert_eq!(
            normalize(vec![(5, 9), (1, 4), (20, 30), (8, 12)]),
            vec![(1, 12), (20, 30)]
        );
    }

    #[test]
    fn difference_agrees_with_membership() {
        // Every pair of range lists over a tiny universe, checked bit by bit.
        let ranges = |bits: u32| -> Ranges {
            normalize(
                (0..8)
                    .filter(|i| bits & (1 << i) != 0)
                    .map(|i| (i, i))
                    .collect(),
            )
        };
        for a in 0..256_u32 {
            for b in 0..256_u32 {
                assert_eq!(
                    difference(&ranges(a), &ranges(b)),
                    ranges(a & !b),
                    "{a} {b}"
                );
            }
        }
    }

    #[test]
    fn every_named_set_is_canonical() {
        for set in NamedSet::ALL {
            let r = named(set);
            assert_eq!(normalize(r.clone()), r, "{set:?}");
            assert!(r.iter().all(|&(a, b)| a <= b && (b < 0xD800 || a > 0xDFFF)));
        }
    }
}
