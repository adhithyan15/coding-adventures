//! # Characters that behave alike
//!
//! A pattern cannot tell `q` from `r` unless one of its sets, literals or
//! tables names one of them. So the million scalar values fall into a few
//! **classes**, and a search needs one representative of each:
//!
//! ```text
//! sets [0-9] and [0-9a-f]      classes   0-9 | a-f | everything else
//!                              stand in   0    a     g
//! ```
//!
//! The representative is chosen to be readable, so that a witness says `g`
//! rather than a control character.

use super::{GenerateError, GenerateResource, Meter};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

/// Sorted, disjoint inclusive ranges of scalar values.
pub(super) type Ranges = Vec<(u32, u32)>;

/// How readable is `c`? Lower is better.
fn rank(c: char) -> (u8, u32) {
    let kind = match c {
        'a'..='z' => 0,
        '0'..='9' => 1,
        'A'..='Z' => 2,
        '!'..='~' => 3,
        ' ' => 4,
        '\n' => 5,
        _ => 6,
    };
    (kind, u32::from(c))
}

/// The readable characters, as ranges, most readable first ([`rank`]).
const READABLE: [(char, char); 9] = [
    ('a', 'z'),
    ('0', '9'),
    ('A', 'Z'),
    ('!', '/'),
    (':', '@'),
    ('[', '`'),
    ('{', '~'),
    (' ', ' '),
    ('\n', '\n'),
];

/// The most readable scalars of `low..=high`, at most `count` of them.
fn best_of(low: u32, high: u32, count: usize, into: &mut Vec<char>) {
    // The readable ones are few: cut each of their ranges to `low..=high`.
    let readable = READABLE.iter().flat_map(|&(first, last)| {
        let from = char::from_u32(low.max(u32::from(first))).unwrap_or(last);
        let to = char::from_u32(high.min(u32::from(last))).unwrap_or(first);
        // Empty when the two do not meet.
        let meet = low <= u32::from(last) && high >= u32::from(first);
        meet.then_some(from..=to).into_iter().flatten()
    });
    let mut taken = 0;
    for c in readable {
        if taken == count {
            return;
        }
        into.push(c);
        taken += 1;
    }
    let mut at = low;
    while taken < count && at <= high {
        if let Some(c) = char::from_u32(at) {
            if rank(c).0 == 6 {
                into.push(c);
                taken += 1;
            }
        }
        at += 1;
    }
}

/// The most readable scalar of a set.
pub(super) fn readable(ranges: &[(u32, u32)]) -> Option<char> {
    let mut found = Vec::new();
    for &(low, high) in ranges {
        best_of(low, high, 1, &mut found);
    }
    found.into_iter().min_by_key(|&c| rank(c))
}

/// Split the scalar values into the classes the `sets` cannot tell apart, and
/// give up to `each` representatives of every class, most readable first.
///
/// The scalars are first cut at every edge of every range. All segments start
/// in one class; then each set in turn splits every class into the segments
/// it holds and those it does not. A class is only ever a number, so memory
/// grows with the number of ranges, not with how deeply the sets overlap.
///
/// ```text
/// cuts          0      '0'      ':'      'a'      'g'
/// start         [  0  ][   0   ][   0   ][   0   ][   0   ]
/// after [0-9]   [  0  ][   1   ][   0   ][   0   ][   0   ]
/// after [0-9a-f][  0  ][   2   ][   0   ][   3   ][   0   ]
/// ```
pub(super) fn representatives(
    sets: &BTreeSet<Ranges>,
    each: usize,
    meter: &mut Meter,
) -> Result<Vec<char>, GenerateError> {
    let ranges: usize = sets.iter().map(Vec::len).sum();
    // A cut and a class for each end of each range, and a few more.
    let segments = 2 * ranges + 4;
    let mut bytes = 0_u64;
    let mut charge = |more: usize, meter: &Meter| -> Result<(), GenerateError> {
        let limit = meter.limits().max_state_bytes;
        bytes = bytes
            .checked_add(more as u64)
            .filter(|&total| total <= limit)
            .ok_or_else(|| Meter::exceeded(GenerateResource::StateBytes, limit))?;
        Ok(())
    };
    charge(segments * 2 * size_of::<u32>(), meter)?;
    // The renaming map holds at most an entry a segment, in a tree that may
    // be half empty.
    charge(segments * 2 * size_of::<(u32, u32)>(), meter)?;
    meter.work(segments as u64)?;
    let mut cuts = Vec::new();
    cuts.try_reserve_exact(segments)
        .map_err(|_| GenerateError::AllocationFailed)?;
    // The surrogates are no characters: they are cut out.
    cuts.extend([0, 0xD800, 0xE000, 0x11_0000]);
    for set in sets {
        cuts.extend(set.iter().flat_map(|&(low, high)| [low, high + 1]));
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut class_of = vec![0_u32; cuts.len() - 1];
    let mut fresh = 0_u32;
    // Per set: what each class it enters is renamed to.
    let mut renamed: BTreeMap<u32, u32> = BTreeMap::new();
    for set in sets {
        renamed.clear();
        for &(low, high) in set {
            let first = cuts.partition_point(|&cut| cut < low);
            for segment in first..class_of.len() {
                if cuts[segment] > high {
                    break;
                }
                meter.work(1)?;
                class_of[segment] = *renamed.entry(class_of[segment]).or_insert_with(|| {
                    fresh += 1;
                    fresh
                });
            }
        }
    }

    let mut classes: BTreeMap<u32, Vec<char>> = BTreeMap::new();
    for (segment, &class) in class_of.iter().enumerate() {
        let (low, next) = (cuts[segment], cuts[segment + 1]);
        if (0xD800..0xE000).contains(&low) || low >= 0x11_0000 {
            continue;
        }
        // `best_of` looks at each readable range, then takes up to `each`.
        meter.work(1 + READABLE.len() as u64 + each as u64)?;
        if !classes.contains_key(&class) {
            // The map's entry and the vector's header.
            charge(64, meter)?;
        }
        let kept = classes.entry(class).or_default();
        let before = kept.len();
        best_of(low, next - 1, each, kept);
        kept.sort_unstable_by_key(|&c| rank(c));
        kept.truncate(each);
        charge((kept.len() - before) * size_of::<char>(), meter)?;
    }
    let mut all: Vec<char> = classes.into_values().flatten().collect();
    all.sort_unstable_by_key(|&c| rank(c));
    Ok(all)
}
