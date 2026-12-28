//! # The start skip: which characters can begin a match (SAFEX21 §5.2)
//!
//! Search for `needle` in a long text with no `n` in it. At every position the
//! VM starts a thread, reads one character, sees that it is not `n` and drops
//! the thread again. Nothing is learned at any of those positions, and each
//! costs exactly the same. So the VM may **jump** to the next `n` and charge
//! its meters for the positions it jumped over, as if it had walked them.
//!
//! ## What one position costs
//!
//! When no thread is alive, a position begins by running the **start
//! closure**: every instruction reached from instruction 0 without reading a
//! character. For `[0-9]+x` or a word list that is a handful of instructions,
//! and some of them wait for a character. If the character is not one they
//! accept, the position is over:
//!
//! | Step | Charge |
//! |---|---|
//! | run the `Jmp`, `Split` and `Save` of the closure | their weights |
//! | read the character | 1 decode step |
//! | test it against each waiting `Char`, `Class`, `Switch` | their weights |
//!
//! So one passed position is `q` match steps (the two weight sums together)
//! and one decode step, **whatever the character is** and however many bytes
//! it takes. That constant is what makes the jump exact: `k` positions are
//! `k x q` steps and `k` decode steps.
//!
//! ## When the cost is not constant
//!
//! | In the start closure | Why there is no skip |
//! |---|---|
//! | `Match` | the pattern matches empty: every position is a match start |
//! | `Assert` | what follows it runs only where the test holds |
//! | `Look` | its window is charged as it runs |
//! | `Scan` | reads ahead, and accepts every character |
//! | `EqualText` | charges workspace, and reads captures |
//!
//! ## Why not a literal prefix
//!
//! Skipping to the next `needle` (the whole word) would pass positions where
//! `n` matches and `e` does not. A thread goes on there, so the cost depends
//! on how much of the word matched, and counting that is the simulation
//! itself. Only the **first** character gives a constant.
//!
//! The set of first characters is read from the lowered program, because the
//! program is what runs and what is charged. It is kept as a set of UTF-8 lead
//! bytes ([`crate::skip_scan`]), which may hold more characters than the
//! pattern can begin with (`è` shares a lead byte with `é`): stopping early is
//! harmless, the VM simply takes an ordinary step there.

use crate::ir::Extent;
use crate::program::{Inst, Program};
#[cfg(test)]
use crate::skip_scan::Fault;
use crate::skip_scan::LeadSet;

/// Whether a search skips. Production uses [`SkipMode::Off`] and
/// [`SkipMode::Exact`]; the other values are broken on purpose, so that tests
/// can show they are caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipMode {
    /// Walk every position.
    Off,
    /// Skip, charging exactly what walking would have.
    Exact,
    /// Broken on purpose: charges one step too few.
    #[cfg(test)]
    OneStepShort,
    /// Broken on purpose: skips for a pattern that can match empty.
    #[cfg(test)]
    SkipsNullable,
    /// Broken on purpose: a first character is missing from the set.
    #[cfg(test)]
    MissingLead,
    /// Broken on purpose: passes positions no budget pays for.
    #[cfg(test)]
    Unbounded,
    /// Broken on purpose: skips where the memo of dead states would prune.
    #[cfg(test)]
    IgnoresMemo,
    /// Broken on purpose: skips although a thread went on.
    #[cfg(test)]
    IgnoresAdvance,
    /// Broken on purpose: the byte scan is wrong.
    #[cfg(test)]
    Scanner(Fault),
    /// Broken on purpose: reads a class's ranges again for every instruction
    /// that names it. The result is the same; the work is not.
    #[cfg(test)]
    ReinsertsClasses,
    /// Broken on purpose: hands the scanner the whole window, past what the
    /// budget pays for.
    #[cfg(test)]
    Uncut,
    /// Broken on purpose: hands an injected scanner all the budget's cut every
    /// time, without the growing window.
    #[cfg(test)]
    NoGrowth,
}

