//! # `text up to`: finding where the first stop begins (SAFEX20 §4.7)
//!
//! `text up to <stops>` consumes characters up to the **first position at which
//! one of the stops begins**. The VM needs one question answered, over and
//! over, at growing positions: *does a stop begin here?*
//!
//! Comparing every stop at every position costs the length of the longest stop
//! each time (`aaaaab` against `aaaa…` reads the same letters again and
//! again). An Aho-Corasick automaton reads each character **once**:
//!
//! ```text
//! stops {"aab"}      state = how much of a stop has been matched
//!
//!   text:   a   a   a   b
//!   state:  1   2   2   3 = accept: a stop of length 3 ends here, so it
//!                                   began 3 characters back
//! ```
//!
//! On a mismatch the automaton does not restart; it falls back to the longest
//! tail of what it has read that is still the head of a stop (after `aaa`,
//! still `aa`). That is the failure link of Knuth, Morris and Pratt, compiled
//! here into a full transition table, so a step is one lookup.
//!
//! ## Why the first stop to end is the first to begin (PRIM-004)
//!
//! The automaton reports a stop where it **ends**. No stop may be a prefix of
//! another or occur inside another (`SFX-PRIM-004`), so a stop that begins
//! earlier also ends earlier. Occurrences are therefore reported in the order
//! they begin, at most one ends at any character, and the first report is the
//! answer.
//!
//! ## Characters into columns
//!
//! The table cannot have a column for each of a million scalar values. Only
//! the characters that occur in a stop matter; every other character behaves
//! the same (it sends every state back to the start), so they share column 0.

use std::collections::{BTreeSet, VecDeque};

/// Why a stop set was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StopError {
    /// No stops, or an empty one.
    Empty,
    /// One stop is a prefix of, or occurs inside, another (`SFX-PRIM-004`).
    Overlapping,
}

/// The automaton of one stop set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stops {
    /// The stops, sorted.
    pub words: Vec<String>,
    /// The characters that occur in them, sorted: column `i + 1`.
    pub alphabet: Vec<char>,
    /// `table[state * columns + column]` is the next state. State 0 is the
    /// start.
    pub table: Vec<u32>,
    /// Per state: the bytes and characters of the stop that ends on reaching
    /// it, or `(0, 0)`.
    pub ends: Vec<(u32, u32)>,
    /// Bytes of the longest stop. Both lengths are asked for at every position
    /// of an input, which no meter counts, so they are computed **once**, by
    /// [`Stops::build`]: a scan of `ends` there cost a whole pass over the
    /// automaton per position.
    longest_bytes: u32,
    /// Characters of the longest stop.
    longest_chars: u32,
}

/// The longest stop in `ends`, as (bytes, characters).
fn longest(ends: &[(u32, u32)]) -> (u32, u32) {
    ends.iter().fold((0, 0), |(bytes, chars), &(b, c)| {
        (bytes.max(b), chars.max(c))
    })
}

/// An upper bound on the table's entries for `words`, to be charged **before**
/// [`Stops::build`] allocates it: one state per character plus the start, and
/// one column per distinct character plus one. `None` if that is more than
/// `limit`.
///
/// Pricing the stops must not cost what it is meant to refuse. The characters
/// are therefore read one at a time, never collected, and reading stops as
/// soon as the price passes `limit`: both factors only grow. So at most
/// `limit` characters are read, and the set of different ones stays small
/// (its square is under `limit`).
///
/// ```text
/// stops {"ab", "ac"}    read   a   b   a   c
///                       chars  1   2   3   4
///                       seen   1   2   2   3
///                       price  4   9  12  20 = (chars + 1) x (seen + 1)
/// ```
pub(crate) fn table_cost(words: &[String], limit: u64) -> Option<u64> {
    let mut chars = 0_u64;
    let mut distinct: BTreeSet<char> = BTreeSet::new();
    let mut cost = 1_u64;
    for c in words.iter().flat_map(|w| w.chars()) {
        chars = chars.checked_add(1)?;
        distinct.insert(c);
        // `None`: past `u64`, so past every limit.
        cost = chars
            .checked_add(1)?
            .checked_mul(distinct.len() as u64 + 1)?;
        if cost > limit {
            return None;
        }
    }
    (cost <= limit).then_some(cost)
}

