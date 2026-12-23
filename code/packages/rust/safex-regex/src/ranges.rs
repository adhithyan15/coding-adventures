//! # Sets of Unicode scalar values
//!
//! A class is a list of inclusive ranges of code points. The engine wants them
//! **canonical**: sorted, apart, and never covering a surrogate (U+D800 to
//! U+DFFF), because no Rust string holds one.
//!
//! ```text
//! [a-cb-z0-9]  ->  0x30-0x39, 0x61-0x7A
//! negate       ->  0x00-0x2F, 0x3A-0x60, 0x7B-0xD7FF, 0xE000-0x10FFFF
//! ```

use crate::unicode_tables::CASED_NON_ASCII;

/// Inclusive code point ranges.
pub(crate) type Ranges = Vec<(u32, u32)>;

const SURROGATES: (u32, u32) = (0xD800, 0xDFFF);
const LAST: u32 = 0x10_FFFF;

/// Sort, merge, and cut the surrogates out.
pub(crate) fn canonical(mut ranges: Ranges) -> Ranges {
    ranges.sort_unstable();
    let mut merged: Ranges = Vec::with_capacity(ranges.len());
    for (low, high) in ranges {
        match merged.last_mut() {
            Some(last) if low <= last.1.saturating_add(1) => last.1 = last.1.max(high),
            _ => merged.push((low, high)),
        }
    }
    let mut out = Vec::with_capacity(merged.len() + 1);
    for (low, high) in merged {
        if high < SURROGATES.0 || low > SURROGATES.1 {
            out.push((low, high));
            continue;
        }
        if low < SURROGATES.0 {
            out.push((low, SURROGATES.0 - 1));
        }
        if high > SURROGATES.1 {
            out.push((SURROGATES.1 + 1, high));
        }
    }
    out
}

/// Every scalar not in `ranges`, which must be canonical.
pub(crate) fn negate(ranges: &[(u32, u32)]) -> Ranges {
    let mut gaps = Vec::with_capacity(ranges.len() + 2);
    let mut next = 0_u32;
    for &(low, high) in ranges {
        if low > next {
            gaps.push((next, low - 1));
        }
        next = high.saturating_add(1);
    }
    if next <= LAST {
        gaps.push((next, LAST));
    }
    // Gaps may cover the surrogate hole again.
    canonical(gaps)
}

/// Do two canonical sets share a scalar? A merge walk.
pub(crate) fn overlaps(a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].1 < b[j].0 {
            i += 1;
        } else if b[j].1 < a[i].0 {
            j += 1;
        } else {
            return true;
        }
    }
    false
}

/// The scalars in both canonical sets.
pub(crate) fn intersect(a: &[(u32, u32)], b: &[(u32, u32)]) -> Ranges {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        let (low, high) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));
        if low <= high {
            out.push((low, high));
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Does the set hold a non-ASCII character that has another case?
pub(crate) fn has_cased_non_ascii(ranges: &[(u32, u32)]) -> bool {
    overlaps(&canonical(ranges.to_vec()), CASED_NON_ASCII)
}

/// Does `c` have another case outside ASCII rules?
pub(crate) fn is_cased_non_ascii(c: char) -> bool {
    let c = u32::from(c);
    CASED_NON_ASCII
        .binary_search_by(|&(low, high)| {
            if high < c {
                std::cmp::Ordering::Less
            } else if low > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Add the other case of every ASCII letter in the set.
///
/// Under Unicode simple case folding two ASCII letters have a third, non-ASCII
/// variant: `k` also matches U+212A KELVIN SIGN, and `s` matches U+017F LONG S.
pub(crate) fn fold_ascii(mut ranges: Ranges, unicode: bool) -> Ranges {
    let mut extra = Vec::new();
    for &(low, high) in &ranges {
        for (first, last, to) in [(b'A', b'Z', b'a'), (b'a', b'z', b'A')] {
            let (from, until) = (low.max(first.into()), high.min(last.into()));
            if from <= until {
                let base = u32::from(first);
                extra.push((from - base + u32::from(to), until - base + u32::from(to)));
            }
        }
        if unicode {
            for (letters, variant) in [(*b"kK", 0x212A), (*b"sS", 0x17F)] {
                if letters
                    .iter()
                    .any(|&l| (low..=high).contains(&u32::from(l)))
                {
                    extra.push((variant, variant));
                }
                if (low..=high).contains(&variant) {
                    extra.extend(letters.iter().map(|&l| (u32::from(l), u32::from(l))));
                }
            }
        }
    }
    ranges.extend(extra);
    canonical(ranges)
}