/// What a program needs to skip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StartSkip {
    /// The lead bytes of the characters a match may begin with: a superset.
    pub lead: LeadSet,
    /// `q`: the match steps one passed position is charged.
    pub per_position: u64,
    /// The threads the start closure leaves waiting.
    pub threads: usize,
    /// The class ranges read to build `lead`, so that a test can tell how
    /// much work that was.
    #[cfg(test)]
    pub ranges_inserted: u64,
}

/// The first byte of the UTF-8 form of the scalar `value`. It never goes down
/// as `value` goes up, so the lead bytes of a range of scalars are a range.
fn lead(value: u32) -> u8 {
    let byte = match value {
        0..=0x7F => value,
        0x80..=0x7FF => 0xC0 | (value >> 6),
        0x800..=0xFFFF => 0xE0 | (value >> 12),
        _ => 0xF0 | ((value >> 18) & 7),
    };
    byte as u8
}

/// Add the lead bytes of every scalar in `low..=high`.
fn insert_range(set: &mut LeadSet, low: u32, high: u32) {
    let high = high.min(u32::from(char::MAX));
    // ASCII: each character is its own lead byte.
    for value in low..=high.min(0x7F) {
        set.insert(lead(value));
    }
    if high >= 0x80 {
        // Lead bytes are consecutive here; `insert` drops the continuation
        // bytes, which this range does not reach anyway.
        for byte in lead(low.max(0x80))..=lead(high) {
            set.insert(byte);
        }
    }
}

impl StartSkip {
    /// The skip of `program`, or `None` if it has none: it is not an
    /// unanchored search, or a position costs more than one constant.
    pub(crate) fn of(program: &Program) -> Option<Self> {
        Self::build(program, SkipMode::Exact)
    }

    /// [`Self::of`]; `mode` matters only for the broken variants of tests.
    ///
    /// One walk of the start closure with an explicit stack, each instruction
    /// once: the VM runs each at most once at a position, too. Each class is
    /// read once as well. Copies of a set share one class, so the compile
    /// budgets count its ranges once however many instructions name it, and
    /// reading them for each of those would be work no budget sees.
    pub(crate) fn build(program: &Program, mode: SkipMode) -> Option<Self> {
        #[cfg(not(test))]
        let _ = mode;
        // Only `search` starts a thread at more than one position.
        if program.extent != Extent::Search {
            return None;
        }
        let mut lead_set = LeadSet::default();
        let mut per_position = 0_u64;
        let mut threads = 0_usize;
        let mut visited = vec![false; program.insts.len()];
        // Bit per class: are its lead bytes in the set already?
        let mut inserted = vec![false; program.classes.len()];
        #[cfg(test)]
        let mut ranges_inserted = 0_u64;
        let mut stack = vec![0_usize];
        while let Some(pc) = stack.pop() {
            let seen = visited.get_mut(pc)?;
            if std::mem::replace(seen, true) {
                continue;
            }
            let inst = *program.insts.get(pc)?;
            // Exhaustive **on purpose**: a new instruction does not compile
            // until someone has decided whether a position that runs it still
            // costs a constant. There is no wildcard arm; do not add one.
            match inst {
                Inst::Jmp(target) => stack.push(target),
                Inst::Split(first, second) => {
                    stack.push(first);
                    stack.push(second);
                }
                Inst::Save(_) => stack.push(pc + 1),
                Inst::Char(c) => {
                    threads += 1;
                    lead_set.insert(lead(u32::from(c)));
                }
                Inst::Class(class) => {
                    // A thread and its charge for every instruction; the
                    // ranges for the first one only, a set being a union.
                    threads += 1;
                    let done = std::mem::replace(inserted.get_mut(class)?, true);
                    #[cfg(test)]
                    let done = done && mode != SkipMode::ReinsertsClasses;
                    if !done {
                        for &(low, high) in program.classes.get(class)?.iter() {
                            insert_range(&mut lead_set, low, high);
                            #[cfg(test)]
                            {
                                ranges_inserted += 1;
                            }
                        }
                    }
                }
                Inst::Switch(table) => {
                    threads += 1;
                    for &(c, _) in program.tables.get(table)?.iter() {
                        lead_set.insert(lead(u32::from(c)));
                    }
                }
                #[cfg(test)]
                Inst::Match if mode == SkipMode::SkipsNullable => {}
                Inst::Match
                | Inst::Assert(_)
                | Inst::Look(_)
                | Inst::Scan(_)
                | Inst::EqualText(..)
                | Inst::Oblige(..) => return None,
                #[cfg(test)]
                Inst::RecallStart => return None,
            }
            // For the instructions that reach here, `thread_cost` is what the
            // VM charges: for a waiting one when it is tested, for the others
            // when they run.
            per_position = per_position.checked_add(program.thread_cost(inst))?;
        }
        #[cfg(test)]
        if mode == SkipMode::MissingLead {
            lead_set.forget_highest();
        }
        lead_set.classify();
        #[cfg(test)]
        if mode == SkipMode::Scanner(Fault::DropsRun) {
            lead_set.drop_a_range();
        }
        // The VM divides by it.
        (per_position > 0).then_some(Self {
            lead: lead_set,
            per_position,
            threads,
            #[cfg(test)]
            ranges_inserted,
        })
    }
}