impl Stops {
    /// Build the automaton. The caller has charged [`table_cost`].
    pub(crate) fn build(words: &[String]) -> Result<Self, StopError> {
        if words.is_empty() || words.iter().any(String::is_empty) {
            return Err(StopError::Empty);
        }
        let mut words = words.to_vec();
        words.sort_unstable();
        let mut alphabet: Vec<char> = words.iter().flat_map(|w| w.chars()).collect();
        alphabet.sort_unstable();
        alphabet.dedup();
        let columns = alphabet.len() + 1;

        // The trie of the stops; 0 marks "no child" (no edge returns to the
        // start).
        let mut table = vec![0_u32; columns];
        let mut ends = vec![(0_u32, 0_u32)];
        let mut children = vec![false];
        for word in &words {
            let mut state = 0;
            for c in word.chars() {
                let column = alphabet.binary_search(&c).map_or(0, |i| i + 1);
                let slot = state * columns + column;
                if table[slot] == 0 {
                    children[state] = true;
                    table[slot] = ends.len() as u32;
                    table.resize(table.len() + columns, 0);
                    ends.push((0, 0));
                    children.push(false);
                }
                state = table[slot] as usize;
            }
            // The same stop twice is one occurring inside the other.
            if ends[state] != (0, 0) {
                return Err(StopError::Overlapping);
            }
            ends[state] = (word.len() as u32, word.chars().count() as u32);
        }
        // A stop that is a proper prefix of another has children below it.
        if ends
            .iter()
            .zip(&children)
            .any(|(&end, &more)| end != (0, 0) && more)
        {
            return Err(StopError::Overlapping);
        }

        // Breadth first: fill the missing edges from the failure state, which
        // is shallower and so already complete.
        let mut fail = vec![0_usize; ends.len()];
        let mut queue = VecDeque::from([0_usize]);
        while let Some(state) = queue.pop_front() {
            for column in 0..columns {
                let slot = state * columns + column;
                let child = table[slot] as usize;
                let fallback = if state == 0 {
                    0
                } else {
                    table[fail[state] * columns + column] as usize
                };
                if child == 0 {
                    table[slot] = fallback as u32;
                    continue;
                }
                fail[child] = fallback;
                // A stop ending at a proper tail of this path is a stop
                // inside another (a suffix of it, or a middle part).
                if ends[fallback] != (0, 0) {
                    return Err(StopError::Overlapping);
                }
                queue.push_back(child);
            }
        }
        let (longest_bytes, longest_chars) = longest(&ends);
        Ok(Self {
            words,
            alphabet,
            table,
            ends,
            longest_bytes,
            longest_chars,
        })
    }

    /// Columns per row of the table.
    pub(crate) fn columns(&self) -> usize {
        self.alphabet.len() + 1
    }

    /// The column of `c`.
    pub(crate) fn column(&self, c: char) -> usize {
        self.alphabet.binary_search(&c).map_or(0, |i| i + 1)
    }

    /// One step of the automaton. The program validator has checked that the
    /// table is rectangular and its targets are states.
    pub(crate) fn step(&self, state: u32, c: char) -> u32 {
        self.table[state as usize * self.columns() + self.column(c)]
    }

    /// Characters of the longest stop.
    pub(crate) fn longest_chars(&self) -> u32 {
        self.longest_chars
    }

    /// Bytes of the longest stop.
    pub(crate) fn longest_bytes(&self) -> usize {
        self.longest_bytes as usize
    }

    /// The metered cost of one step: a binary search for the column, then the
    /// lookup.
    pub(crate) fn step_cost(&self) -> u64 {
        1 + u64::from(usize::BITS - self.alphabet.len().leading_zeros())
    }

    /// The bytes the automaton owns.
    pub(crate) fn bytes(&self) -> u64 {
        let words = self
            .words
            .iter()
            .map(|w| w.len() + std::mem::size_of::<String>())
            .sum::<usize>();
        (words
            + std::mem::size_of_val(&*self.alphabet)
            + std::mem::size_of_val(&*self.table)
            + std::mem::size_of_val(&*self.ends)) as u64
    }

