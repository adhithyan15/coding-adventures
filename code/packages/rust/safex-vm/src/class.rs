//! # Is this character in the class? (SAFEX21 §5.1)
//!
//! A class is a sorted list of ranges of code points. Unicode `\w` has
//! hundreds of them, and comparing each in turn costs that much for every
//! character that is not in it. Two shortcuts give the same answer:
//!
//! - **ASCII** (most text): a 128-bit map, made once when the pattern is
//!   compiled. One shift and one mask.
//! - **Anything else**: a binary search. The ranges are sorted and do not
//!   touch, so the only one that can hold `v` is the first whose `high` is not
//!   below `v`.
//!
//! ```text
//! ranges  [30,39] [41,5A] [C0,D6]        v = 0x50
//! high     < v     >= v <- the first: is 0x41 <= v? yes, a member
//! ```
//!
//! What the VM **charges** for a class does not change: 1 plus the number of
//! ranges, before the test ([`crate::program::Program::weight`]).

use crate::program::Program;

/// Bit `c`: the ASCII character `c` is in the class.
pub(crate) type AsciiSet = [u64; 2];

/// The ASCII map of one class.
pub(crate) fn ascii_set(ranges: &[(u32, u32)]) -> AsciiSet {
    let mut bits = [0_u64; 2];
    for &(low, high) in ranges {
        for value in low..=high.min(127) {
            bits[(value >> 6) as usize] |= 1 << (value & 63);
        }
    }
    bits
}

/// The maps of a program's classes, in order. 16 bytes a class; not counted in
/// the program's bytes (SAFEX21 §12.1).
pub(crate) fn ascii_sets(program: &Program) -> Box<[AsciiSet]> {
    program.classes.iter().map(|c| ascii_set(c)).collect()
}

