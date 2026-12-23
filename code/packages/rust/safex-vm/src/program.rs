//! # Instructions, and the program validator (SAFEX21 §5.1, §6)
//!
//! A program is a flat list. A *thread* is a position in that list plus what
//! it remembers. Only `Char`, `Class` and `Switch` consume input; everything else is
//! done "between characters".
//!
//! | Instruction | Meaning | Weight in `P` |
//! |---|---|---|
//! | `Char c` | consume exactly `c`, go to the next instruction | 1 |
//! | `Class i` | consume one scalar in class `i` | 1 + its ranges |
//! | `Assert k` | continue only if the position test `k` holds | 1 |
//! | `Save s` | remember the current offset in slot `s` | 1 + slot count |
//! | `Split a b` | become two threads; `a` has priority | 1 |
//! | `Jmp t` | go to `t` | 1 |
//! | `Switch i` | consume one scalar and go where table `i` sends it, or die | 1 + the bits of the table's length (a binary search) |
//! | `Match` | this thread has matched | 1 |
//!
//! For example, `a(b|c)*` searched for anywhere lowers to:
//!
//! ```text
//! 0: Char 'a'
//! 1: Split 2 7      enter the loop, or leave it
//! 2: Split 3 5      branch b, or branch c
//! 3: Char 'b'
//! 4: Jmp 6
//! 5: Char 'c'
//! 6: Jmp 1
//! 7: Match
//! ```
//!
//! ## Why validate a program the compiler just built
//!
//! It is the last line of defence: a compiler bug becomes a typed
//! `SFX-INT-001` instead of an out-of-bounds index or a silently wrong scope.
//! It checks structure and payloads only.

use crate::error::{CompileError, DiagnosticId};
use crate::ir::{Extent, Policies};
use crate::limits::Limits;
use crate::validate::canonical_ranges;

/// The only instruction-set version.
pub(crate) const ISA_VERSION: u32 = 1;

/// The closed assertion set of M1 (safex line family).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Assertion {
    StartOfText,
    EndOfText,
    StartOfLine,
    EndOfLine,
}

/// One instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Inst {
    Char(char),
    Class(usize),
    Assert(Assertion),
    Save(usize),
    Split(usize, usize),
    Jmp(usize),
    /// The multiway branch of a keyword trie ([`crate::trie`]).
    Switch(usize),
    /// A test-only opcode whose answer depends on what the thread captured:
    /// continue only if the scalar just before the position is the one at the
    /// offset in slot 0, further on. It stands for every future opcode of that
    /// kind (`EqualText`) in the regression test of the memo's gate.
    #[cfg(test)]
    RecallStart,
    Match,
}

impl Inst {
    /// Does what a thread can still do at this instruction depend **only** on
    /// the instruction and the position (and the fixed text)?
    ///
    /// The memo of dead states ([`crate::memo`]) is built on that premise.
    /// The `match` is exhaustive **on purpose**: a new opcode does not compile
    /// until someone has decided here, and one that reads captures, counters
    /// or anything else a thread carries must answer `false`.
    pub(crate) fn history_independent(self) -> bool {
        match self {
            // `Save` writes history; nothing here reads it.
            Inst::Char(_)
            | Inst::Class(_)
            | Inst::Assert(_)
            | Inst::Save(_)
            | Inst::Split(..)
            | Inst::Jmp(_)
            | Inst::Switch(_)
            | Inst::Match => true,
            #[cfg(test)]
            Inst::RecallStart => false,
        }
    }
}

/// Do all instruction indices of a program of `length` fit in 32 bits?
fn counters_fit(length: usize) -> bool {
    u32::try_from(length).is_ok()
}

/// A lowered program and its header. Never serialized, never loaded from
/// outside this crate.
#[derive(Clone, Debug)]
pub(crate) struct Program {
    pub version: u32,
    pub extent: Extent,
    pub policies: Policies,
    pub insts: Vec<Inst>,
    pub classes: Vec<Box<[(u32, u32)]>>,
    /// For each `Switch`: (scalar, target), by scalar.
    pub tables: Vec<Box<[(char, u32)]>>,
    pub slot_count: usize,
}

impl Program {
    /// The metered cost of executing one instruction once.
    pub(crate) fn weight(&self, inst: Inst) -> u64 {
        match inst {
            Inst::Class(i) => 1 + self.classes.get(i).map_or(0, |c| c.len() as u64),
            Inst::Save(_) => 1 + self.slot_count as u64,
            Inst::Switch(i) => {
                let entries = self.tables.get(i).map_or(0, |t| t.len());
                1 + u64::from(usize::BITS - entries.leading_zeros())
            }
            _ => 1,
        }
    }