    /// Is the table rectangular, with states as targets, the alphabet sorted
    /// and the stored longest lengths those of `ends`? The program validator's check.
    pub(crate) fn well_formed(&self) -> bool {
        let states = self.ends.len();
        !self.words.is_empty()
            && states > 0
            && self.table.len() == states.saturating_mul(self.columns())
            && self.table.iter().all(|&t| (t as usize) < states)
            && self.alphabet.windows(2).all(|w| w[0] < w[1])
            && (self.longest_bytes, self.longest_chars) == longest(&self.ends)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|&w| w.to_owned()).collect()
    }

    /// Where stops begin, by the automaton.
    fn begins(stops: &Stops, text: &str) -> Vec<usize> {
        let mut state = 0;
        let mut out = Vec::new();
        for (at, c) in text.char_indices() {
            state = stops.step(state, c);
            let (bytes, _) = stops.ends[state as usize];
            if bytes > 0 {
                out.push(at + c.len_utf8() - bytes as usize);
            }
        }
        out
    }

    #[test]
    fn a_stop_that_is_a_prefix_of_itself_is_found_after_a_false_start() {
        let stops = Stops::build(&words(&["aab"])).unwrap();
        assert_eq!(begins(&stops, "aaab aab"), [1, 5]);
        assert_eq!(stops.longest_chars(), 3);
    }

    #[test]
    fn the_table_is_priced_exactly_and_refused_past_the_limit() {
        // Four characters, three of them different: 5 x 4.
        let stops = words(&["ab", "ac"]);
        assert_eq!(table_cost(&stops, 20), Some(20));
        assert_eq!(table_cost(&stops, 19), None);
        assert_eq!(table_cost(&stops, u64::MAX), Some(20));
        // Nothing to read is the start state and the column of the others.
        assert_eq!(table_cost(&[], 1), Some(1));
        assert_eq!(table_cost(&[], 0), None);
    }

    #[test]
    fn overlapping_occurrences_are_all_reported_in_order() {
        let stops = Stops::build(&words(&["aa"])).unwrap();
        assert_eq!(begins(&stops, "aaaa"), [0, 1, 2]);
    }

    #[test]
    fn every_occurrence_agrees_with_a_direct_search() {
        // Every stop set of up to two stops of length 1..=3 over {a, b}
        // against every text of length up to 7 over {a, b, é}.
        let mut all = Vec::new();
        for length in 1..=3 {
            for bits in 0..1 << length {
                all.push(
                    (0..length)
                        .map(|i| if bits >> i & 1 == 0 { 'a' } else { 'é' })
                        .collect::<String>(),
                );
            }
        }
        let mut texts = vec![String::new()];
        let mut from = 0;
        for _ in 0..7 {
            let to = texts.len();
            for i in from..to {
                for c in ['a', 'é', 'b'] {
                    texts.push(format!("{}{c}", texts[i]));
                }
            }
            from = to;
        }
        let (mut accepted, mut refused) = (0, 0);
        for (i, first) in all.iter().enumerate() {
            for second in &all[i..] {
                let set = if first == second {
                    vec![first.clone()]
                } else {
                    vec![first.clone(), second.clone()]
                };
                let infix = set.len() == 2
                    && (first.contains(second.as_str()) || second.contains(first.as_str()));
                let Ok(stops) = Stops::build(&set) else {
                    assert!(infix, "{set:?}");
                    refused += 1;
                    continue;
                };
                assert!(!infix, "{set:?}");
                accepted += 1;
                for text in &texts {
                    let direct: Vec<usize> = text
                        .char_indices()
                        .map(|(at, _)| at)
                        .filter(|&at| set.iter().any(|w| text[at..].starts_with(w.as_str())))
                        .collect();
                    assert_eq!(begins(&stops, text), direct, "{set:?} {text:?}");
                }
            }
        }
        assert!(accepted > 50 && refused > 20, "{accepted} {refused}");
    }

    #[test]
    fn prim_004_and_empty_sets_are_refused() {
        for bad in [&["a", "ab"][..], &["b", "ab"], &["b", "abc"], &["ab", "ab"]] {
            assert_eq!(
                Stops::build(&words(bad)),
                Err(StopError::Overlapping),
                "{bad:?}"
            );
        }
        assert!(Stops::build(&words(&["ab", "ba"])).is_ok());
        assert_eq!(Stops::build(&[]), Err(StopError::Empty));
        assert_eq!(Stops::build(&words(&["a", ""])), Err(StopError::Empty));
    }

    #[test]
    fn the_stored_longest_lengths_are_those_of_the_stops() {
        let stops = Stops::build(&words(&["ab", "éé", "ccc"])).unwrap();
        assert_eq!((stops.longest_bytes(), stops.longest_chars()), (4, 3));
        assert!(stops.well_formed());
        for (bytes, chars) in [(3, 3), (4, 2)] {
            let mut wrong = stops.clone();
            (wrong.longest_bytes, wrong.longest_chars) = (bytes, chars);
            assert!(!wrong.well_formed());
        }
    }

    #[test]
    fn the_table_is_priced_before_it_is_built() {
        let set = words(&["abc", "cab"]);
        let stops = Stops::build(&set).unwrap();
        assert!(table_cost(&set, u64::MAX).unwrap() >= stops.table.len() as u64);
        assert_eq!(table_cost(&set, u64::MAX), Some(7 * 4));
    }
}
