//! # Keyword lists as a trie of instructions
//!
//! A `one of` list lowered branch by branch is a chain of `Split`s, and a
//! search that starts anywhere walks all of it at every position: 5,000
//! keywords cost 10,000 steps per character. The program the VM runs shares
//! the prefixes of a choice's **literal** branches instead:
//!
//! ```text
//! either "car", "cat", "do", "dog"
//!
//!   0: Switch { c -> 1, d -> 3 }     one step chooses among the first letters
//!   1: Char 'a'
//!   2: Switch { r -> end, t -> end }  nothing follows: straight out
//!   3: Char 'o'
//!   4: Split end 5                   "do" is a word, and also a prefix
//!   5: Char 'g'                      then fall through to `end`
//! ```
//!
//! ## Why results cannot change
//!
//! A literal branch matches one text and saves nothing, so every path through
//! the trie stands for a branch and every branch has its path: the same texts,
//! the same captures. Only the *order* of threads inside one start position
//! could differ, and order only chooses between captures, which a pattern that
//! passed the ambiguity check never has two of (under `ambiguity: report` it
//! has none). The ambiguity check itself runs on the unshared program.
//!
//! ## Under `leftmost-first`
//!
//! There the order of the branches *is* the result: `ab|a` on `"ab"` matches
//! `ab`, and `a|ab` matches `a`. A trie tries the shorter word first, and it
//! moves every literal branch ahead of the others. So under `leftmost-first`
//! a choice is shared only when [`order_free`] says that order cannot matter:
//!
//! - **every branch is a literal**, so no other branch is reordered against a
//!   word; and
//! - **no word is a prefix of another.** Two words that both match where a
//!   thread enters the choice are both prefixes of the text that follows, so
//!   one is a prefix of the other. Without that, at most one word matches at
//!   any position, one thread leaves the choice in either program, and there
//!   is nothing for the order to choose between.
//!
//! Merging threads cannot tell the two apart either: two threads at one trie
//! instruction at one position have read the same prefix from the same
//! entry, so they already met at the choice's first instruction, in both.
//!
//! ```text
//! Sherlock|Holmes|Watson     shared under either policy
//! ERROR|WARN                 shared under either policy
//! ab|a                       leftmost-first: unshared (a is a prefix of ab)
//! foo|[0-9]+|bar             leftmost-first: unshared ([0-9]+ is no word)
//! ```
//!
//! ## Size
//!
//! The code is never longer than the unshared branches: an edge of the trie is
//! either one `Char` or one table entry, and each word adds at most a `Switch`
//! or `Split` and a `Jmp`, where the unshared list has a `Split` and a `Jmp`
//! per branch. This is a program-size bound: the original instruction and
//! program-byte admissions remain conservative for the emitted program.
//! Direct-literal legacy sharing keeps its compile price. Singleton sequence
//! recognition has a separately prepaid view price and can conservatively
//! refuse a near-limit compilation that its unshared form admitted.

use crate::ir::{NodeId, NodeKind, Pattern};
use crate::program::Inst;

/// Recognition is borrowed and selected only after its work is admitted.
/// Direct is also the ambiguity check's view: source grouping is never erased.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralView {
    Direct,
    SingletonSeq,
    /// Owned semantic fault: dropping a capture must change returned captures.
    #[cfg(test)]
    CrossCapture,
}

/// A literal arm, possibly behind transparent singleton sequence nodes. All
/// callers use this one rule. No recursion, owned string, rewrite or map is
/// involved. A node-count cap also fails closed if an internal caller ever
/// violates the already validated tree precondition.
fn literal(pattern: &Pattern, mut child: NodeId, view: LiteralView) -> Option<&str> {
    for _ in 0..pattern.nodes.len() {
        match &pattern.nodes.get(child.0)?.kind {
            NodeKind::Literal { text, .. } => return (!text.is_empty()).then_some(text.as_str()),
            NodeKind::Seq(children) if view != LiteralView::Direct && children.len() == 1 => {
                child = children[0];
            }
            #[cfg(test)]
            NodeKind::Capture { child: inner, .. } if view == LiteralView::CrossCapture => {
                child = *inner;
            }
            _ => return None,
        }
    }
    None
}

/// A target that means "leave the choice".
const EXIT: usize = usize::MAX;

/// The code of one trie, with targets counted from its first instruction.
/// Falling off the end leaves the choice.
pub(crate) struct Trie {
    insts: Vec<Inst>,
    tables: Vec<Vec<(char, usize)>>,
}