/// Every route to a consuming instruction or Match must first pass a
/// start-of-text assertion. Other zero-width tests may refuse more routes;
/// ignoring their conditions only makes this analysis more conservative.
/// Each instruction is inspected once; the walk is bounded by program size.
pub(crate) fn requires_text_start(program: &Program) -> bool {
    use crate::program::Assertion;
    let mut seen = vec![false; program.insts.len()];
    let mut open = vec![0_usize];
    let mut found_start = false;
    while let Some(pc) = open.pop() {
        let Some(visited) = seen.get_mut(pc) else {
            return false;
        };
        if std::mem::replace(visited, true) {
            continue;
        }
        match program.insts[pc] {
            Inst::Assert(Assertion::StartOfText) => found_start = true,
            Inst::Jmp(target) => open.push(target),
            Inst::Split(a, b) => {
                open.push(a);
                open.push(b);
            }
            Inst::Save(_) | Inst::Assert(_) => open.push(pc + 1),
            Inst::Look(index) => open.push(program.looks[index].exit),
            Inst::Char(_)
            | Inst::Class(_)
            | Inst::Switch(_)
            | Inst::Scan(_)
            | Inst::EqualText(..)
            | Inst::Oblige(..)
            | Inst::Match => return false,
            #[cfg(test)]
            Inst::RecallStart => return false,
        }
    }
    found_start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_is_the_first_byte_of_utf8_at_every_edge() {
        for value in [
            0, 0x7F, 0x80, 0x7FF, 0x800, 0xD7FF, 0xE000, 0xFFFF, 0x1_0000, 0x10_FFFF,
        ] {
            let c = char::from_u32(value).unwrap();
            let mut buffer = [0; 4];
            assert_eq!(
                lead(value),
                c.encode_utf8(&mut buffer).as_bytes()[0],
                "{c:?}"
            );
        }
    }

    /// Every scalar of a range has its lead byte in the set.
    #[test]
    fn a_range_holds_every_lead_byte_of_its_scalars() {
        for (low, high) in [
            (0x61, 0x62),
            (0x7E, 0xE9),
            (0x7FF, 0x800),
            (0xFFFF, 0x1_0001),
        ] {
            let mut set = LeadSet::default();
            insert_range(&mut set, low, high);
            for c in (low..=high).filter_map(char::from_u32) {
                assert!(
                    set.contains(lead(u32::from(c))),
                    "{c:?} of {low:x}..{high:x}"
                );
            }
        }
    }
}
