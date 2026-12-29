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
use crate::scan::Stops;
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
    WordBoundary,
    NotWordBoundary,
}

impl Assertion {
    /// The ranges of the word set, which the meter charges for.
    const WORD_RANGES: u64 = 4;

    pub(crate) fn cost(self) -> u64 {
        match self {
            Self::WordBoundary | Self::NotWordBoundary => 1 + Self::WORD_RANGES,
            _ => 1,
        }
    }
}

/// Is `b` a word character? SafeX's set is ASCII, so the byte next to a
/// position answers for the character there: a byte of a longer character is
/// never one.
pub(crate) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// One `after` / `before` window. Its code follows its instruction and ends
/// with `Match`, at `exit - 1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    pub behind: bool,
    pub negated: bool,
    /// Where the thread goes on when the test holds.
    pub exit: usize,
    /// The longest text the code matches, in characters.
    pub chars: u32,
    /// The most one test can cost: `1 + (chars + 1) × weight of the code`.
    pub cost: u64,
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
    /// `text up to` table `i`: go on, consuming nothing, if a stop begins
    /// here; otherwise consume one scalar and stay.
    Scan(usize),
    /// `after` / `before` window `i`: a zero-width test.
    Look(usize),
    /// `the same text as`: consume exactly the text between the capture slots
    /// `slot` and `slot + 1`, one scalar at a time, which the compiler bounds
    /// at `bound` characters. A thread here also holds how far it has read.
    EqualText(usize, u32),
    /// Only in the program the ambiguity check reads ([`crate::lower::Form`]),
    /// never in one the VM runs: "a stop of table `i` begins here", where its
    /// automaton is in state `q`. The check carries it forward until the text
    /// settles it.
    Oblige(usize, u32),
    /// A test-only opcode whose answer depends on what the thread captured:
    /// continue only if the scalar just before the position is the one at the
    /// offset in slot 0, further on. A small opcode that reads captures, for
    /// the regression test of the memo's gate.
    #[cfg(test)]
    RecallStart,
    Match,
}

impl Inst {
    /// The opcode's name, for explicit inspection and execution traces.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Inst::Char(_) => "Char",
            Inst::Class(_) => "Class",
            Inst::Assert(_) => "Assert",
            Inst::Save(_) => "Save",
            Inst::Split(..) => "Split",
            Inst::Jmp(_) => "Jmp",
            Inst::Switch(_) => "Switch",
            Inst::Scan(_) => "Scan",
            Inst::Look(_) => "Look",
            Inst::EqualText(..) => "EqualText",
            Inst::Oblige(..) => "Oblige",
            #[cfg(test)]
            Inst::RecallStart => "RecallStart",
            Inst::Match => "Match",
        }
    }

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
            // Where the next stop begins is a fact about the text alone.
            | Inst::Scan(_)
            // A window is a fact about the text next to the position.
            | Inst::Look(_)
            | Inst::Match => true,
            // Reads what the thread captured.
            Inst::EqualText(..) => false,
            // Never run by the VM.
            Inst::Oblige(..) => false,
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
    /// For each `Scan`: the automaton of its stops.
    pub scans: Vec<Stops>,
    /// For each `Look`.
    pub looks: Vec<Look>,
    /// May this program hold `Oblige`? Only the ambiguity check's may.
    pub obliging: bool,
    pub slot_count: usize,
    /// Does the program hold an `EqualText`? Then what a thread can still do
    /// depends on its captures, and each line is searched from one start.
    pub history: bool,
    /// The captures whose value is trimmed when a search ends.
    pub trimmed: Vec<usize>,
}

impl Program {
    /// The metered cost an instruction adds to `P`.
    ///
    /// `EqualText` has the factor `K`, its length bound: that many threads,
    /// one for each distance read, can stand at it at once, each costing one.
    pub(crate) fn weight(&self, inst: Inst) -> u64 {
        match inst {
            Inst::EqualText(_, bound) => u64::from(bound.max(1)),
            _ => self.base_weight(inst),
        }
    }

    fn base_weight(&self, inst: Inst) -> u64 {
        match inst {
            Inst::Class(i) => 1 + self.classes.get(i).map_or(0, |c| c.len() as u64),
            Inst::Save(_) => 1 + self.slot_count as u64,
            Inst::Switch(i) => {
                let entries = self.tables.get(i).map_or(0, |t| t.len());
                1 + u64::from(usize::BITS - entries.leading_zeros())
            }
            // Per position: running the thread, and one step of the
            // automaton that answers it.
            Inst::Scan(i) => 1 + self.scans.get(i).map_or(0, Stops::step_cost),
            Inst::Look(i) => self.looks.get(i).map_or(1, |l| l.cost),
            Inst::Assert(a) => a.cost(),
            _ => 1,
        }
    }

