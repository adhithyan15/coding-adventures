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

use super::{GenerateError, Meter};
use std::collections::{BTreeMap, BTreeSet};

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

/// The most readable scalars of `low..=high`, at most `count` of them.
fn best_of(low: u32, high: u32, count: usize, into: &mut Vec<char>) {
    // The readable ones are few: ask for each whether it lies in the range.
    let readable = ('a'..='z')
        .chain('0'..='9')
        .chain('A'..='Z')
        .chain('!'..='/')
        .chain(':'..='@')
        .chain('['..='`')
        .chain('{'..='~')
        .chain([' ', '\n']);
    let mut taken = 0;
    for c in readable {
        if taken == count {
            return;
        }
        if (low..=high).contains(&u32::from(c)) {
            into.push(c);
            taken += 1;
        }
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
pub(super) fn representatives(
    sets: &BTreeSet<Ranges>,
    each: usize,
    meter: &mut Meter,
) -> Result<Vec<char>, GenerateError> {
    // (position, set, opens): a sweep over the edges of every range.
    let mut edges: Vec<(u32, usize, bool)> = Vec::new();
    for (index, set) in sets.iter().enumerate() {
        meter.work(set.len() as u64)?;
        for &(low, high) in set {
            edges.push((low, index, true));
            edges.push((high + 1, index, false));
        }
    }
    // The surrogates are no characters: cut them out.
    edges.push((0xD800, usize::MAX, false));
    edges.push((0xE000, usize::MAX, false));
    edges.push((0x11_0000, usize::MAX, false));
    edges.sort_unstable_by_key(|&(at, ..)| at);

    let mut classes: BTreeMap<Vec<usize>, Vec<char>> = BTreeMap::new();
    let mut inside: BTreeSet<usize> = BTreeSet::new();
    let mut low = 0_u32;
    for (at, set, opens) in edges {
        if at > low && !(0xD800..0xE000).contains(&low) && low < 0x11_0000 {
            meter.work(1 + inside.len() as u64 + each as u64)?;
            let class = classes.entry(inside.iter().copied().collect()).or_default();
            best_of(low, at - 1, each, class);
        }
        low = low.max(at);
        if set != usize::MAX {
            if opens {
                inside.insert(set);
            } else {
                inside.remove(&set);
            }
        }
    }
    let mut all = Vec::new();
    for mut class in classes.into_values() {
        class.sort_unstable_by_key(|&c| rank(c));
        class.dedup();
        all.extend(class.into_iter().take(each));
    }
    all.sort_unstable_by_key(|&c| rank(c));
    Ok(all)
}