/// How lowering treats keyword lists. The VM's program is [`Sharing::Trie`];
/// the other values are the unshared program the ambiguity check reads and
/// that tests compare against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// Each branch on its own.
    Off,
    /// Literal branches share a trie.
    Trie,
    /// Broken on purpose: a word that is a prefix of another is lost.
    #[cfg(test)]
    ForgetPrefixWords,
    /// Broken on purpose: shares under `leftmost-first` even where the order
    /// of the branches decides the result.
    #[cfg(test)]
    IgnoreOrder,
    /// Broken on purpose: treats a captured literal as an uncaptured word.
    #[cfg(test)]
    CrossCapture,
}

/// May a choice of `words` and `others` (as [`partition`] split it) be shared
/// under `leftmost-first`? Only if every branch is a word and no word is a
/// prefix of another (see the module comment). Equal words are one word.
///
/// In byte order a word that is a prefix of another sorts directly before it
/// or before a word that also starts with it, so comparing neighbours is
/// enough. The sort is the one [`Trie::new`] does, already priced by
/// [`construction_cost`].
pub(crate) fn order_free(words: &[&str], others: &[NodeId]) -> bool {
    if !others.is_empty() {
        return false;
    }
    let mut sorted = words.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.windows(2).all(|pair| !pair[1].starts_with(pair[0]))
}

/// Split the branches of a choice into the literal words and the others, if
/// there are at least two words to share.
pub(crate) fn partition<'p>(
    pattern: &'p Pattern,
    children: &[NodeId],
    view: LiteralView,
) -> Option<(Vec<&'p str>, Vec<NodeId>)> {
    let mut words = Vec::new();
    let mut others = Vec::new();
    for &child in children {
        if let Some(word) = literal(pattern, child, view) {
            words.push(word);
        } else {
            others.push(child);
        }
    }
    (words.len() >= 2).then_some((words, others))
}

/// Price an expanded partition without materializing either output vector.
/// The administrative and walk allowance is already paid before this pass.
/// A one-word partition has no trie, just as in the direct legacy partition.
pub(crate) fn partition_cost(
    pattern: &Pattern,
    children: &[NodeId],
    view: LiteralView,
) -> Option<u64> {
    let (mut count, mut bytes) = (0_u64, 0_u64);
    for &child in children {
        if let Some(word) = literal(pattern, child, view) {
            count = count.checked_add(1)?;
            bytes = bytes.checked_add(u64::try_from(word.len()).ok()?)?;
        }
    }
    if count < 2 {
        Some(0)
    } else {
        cost_from_counts(count, bytes)
    }
}

/// The modelled cost of building the trie of `words`, in compile steps: one
/// per word and per byte to lay the runs out, and `log2(words)` per word to
/// sort them. Charged **before** [`Trie::new`] runs.
pub(crate) fn construction_cost(words: &[&str]) -> Option<u64> {
    let count = u64::try_from(words.len()).ok()?;
    let bytes = words.iter().try_fold(0_u64, |sum, word| {
        sum.checked_add(u64::try_from(word.len()).ok()?)
    })?;
    cost_from_counts(count, bytes)
}

fn cost_from_counts(count: u64, bytes: u64) -> Option<u64> {
    let log = u64::from(u64::BITS - count.leading_zeros());
    bytes.checked_add(count.checked_mul(1 + log)?)
}