    /// `P`, the weighted program size of SAFEX00.
    pub(crate) fn weighted_size(&self) -> u64 {
        self.insts
            .iter()
            .fold(0, |sum, &i| sum.saturating_add(self.weight(i)))
    }

    /// May iteration remember dead states while running this program? Only if
    /// every instruction is [`Inst::history_independent`], and every program
    /// counter fits the 32 bits a mark stores.
    pub(crate) fn memo_admissible(&self) -> bool {
        counters_fit(self.insts.len()) && self.insts.iter().all(|i| i.history_independent())
    }

    /// A conservative estimate of the bytes the program owns.
    pub(crate) fn bytes(&self) -> u64 {
        let insts = self.insts.len() * std::mem::size_of::<Inst>();
        let classes: usize = self
            .classes
            .iter()
            .map(|c| std::mem::size_of_val(&**c) + std::mem::size_of::<Box<[(u32, u32)]>>())
            .sum();
        let tables: usize = self
            .tables
            .iter()
            .map(|t| std::mem::size_of_val(&**t) + std::mem::size_of::<Box<[(char, u32)]>>())
            .sum();
        (insts + classes + tables) as u64
    }

    /// Check version, counts, targets, slots, payloads and the extent anchors.
    pub(crate) fn validate(&self, limits: &Limits) -> Result<(), CompileError> {
        if self.version != ISA_VERSION {
            return Err(CompileError::global(
                DiagnosticId::UnknownVersion,
                "unknown instruction-set version",
            ));
        }
        let bad = |why| Err(CompileError::global(DiagnosticId::CompilerInvariant, why));
        let limit = |why| Err(CompileError::global(DiagnosticId::CompileLimit, why));
        let len = self.insts.len();
        if len as u64 > limits.max_instructions {
            return limit("too many instructions");
        }
        // One unit per instruction, class range and table entry, plus the
        // header.
        let ranges: u64 = self
            .classes
            .iter()
            .map(|c| c.len() as u64)
            .chain(self.tables.iter().map(|t| t.len() as u64))
            .sum();
        if (len as u64).saturating_add(ranges).saturating_add(1) > limits.max_compile_steps {
            return limit("program validation exceeds the compile budget");
        }
        if self.bytes() > limits.max_program_bytes {
            return limit("the program is too large in bytes");
        }
        if !self.slot_count.is_multiple_of(2) || self.slot_count > limits.max_capture_slots {
            return bad("capture slot count is invalid");
        }
        if !self.classes.iter().all(|c| canonical_ranges(c)) {
            return bad("a class table is not canonical");
        }
        let sorted = |t: &[(char, u32)]| {
            !t.is_empty()
                && t.windows(2).all(|w| w[0].0 < w[1].0)
                && t.iter().all(|&(_, to)| (to as usize) < len)
        };
        if !self.tables.iter().all(|t| sorted(t)) {
            return bad("a switch table is empty, unsorted or leads outside");
        }
        if self.insts.last() != Some(&Inst::Match) {
            return bad("the program does not end in Match");
        }
        let mut saved = vec![false; self.slot_count];
        for (pc, &inst) in self.insts.iter().enumerate() {
            match inst {
                Inst::Split(a, b) if a >= len || b >= len => return bad("split target outside"),
                Inst::Jmp(t) if t >= len => return bad("jump target outside"),
                Inst::Switch(i) if i >= self.tables.len() => return bad("no such switch table"),
                Inst::Class(i) if i >= self.classes.len() => return bad("no such class"),
                Inst::Save(s) => match saved.get_mut(s) {
                    Some(flag) => *flag = true,
                    None => return bad("no such capture slot"),
                },
                Inst::Match if pc + 1 != len => return bad("Match before the end"),
                _ => {}
            }
        }
        // A capture's two slots are saved together or not at all (a capture
        // under `{0,0}` is never emitted).
        if saved.chunks(2).any(|pair| pair[0] != pair[1]) {
            return bad("a capture has only one of its two slots");
        }
        // The extent must be part of the program.
        let first = self.insts.first().copied();
        let before_match = len.checked_sub(2).map(|i| self.insts[i]);
        let is = |i: Option<Inst>, a| i == Some(Inst::Assert(a));
        let anchored = match self.extent {
            Extent::Search => true,
            Extent::AtStart => is(first, Assertion::StartOfText),
            Extent::WholeText => {
                is(first, Assertion::StartOfText) && is(before_match, Assertion::EndOfText)
            }
            Extent::EachLine(_) => {
                is(first, Assertion::StartOfLine) && is(before_match, Assertion::EndOfLine)
            }
        };
        if !anchored {
            return bad("the extent anchors are missing");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::LineFamily;

    fn program(insts: Vec<Inst>) -> Program {
        Program {
            version: ISA_VERSION,
            extent: Extent::Search,
            policies: Policies::default(),
            insts,
            classes: Vec::new(),
            tables: Vec::new(),
            slot_count: 0,
        }
    }

    fn id_of(p: &Program, limits: Limits) -> DiagnosticId {
        p.validate(&limits).expect_err("must be rejected").id
    }

    fn invalid(p: Program) {
        assert_eq!(
            id_of(&p, Limits::default()),
            DiagnosticId::CompilerInvariant,
            "{p:?}"
        );
    }

    #[test]
    fn accepts_a_minimal_program() {
        assert_eq!(
            program(vec![Inst::Match]).validate(&Limits::default()),
            Ok(())
        );
    }

    #[test]
    fn rejects_bad_targets_slots_classes_and_shape() {
        invalid(program(vec![]));
        invalid(program(vec![Inst::Char('a')]));
        invalid(program(vec![Inst::Match, Inst::Match]));
        invalid(program(vec![Inst::Jmp(9), Inst::Match]));
        invalid(program(vec![Inst::Split(0, 9), Inst::Match]));
        invalid(program(vec![Inst::Split(9, 0), Inst::Match]));
        invalid(program(vec![Inst::Class(0), Inst::Match]));
        invalid(program(vec![Inst::Save(0), Inst::Match]));
        invalid(program(vec![Inst::Switch(0), Inst::Match]));
        for table in [
            vec![],
            vec![('a', 9)],
            vec![('b', 1), ('a', 1)],
            vec![('a', 1), ('a', 1)],
        ] {
            let mut bad = program(vec![Inst::Switch(0), Inst::Match]);
            bad.tables = vec![table.into_boxed_slice()];
            invalid(bad);
        }

        let mut odd = program(vec![Inst::Match]);
        odd.slot_count = 1;
        invalid(odd);
        let mut half = program(vec![Inst::Save(0), Inst::Match]);
        half.slot_count = 2;
        invalid(half);
        let mut class = program(vec![Inst::Class(0), Inst::Match]);
        class.classes = vec![vec![(5, 1)].into_boxed_slice()];
        invalid(class);
    }

    #[test]
    fn rejects_missing_extent_anchors() {
        for extent in [
            Extent::WholeText,
            Extent::AtStart,
            Extent::EachLine(LineFamily::Safex),
        ] {
            let mut p = program(vec![Inst::Char('a'), Inst::Match]);
            p.extent = extent;
            invalid(p);
        }
    }

    #[test]
    fn rejects_unknown_version() {
        let mut p = program(vec![Inst::Match]);
        p.version = 2;
        assert_eq!(id_of(&p, Limits::default()), DiagnosticId::UnknownVersion);
    }

    #[test]
    fn enforces_compile_budgets_on_the_program() {
        let p = program(vec![Inst::Char('a'), Inst::Match]);
        let base = Limits::default();
        for limits in [
            Limits {
                max_instructions: 1,
                ..base
            },
            Limits {
                max_compile_steps: 2,
                ..base
            },
            Limits {
                max_program_bytes: 1,
                ..base
            },
        ] {
            assert_eq!(id_of(&p, limits), DiagnosticId::CompileLimit);
        }
    }

    #[test]
    fn a_switch_weighs_its_binary_search() {
        for (entries, weight) in [(2, 3), (3, 3), (4, 4), (26, 6)] {
            let mut p = program(vec![Inst::Switch(0), Inst::Match]);
            let table: Vec<(char, u32)> = ('a'..='z').take(entries).map(|c| (c, 1)).collect();
            p.tables = vec![table.into_boxed_slice()];
            assert_eq!(p.weight(Inst::Switch(0)), weight, "{entries}");
            p.validate(&Limits::default()).unwrap();
        }
    }

    #[test]
    fn the_memo_needs_history_independent_instructions_and_32_bit_counters() {
        let plain = program(vec![Inst::Char('a'), Inst::Save(0), Inst::Match]);
        assert!(plain.memo_admissible());
        let recall = program(vec![Inst::Char('a'), Inst::RecallStart, Inst::Match]);
        assert!(!recall.memo_admissible());
        assert!(counters_fit(u32::MAX as usize));
        #[cfg(target_pointer_width = "64")]
        assert!(!counters_fit(u32::MAX as usize + 1));
    }

    #[test]
    fn weights_follow_the_spec_table() {
        let mut p = program(vec![Inst::Class(0), Inst::Save(0), Inst::Match]);
        p.classes = vec![vec![(1, 2), (5, 6)].into_boxed_slice()];
        p.slot_count = 2;
        assert_eq!(p.weighted_size(), 3 + 3 + 1);
    }
}