/// Is `c` in the class of `ranges` (sorted and apart)? `ascii`, if given, is
/// that class's map; without it the answer is the same, by the search.
#[inline]
pub(crate) fn contains(ascii: Option<&AsciiSet>, ranges: &[(u32, u32)], c: char) -> bool {
    let value = u32::from(c);
    if let (true, Some(bits)) = (value < 128, ascii) {
        return bits[(value >> 6) as usize] >> (value & 63) & 1 == 1;
    }
    let first = ranges.partition_point(|&(_, high)| high < value);
    ranges.get(first).is_some_and(|&(low, _)| low <= value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test the VM used before: every range in turn.
    fn linear(ranges: &[(u32, u32)], c: char) -> bool {
        ranges
            .iter()
            .any(|&(low, high)| (low..=high).contains(&u32::from(c)))
    }

    /// Every scalar value.
    fn scalars() -> impl Iterator<Item = char> {
        (0..=u32::from(char::MAX)).filter_map(char::from_u32)
    }

    /// ASCII and a little more, each side of every edge, and every 61st
    /// scalar: enough to see a wrong edge without comparing a million
    /// characters with hundreds of ranges.
    fn worth_trying(ranges: &[(u32, u32)]) -> Vec<char> {
        let edges = ranges
            .iter()
            .flat_map(|&(low, high)| [low.saturating_sub(1), low, high, high.saturating_add(1)]);
        (0..0x200)
            .chain(edges)
            .filter_map(char::from_u32)
            .chain(scalars().step_by(61))
            .collect()
    }

    /// The Unicode class `regex` means by `pattern`, as ranges.
    fn ranges_of(pattern: &str) -> Vec<(u32, u32)> {
        let all: String = scalars().collect();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for found in regex::Regex::new(pattern).unwrap().find_iter(&all) {
            for c in found.as_str().chars() {
                let value = u32::from(c);
                match ranges.last_mut() {
                    Some(range) if range.1 + 1 == value => range.1 = value,
                    _ => ranges.push((value, value)),
                }
            }
        }
        ranges
    }

    /// Sorted ranges that neither overlap nor touch, short gaps and long.
    fn random(seed: &mut u64) -> Vec<(u32, u32)> {
        let mut below = |n: u64| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            (*seed % n) as u32
        };
        let mut ranges = Vec::new();
        let mut low = below(100);
        for _ in 0..below(20) {
            // The width is drawn before the value: a closure that mutates the
            // seed cannot be called inside its own argument.
            let width = if below(4) == 0 { 3_000 } else { 4 };
            let high = low + below(width);
            ranges.push((low, high));
            let gap = if below(4) == 0 { 5_000 } else { 30 };
            low = high + 2 + below(gap);
        }
        ranges
    }

    fn classes() -> Vec<Vec<(u32, u32)>> {
        let mut out = vec![
            Vec::new(),
            vec![(0x70, 0x90)],
            vec![(0, 0), (63, 64), (127, 128)],
            vec![(0x7F, 0x7F), (0x81, 0x81)],
            vec![(0x10_FFF0, 0x10_FFFF)],
            vec![(0, 0x10_FFFF)],
        ];
        let mut seed = 0x5AFE_2100_0054;
        out.extend((0..300).map(|_| random(&mut seed)));
        out
    }

    /// Where `test` and the linear scan part, if anywhere.
    fn differs(ranges: &[(u32, u32)], test: impl Fn(char) -> bool) -> Option<char> {
        worth_trying(ranges)
            .into_iter()
            .find(|&c| test(c) != linear(ranges, c))
    }

    #[test]
    fn small_classes_agree_on_every_scalar() {
        for ranges in &classes()[..6] {
            let bits = ascii_set(ranges);
            for c in scalars() {
                let expected = linear(ranges, c);
                assert_eq!(contains(Some(&bits), ranges, c), expected, "{c:?}");
                assert_eq!(contains(None, ranges, c), expected, "{c:?}");
            }
        }
    }

    #[test]
    fn generated_and_unicode_classes_agree() {
        let (digits, words) = (ranges_of(r"\d"), ranges_of(r"\w"));
        assert!(digits.len() > 50 && words.len() > 500, "Unicode classes");
        for ranges in classes().iter().chain([&digits, &words]) {
            let bits = ascii_set(ranges);
            assert_eq!(differs(ranges, |c| contains(Some(&bits), ranges, c)), None);
            assert_eq!(differs(ranges, |c| contains(None, ranges, c)), None);
        }
    }

    /// A broken class test: it is given the ranges and the character.
    type Wrong<'a> = &'a dyn Fn(&[(u32, u32)], char) -> bool;

    /// Each mistake at an edge is seen by the same comparison.
    #[test]
    fn wrong_edges_are_caught() {
        let caught = |wrong: Wrong<'_>| {
            classes()
                .iter()
                .any(|ranges| differs(ranges, |c| wrong(ranges, c)).is_some())
        };
        // The map one short at the top of each range.
        assert!(caught(&|ranges: &[(u32, u32)], c: char| {
            let short: Vec<(u32, u32)> = ranges
                .iter()
                .filter(|r| r.1 > r.0)
                .map(|r| (r.0, r.1 - 1))
                .collect();
            contains(Some(&ascii_set(&short)), ranges, c)
        }));
        // The search passes the range that ends at the character.
        assert!(caught(&|ranges: &[(u32, u32)], c: char| {
            let value = u32::from(c);
            let first = ranges.partition_point(|&(_, high)| high <= value);
            ranges.get(first).is_some_and(|&(low, _)| low <= value)
        }));
        // The search leaves out each range's first character.
        assert!(caught(&|ranges: &[(u32, u32)], c: char| {
            let value = u32::from(c);
            let first = ranges.partition_point(|&(_, high)| high < value);
            ranges.get(first).is_some_and(|&(low, _)| low < value)
        }));
        // Another class's map.
        let other = ascii_set(&[(u32::from('a'), u32::from('z'))]);
        assert!(caught(&|ranges: &[(u32, u32)], c: char| contains(
            Some(&other),
            ranges,
            c
        )));
    }

    /// The charge is still 1 plus the ranges, by the step and in a window,
    /// whether the character is in the class or not.
    #[test]
    fn a_class_is_charged_by_its_ranges() {
        use crate::{CheckedPattern, Extent, Ir, Limits};
        let steps = |ranges: &[(char, char)], in_window: bool, text: &str| {
            let mut ir = Ir::new();
            let set = ir.set(ranges);
            let root = if in_window {
                let window = ir.context(false, false, set);
                let rest = ir.set(&[('\0', '\u{7F}')]);
                ir.seq(&[window, rest])
            } else {
                set
            };
            let pattern = ir.finish(root, Extent::WholeText);
            let checked = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
            checked.find_with_usage(text).unwrap().1.steps
        };
        let one = [('a', 'a')];
        let three = [('0', '0'), ('A', 'A'), ('a', 'a')];
        for in_window in [false, true] {
            for text in ["a", "!"] {
                assert_eq!(
                    steps(&three, in_window, text),
                    steps(&one, in_window, text) + 2,
                    "{in_window} {text:?}"
                );
            }
        }
    }
}