impl Trie {
    /// Lay out the trie of `words`, none of them empty.
    ///
    /// No tree is built: in the sorted list, the words below one trie node are
    /// a contiguous run that shares its first `depth` bytes, so a node is just
    /// `(run, depth)`. An explicit stack holds the runs still to write; words
    /// can be long.
    pub(crate) fn new(words: &[&str], sharing: Sharing) -> Self {
        let mut words = words.to_vec();
        words.sort_unstable();
        words.dedup();
        #[cfg(not(test))]
        let _ = sharing;
        let next = |word: &str, depth: usize| word.get(depth..).and_then(|s| s.chars().next());

        let mut trie = Self {
            insts: Vec::new(),
            tables: Vec::new(),
        };
        // A run still to write, and the table entry that must point to it.
        type Run = (usize, usize, usize, Option<(usize, usize)>);
        let mut pending: Vec<Run> = vec![(0, words.len(), 0, None)];
        while let Some((mut low, high, mut depth, patch)) = pending.pop() {
            if let Some((table, entry)) = patch {
                trie.tables[table][entry].1 = trie.insts.len();
            }
            loop {
                // A word that ends here sorts first, and is there only once.
                let ends = words.get(low).is_some_and(|w| w.len() == depth);
                low += usize::from(ends);
                if low >= high {
                    trie.insts.push(Inst::Jmp(EXIT));
                    break;
                }
                let keep = ends;
                #[cfg(test)]
                let keep = keep && sharing != Sharing::ForgetPrefixWords;
                if keep {
                    let on = trie.insts.len() + 1;
                    trie.insts.push(Inst::Split(EXIT, on));
                }
                let (first, last) = (next(words[low], depth), next(words[high - 1], depth));
                let Some(first) = first else {
                    break;
                };
                if Some(first) == last {
                    // Sorted, so every word between has it too.
                    trie.insts.push(Inst::Char(first));
                    depth += first.len_utf8();
                    continue;
                }
                let table = trie.tables.len();
                trie.insts.push(Inst::Switch(table));
                let mut entries = Vec::new();
                let mut children: Vec<Run> = Vec::new();
                let mut from = low;
                while from < high {
                    let Some(c) = next(words[from], depth) else {
                        break;
                    };
                    let to =
                        from + words[from..high].partition_point(|w| next(w, depth) == Some(c));
                    let below = depth + c.len_utf8();
                    // A child with nothing after it needs no code: the table
                    // leads straight out.
                    if to - from > 1 || words[from].len() > below {
                        children.push((from, to, below, Some((table, entries.len()))));
                    }
                    entries.push((c, EXIT));
                    from = to;
                }
                // Pushed last first, so that they are written in order.
                pending.extend(children.into_iter().rev());
                trie.tables.push(entries);
                break;
            }
        }
        // The last jump out is the same as falling through.
        if trie.insts.last() == Some(&Inst::Jmp(EXIT)) {
            trie.insts.pop();
        }
        trie
    }

    /// The number of instructions.
    pub(crate) fn len(&self) -> usize {
        self.insts.len()
    }

    /// Append the code to `insts`, with `exit` as the first instruction after
    /// the choice.
    pub(crate) fn emit(
        &self,
        insts: &mut Vec<Inst>,
        tables: &mut Vec<Box<[(char, u32)]>>,
        exit: usize,
    ) -> Option<()> {
        let start = insts.len();
        let to = |target: usize| {
            if target == EXIT {
                Some(exit)
            } else {
                start.checked_add(target)
            }
        };
        let first_table = tables.len();
        for &inst in &self.insts {
            insts.push(match inst {
                Inst::Jmp(t) => Inst::Jmp(to(t)?),
                Inst::Split(a, b) => Inst::Split(to(a)?, to(b)?),
                Inst::Switch(t) => Inst::Switch(first_table.checked_add(t)?),
                other => other,
            });
        }
        for table in &self.tables {
            let table: Option<Vec<(char, u32)>> = table
                .iter()
                .map(|&(c, t)| Some((c, u32::try_from(to(t)?).ok()?)))
                .collect();
            tables.push(table?.into_boxed_slice());
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout the module comment shows.
    #[test]
    fn construction_is_priced_by_words_and_bytes() {
        assert_eq!(construction_cost(&[]), Some(0));
        // 4 words of 11 bytes: 11 + 4 * (1 + 3).
        assert_eq!(construction_cost(&["car", "cat", "do", "dog"]), Some(27));
    }

    #[test]
    fn order_free_needs_only_words_none_a_prefix_of_another() {
        let none: &[NodeId] = &[];
        assert!(order_free(&["Sherlock", "Holmes", "Watson"], none));
        assert!(order_free(&["ERROR", "WARN"], none));
        // The same word twice is one word.
        assert!(order_free(&["a", "b", "a"], none));
        assert!(!order_free(&["ab", "a"], none));
        assert!(!order_free(&["a", "ab"], none));
        // A prefix that is not the next word in byte order.
        assert!(!order_free(&["car", "cab", "ca"], none));
        assert!(!order_free(&["\u{e9}t\u{e9}", "\u{e9}t"], none));
        // Another branch beside the words.
        assert!(!order_free(&["foo", "bar"], &[NodeId(0)]));
    }

    #[test]
    fn the_documented_example_is_the_layout() {
        let trie = Trie::new(&["car", "cat", "do", "dog"], Sharing::Trie);
        assert_eq!(
            trie.insts,
            [
                Inst::Switch(0),
                Inst::Char('a'),
                Inst::Switch(1),
                Inst::Char('o'),
                Inst::Split(EXIT, 5),
                Inst::Char('g'),
            ]
        );
        assert_eq!(trie.tables[0], [('c', 1), ('d', 3)]);
        assert_eq!(trie.tables[1], [('r', EXIT), ('t', EXIT)]);
    }
}