    /// What executing a thread at `inst` costs. It is [`Self::weight`] except
    /// for `Scan`, whose automaton is charged where it reads.
    pub(crate) fn thread_cost(&self, inst: Inst) -> u64 {
        match inst {
            // A window is charged as it runs, like a scan.
            Inst::Scan(_) | Inst::Look(_) => 1,
            // One scalar compared, charged before it is.
            Inst::EqualText(..) => 1,
            _ => self.weight(inst),
        }
    }

    /// `P`, the weighted program size of SAFEX00. A trimmed capture weighs one:
    /// it reads at most `N + 1` characters of each search.
    pub(crate) fn weighted_size(&self) -> u64 {
        self.insts
            .iter()
            .fold(self.trimmed.len() as u64, |sum, &i| {
                sum.saturating_add(self.weight(i))
            })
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
        let scans: u64 = self.scans.iter().map(Stops::bytes).sum();
        let looks = std::mem::size_of_val(&*self.looks);
        let trimmed = std::mem::size_of_val(&*self.trimmed);
        (insts + classes + tables + looks + trimmed) as u64 + scans
    }

    /// Instructions of the longest window's code.
    pub(crate) fn longest_look(&self) -> usize {
        self.insts
            .iter()
            .enumerate()
            .filter_map(|(pc, &inst)| match inst {
                Inst::Look(i) => Some(self.looks.get(i)?.exit.saturating_sub(pc + 1)),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    /// The cost of one test of the window whose instruction is at `pc`.
    /// `None` if it does not fit a `u64`: no step budget covers it, so
    /// [`Self::validate`] refuses the program.
    pub(crate) fn look_cost(&self, pc: usize, exit: usize, chars: u32) -> Option<u64> {
        self.insts
            .get(pc + 1..exit)
            .unwrap_or(&[])
            .iter()
            .try_fold(0_u64, |sum, &i| sum.checked_add(self.weight(i)))?
            .checked_mul(u64::from(chars) + 1)?
            .checked_add(1)
    }

    /// Is window `i`, at `pc`, one that the VM can run: code of its own that
    /// only reads, tests and branches within itself, ending with `Match`?
    fn look_is_well_formed(&self, pc: usize, i: usize, limits: &Limits) -> bool {
        let Some(look) = self.looks.get(i) else {
            return false;
        };
        let code = pc + 1..look.exit;
        look.exit > pc + 1
            && look.exit < self.insts.len()
            && look.chars <= limits.max_context_chars
            && self.insts[look.exit - 1] == Inst::Match
            && Some(look.cost) == self.look_cost(pc, look.exit, look.chars)
            && code.clone().all(|at| match self.insts[at] {
                Inst::Char(_) | Inst::Assert(_) => true,
                Inst::Match => at + 1 == look.exit,
                Inst::Class(c) => c < self.classes.len(),
                Inst::Jmp(t) => code.contains(&t),
                Inst::Split(a, b) => code.contains(&a) && code.contains(&b),
                _ => false,
            })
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
        // One unit per instruction, class range, table entry and automaton
        // entry, plus the header.
        let ranges: u64 = self
            .classes
            .iter()
            .map(|c| c.len() as u64)
            .chain(self.tables.iter().map(|t| t.len() as u64))
            .chain(self.scans.iter().map(|s| s.table.len() as u64))
            .sum();
        let work = (len as u64)
            .checked_add(ranges)
            .and_then(|n| n.checked_add(1));
        if work.is_none_or(|work| work > limits.max_compile_steps) {
            return limit("program validation exceeds the compile budget");
        }
        if self.bytes() > limits.max_program_bytes {
            return limit("the program is too large in bytes");
        }
        if !self.slot_count.is_multiple_of(2) || self.slot_count > limits.max_capture_slots {
            return bad("capture slot count is invalid");
        }
        if self.trimmed.iter().any(|&i| i >= self.slot_count / 2) {
            return bad("a trimmed capture is not recorded");
        }
        if !self.classes.iter().all(|c| canonical_ranges(c)) {
            return bad("a class table is not canonical");
        }
        let sorted = |t: &[(char, u32)]| {
            !t.is_empty()
                && t.windows(2).all(|w| w[0].0 < w[1].0)
                && t.iter().all(|&(_, to)| (to as usize) < len)
        };
        if !self.scans.iter().all(Stops::well_formed) {
            return bad("a scan automaton is malformed");
        }
        if !self.tables.iter().all(|t| sorted(t)) {
            return bad("a switch table is empty, unsorted or leads outside");
        }
        if self.insts.last() != Some(&Inst::Match) {
            return bad("the program does not end in Match");
        }
        if self.history != self.insts.iter().any(|i| matches!(i, Inst::EqualText(..))) {
            return bad("the history flag does not match the instructions");
        }
        let mut saved = vec![false; self.slot_count];
        // The `Match` that ends each window's code.
        let mut window_ends = vec![false; len];
        for look in &self.looks {
            if let Some(end) = look
                .exit
                .checked_sub(1)
                .and_then(|i| window_ends.get_mut(i))
            {
                *end = true;
            }
        }
        for (pc, &inst) in self.insts.iter().enumerate() {
            match inst {
                Inst::Split(a, b) if a >= len || b >= len => return bad("split target outside"),
                Inst::Jmp(t) if t >= len => return bad("jump target outside"),
                Inst::Switch(i) if i >= self.tables.len() => return bad("no such switch table"),
                Inst::Class(i) if i >= self.classes.len() => return bad("no such class"),
                Inst::Scan(i) if i >= self.scans.len() => return bad("no such scan"),
                // Before the shape: a cost that does not fit is over every
                // step budget, which is a limit and not a compiler bug.
                Inst::Look(i)
                    if self.looks.get(i).is_some_and(|look| {
                        look.exit > pc && self.look_cost(pc, look.exit, look.chars).is_none()
                    }) =>
                {
                    return limit("one test of a window costs more than any step budget")
                }
                Inst::Look(i) if !self.look_is_well_formed(pc, i, limits) => {
                    return bad("a window is malformed")
                }
                Inst::Oblige(i, q)
                    if !self.obliging
                        || self.scans.get(i).is_none_or(|s| q as usize >= s.ends.len()) =>
                {
                    return bad("an obligation where there can be none")
                }
                Inst::Save(s) => match saved.get_mut(s) {
                    Some(flag) => *flag = true,
                    None => return bad("no such capture slot"),
                },
                Inst::Match if pc + 1 != len && !window_ends[pc] => {
                    return bad("Match before the end")
                }
                _ => {}
            }
        }
        // What `EqualText` reads must be a capture the program records, and
        // its bound within the limit.
        for &inst in &self.insts {
            if let Inst::EqualText(slot, bound) = inst {
                let recorded = slot % 2 == 0
                    && saved.get(slot) == Some(&true)
                    && slot.checked_add(1).and_then(|s| saved.get(s)) == Some(&true);
                if !recorded || bound > limits.max_same_text_length {
                    return bad("an equality reads no capture, or too long a one");
                }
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
            scans: Vec::new(),
            looks: Vec::new(),
            obliging: false,
            slot_count: 0,
            history: false,
            trimmed: Vec::new(),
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
    fn rejects_a_malformed_comparison() {
        let mut good = program(vec![
            Inst::Save(0),
            Inst::Save(1),
            Inst::EqualText(0, 4),
            Inst::Match,
        ]);
        good.slot_count = 2;
        good.history = true;
        let limits = Limits::default();
        good.validate(&limits).unwrap();
        assert!(!good.memo_admissible());
        let mut no_flag = good.clone();
        no_flag.history = false;
        invalid(no_flag);
        let mut flag_only = program(vec![Inst::Match]);
        flag_only.history = true;
        invalid(flag_only);
        for bad in [
            Inst::EqualText(1, 4),
            Inst::EqualText(2, 4),
            Inst::EqualText(usize::MAX - 1, 4),
            Inst::EqualText(0, limits.max_same_text_length + 1),
        ] {
            let mut p = good.clone();
            p.insts[2] = bad;
            invalid(p);
        }
        let mut unsaved = good.clone();
        unsaved.insts.drain(0..2);
        invalid(unsaved);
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
        invalid(program(vec![Inst::Scan(0), Inst::Match]));
        let stops = Stops::build(&["ab".to_owned()]).unwrap();
        let mut scan = program(vec![Inst::Scan(0), Inst::Match]);
        scan.scans = vec![stops.clone()];
        scan.validate(&Limits::default()).unwrap();
        let mut ragged = scan.clone();
        ragged.scans[0].table.pop();
        invalid(ragged);
        let mut outside = scan.clone();
        outside.scans[0].table[0] = 99;
        invalid(outside);
        let mut oblige = program(vec![Inst::Oblige(0, 0), Inst::Match]);
        oblige.scans = vec![stops];
        invalid(oblige.clone());
        oblige.obliging = true;
        oblige.validate(&Limits::default()).unwrap();
        oblige.insts[0] = Inst::Oblige(0, 3);
        invalid(oblige);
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

    /// A window whose test costs more than a `u64` is over every step budget,
    /// a budget of `u64::MAX` included: a limit, not a compiler bug. No
    /// lowered pattern that fits in memory gets there, so the program is
    /// written by hand.
    #[test]
    fn a_window_cost_past_u64_is_a_compile_limit() {
        let mut p = program(vec![
            Inst::Look(0),
            Inst::EqualText(0, u32::MAX),
            Inst::Match,
            Inst::Match,
        ]);
        p.looks = vec![Look {
            behind: false,
            negated: false,
            exit: 3,
            chars: u32::MAX,
            cost: u64::MAX,
        }];
        p.history = true;
        assert_eq!(p.look_cost(0, 3, u32::MAX), None);
        let limits = Limits {
            max_context_chars: u32::MAX,
            ..Limits::default()
        };
        assert_eq!(id_of(&p, limits), DiagnosticId::CompileLimit);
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
