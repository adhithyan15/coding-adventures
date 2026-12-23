//! # Compiler + Pike VM — the linear-time matching core
//!
//! The parsed [`Ast`](crate::ast::Ast) is compiled into a flat list of
//! instructions (a tiny bytecode), which the **Pike VM** then executes. The Pike
//! VM is a Thompson-NFA simulation: instead of backtracking (which can take
//! exponential time on adversarial patterns — a denial-of-service risk), it
//! advances *all* possible matches through the input in lockstep, one character
//! at a time, so matching is always **O(pattern × input)**. It resolves
//! ambiguity with *leftmost-first* priority (greedy quantifiers prefer to match
//! more), matching the behaviour of the `regex` crate for the patterns this
//! engine targets.
//!
//! Four run modes share one compiled program: `is_match` (bare-pc threads),
//! `find` (threads carry the match start), [`Scan`] (every non-overlapping match
//! in one pass) and `captures` (threads carry a copy-on-write slot vector). The
//! `Save` instructions the capture groups compile to are epsilon no-ops in all
//! but the last.
//!
//! ## What matching costs
//!
//! At each position of the text, at most one thread can sit on each instruction,
//! so a run does at most (program size x text length) *thread steps*. That is
//! linear in the text, but the product can still be huge: `(?:a?){60000}b` has
//! 180,000 instructions, nearly all of them alive on a run of `a`s, so 2,000
//! characters cost 360 million steps. Each run is therefore generic over a
//! [`Meter`], which counts the work and may stop it. The infallible methods use
//! [`Unmetered`], whose charges compile to nothing.

use crate::ast::{Assertion, Ast, ClassRange, Flags, ParseError};
use crate::scalar::scalar_range_relation;
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// Where a run reports its work. `charge` returning an error stops the run, which
/// then answers with that error: a run that was stopped never reports "no match".
pub(crate) trait Meter {
    /// Why a run was stopped. [`Infallible`] for a meter that never stops one.
    type Stop;
    fn charge(&mut self, units: usize) -> Result<(), Self::Stop>;
}

/// The meter of the infallible `Regex` methods: it counts nothing.
pub(crate) struct Unmetered;

impl Meter for Unmetered {
    type Stop = Infallible;
    #[inline]
    fn charge(&mut self, _units: usize) -> Result<(), Infallible> {
        Ok(())
    }
}

/// Work units charged for copying one capture slot.
///
/// The charge bounds memory as well as time. A slot is an `Option<usize>`, 16
/// bytes on a 64-bit target, and a copy of it costs 4 units, so
/// 16 bytes / 4 units = at most 4 bytes of copied slot vectors for each unit of
/// the limit: 400 MB even if all of the default 100,000,000 units went on
/// copies that stayed alive at once.
const UNITS_PER_COPIED_SLOT: usize = 4;

/// A character class as an instruction holds it: the range table is shared.
///
/// ## Why sharing matters
///
/// `x{n}` compiles to `n` copies of `x`'s instructions. If each copy owned the
/// table, memory would be *copies x ranges*, while the program-size cap counts
/// only *copies*. For `\p{Alphabetic}{100000}`, about 750 ranges of 8 bytes:
///
/// ```text
///   copied:  100,000 x (750 x 8 B)         = about 600 MB
///   shared:  750 x 8 B + 100,000 x 24 B    = about 2.4 MB
/// ```
///
/// ## Why sharing is safe
///
/// A table is read-only from the moment it is built: the VM only binary- or
/// linear-searches it, and no instruction ever writes to it. So a thousand
/// instructions reading one table behave exactly like a thousand private
/// copies. What may differ between copies, `negated` and the case-folding flag,
/// is stored in the instruction. `Arc` rather than `Rc` keeps [`Program`]
/// `Send + Sync`, which a `static` regex needs.
#[derive(Debug, Clone)]
struct SharedClass {
    negated: bool,
    ranges: Arc<[ClassRange]>,
}

/// One VM instruction.
#[derive(Debug, Clone)]
enum Inst {
    /// Consume one input character equal to `char`, ignoring case if the
    /// `bool` is set.
    Char(char, bool),
    /// Consume any one character (`.`); matches `\n` only if `dot_all`.
    Any { dot_all: bool },
    /// Consume one character that is a member of the class, ignoring case if the
    /// `bool` is set.
    Class(SharedClass, bool),
    /// Zero-width assertion.
    Assert(Assertion),
    /// Continue at both targets, `a` before `b` in priority order.
    Split(usize, usize),
    /// Continue at `target`.
    Jmp(usize),
    /// Record the current input position into capture slot `n` (zero-width). Slots
    /// `0`/`1` are the overall match start/end; group `g` uses `2g`/`2g+1`. Only the
    /// `captures` run acts on it; `is_match`/`find` treat it as an epsilon no-op.
    Save(usize),
    /// A successful match.
    Match,
}

/// A compiled regular expression program.
#[derive(Debug, Clone)]
pub struct Program {
    insts: Vec<Inst>,
    /// Unicode mode — whether `\b` word boundaries use the Unicode word set.
    /// (`\d\w\s` classes are already baked into instructions at parse time.)
    unicode: bool,
    /// True when every match must begin at the start of the input (`^…` or
    /// `\A…`), so the unanchored scan can stop seeding start threads past
    /// position 0. A multi-line `^` is a different assertion
    /// ([`Assertion::StartLine`]) and never sets this: it can match after any
    /// `\n`.
    anchored_start: bool,
    /// Number of capture slots = `2 * (group_count + 1)` (slots `0`/`1` are the
    /// overall match; each group `g` adds `2g`/`2g+1`). The `captures` run allocates
    /// a slot vector of this length per thread.
    slot_count: usize,
}

/// The maximum number of capturing groups. Each group adds two slots to every
/// live thread's capture vector, so a pattern with a huge number of groups would
/// make the `captures` run's per-thread state (and its copy-on-write clones)
/// enormous — a denial-of-service. A cap far above any real pattern (Engram's
/// media-tag regex has 3) bounds it; over-limit patterns are rejected at compile.
pub(crate) const MAX_GROUPS: usize = 1_000;

/// Compile an AST into a [`Program`]. `group_count` is the number of capturing
/// groups; `flags` carries the program-wide case-insensitivity and dot-all
/// (scoped changes are in the AST as [`Ast::Flagged`]). `max_insts` caps the
/// program size (a pattern that would exceed it is rejected).
pub fn compile(
    ast: &Ast,
    group_count: usize,
    flags: Flags,
    max_insts: usize,
) -> Result<Program, ParseError> {
    let anchored_start = anchor_after_group_limit(ast, group_count, starts_with_start_anchor)
        .map_err(StaticCompileError::into_parse_error)?;
    compile_with_anchor_static(ast, group_count, flags, max_insts, anchored_start)
        .map_err(StaticCompileError::into_parse_error)
}

fn anchor_after_group_limit(
    ast: &Ast,
    group_count: usize,
    derive_anchor: impl FnOnce(&Ast) -> bool,
) -> Result<bool, StaticCompileError> {
    if group_count > MAX_GROUPS {
        return Err(StaticCompileError::TooManyGroups);
    }
    Ok(derive_anchor(ast))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticCompileError {
    TooManyGroups,
    TooManyInstructions { limit: usize },
}

impl StaticCompileError {
    fn into_parse_error(self) -> ParseError {
        match self {
            Self::TooManyGroups => ParseError(format!("too many capture groups (> {MAX_GROUPS})")),
            Self::TooManyInstructions { limit } => ParseError(format!(
                "compiled program too large (> {limit} instructions)"
            )),
        }
    }
}

fn compile_with_anchor_static(
    ast: &Ast,
    group_count: usize,
    flags: Flags,
    max_insts: usize,
    anchored_start: bool,
) -> Result<Program, StaticCompileError> {
    if group_count > MAX_GROUPS {
        return Err(StaticCompileError::TooManyGroups);
    }
    let mut c = Compiler {
        insts: Vec::new(),
        dot_all: flags.dot_matches_new_line,
        fold: flags.case_insensitive,
        cap: max_insts,
    };
    // Bracket the whole program with the overall-match saves (slots 0/1). These are
    // epsilon no-ops for `is_match`/`find`; only `captures` records them.
    c.insts.push(Inst::Save(0));
    c.emit(ast);
    c.insts.push(Inst::Save(1));
    c.insts.push(Inst::Match);
    if c.insts.len() > c.cap {
        return Err(StaticCompileError::TooManyInstructions { limit: max_insts });
    }
    Ok(Program {
        insts: c.insts,
        unicode: flags.unicode,
        anchored_start,
        slot_count: 2 * (group_count + 1),
    })
}

/// Checked-profile compilation. The caller has already charged source parsing
/// and program storage; here we charge an expansion-aware upper bound for AST
/// visits, repetition copies, and emitted instructions before running the legacy
/// emitter. The bound is finite even for nullable repeats with zero instructions.
pub(crate) fn compile_checked(
    ast: &Ast,
    group_count: usize,
    flags: Flags,
    max_compile_steps: usize,
    max_insts: usize,
) -> Result<Program, CheckedCompileError> {
    let instructions = checked_instruction_count(ast)
        .map_err(|_| CheckedCompileError::Instructions)?
        .checked_add(3)
        .ok_or(CheckedCompileError::Instructions)?;
    if instructions > max_insts {
        return Err(CheckedCompileError::Instructions);
    }
    let emitter_work = checked_compile_work(ast)
        .map_err(|_| CheckedCompileError::CompileSteps)?
        .checked_add(3)
        .ok_or(CheckedCompileError::CompileSteps)?;
    let pre_range_work = emitter_work
        .checked_add(instructions)
        .and_then(|work| work.checked_add(1))
        .ok_or(CheckedCompileError::CompileSteps)?;
    if pre_range_work > max_compile_steps {
        return Err(CheckedCompileError::CompileSteps);
    }
    let mut remaining_range_summary_visits = max_compile_steps - pre_range_work;
    let (ranges, range_summary_ast_visits) =
        checked_emitted_range_summary(ast, &mut remaining_range_summary_visits)
            .ok_or(CheckedCompileError::CompileSteps)?;
    let work = pre_range_work
        .checked_add(range_summary_ast_visits)
        .and_then(|work| work.checked_add(ranges))
        .ok_or(CheckedCompileError::CompileSteps)?;
    if work > max_compile_steps {
        return Err(CheckedCompileError::CompileSteps);
    }
    let expected_slots = group_count
        .checked_add(1)
        .and_then(|count| count.checked_mul(2))
        .ok_or(CheckedCompileError::CompileSteps)?;
    let expected_anchored_start = starts_with_start_anchor(ast);
    let program =
        compile_with_anchor_static(ast, group_count, flags, max_insts, expected_anchored_start)
            .map_err(map_checked_emit_error)?;
    validate_checked_program(
        &program,
        instructions,
        ranges,
        expected_slots,
        expected_anchored_start,
    )
    .map_err(|_| CheckedCompileError::Invariant)?;
    Ok(program)
}

fn map_checked_emit_error(_error: StaticCompileError) -> CheckedCompileError {
    CheckedCompileError::Invariant
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckedCompileError {
    Instructions,
    CompileSteps,
    Invariant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProgramInvariant {
    TooShort,
    EntryWrapper,
    ExitWrapper,
    MatchWrapper,
    InstructionCount,
    RangeCount,
    JumpTarget,
    SplitTarget,
    Fallthrough,
    SlotCount,
    SaveSlot,
    EmptyClass,
    ClassRangeOrder,
    UnsupportedAssertion,
    CaseInsensitive,
    UnicodeMode,
    DotAll,
    AnchoredStart,
}

/// Return the expanded class-range count and exact AST visits used to derive it.
/// Every source-tree node is visited once, even below a zero-copy repeat.
fn checked_emitted_range_summary(
    ast: &Ast,
    remaining_visits: &mut usize,
) -> Option<(usize, usize)> {
    *remaining_visits = remaining_visits.checked_sub(1)?;
    let (ranges, ast_visits) = match ast {
        Ast::Class(class) => (class.ranges.len(), 1),
        Ast::Concat(nodes) | Ast::Alternate(nodes) => {
            let mut total_ranges = 0usize;
            let mut total_visits = 1usize;
            for node in nodes {
                let (ranges, visits) = checked_emitted_range_summary(node, remaining_visits)?;
                total_ranges = total_ranges.checked_add(ranges)?;
                total_visits = total_visits.checked_add(visits)?;
            }
            (total_ranges, total_visits)
        }
        Ast::Group { inner, .. } | Ast::Flagged { inner, .. } => {
            let (ranges, visits) = checked_emitted_range_summary(inner, remaining_visits)?;
            (ranges, visits.checked_add(1)?)
        }
        Ast::Repeat {
            inner, min, max, ..
        } => {
            let copies = max.unwrap_or((*min).max(1)) as usize;
            let (ranges, visits) = checked_emitted_range_summary(inner, remaining_visits)?;
            (ranges.checked_mul(copies)?, visits.checked_add(1)?)
        }
        _ => (0, 1),
    };
    Some((ranges, ast_visits))
}

fn validate_checked_program(
    program: &Program,
    expected_instructions: usize,
    expected_ranges: usize,
    expected_slots: usize,
    expected_anchored_start: bool,
) -> Result<(), ProgramInvariant> {
    let len = program.insts.len();
    if len != expected_instructions {
        return Err(ProgramInvariant::InstructionCount);
    }
    if len < 3 {
        return Err(ProgramInvariant::TooShort);
    }
    let mut inspected_ranges = 0usize;
    for (pc, instruction) in program.insts.iter().enumerate() {
        match instruction {
            Inst::Char(_, fold) => {
                if *fold {
                    return Err(ProgramInvariant::CaseInsensitive);
                }
                check_fallthrough(pc, len)?;
            }
            Inst::Any { dot_all } => {
                if *dot_all {
                    return Err(ProgramInvariant::DotAll);
                }
                check_fallthrough(pc, len)?;
            }
            Inst::Class(class, fold) => {
                if *fold {
                    return Err(ProgramInvariant::CaseInsensitive);
                }
                check_fallthrough(pc, len)?;
                if class.ranges.is_empty() {
                    return Err(ProgramInvariant::EmptyClass);
                }
                let remaining_ranges = expected_ranges
                    .checked_sub(inspected_ranges)
                    .ok_or(ProgramInvariant::RangeCount)?;
                if class.ranges.len() > remaining_ranges {
                    return Err(ProgramInvariant::RangeCount);
                }
                let mut previous_end: Option<u32> = None;
                for range in class.ranges.iter() {
                    let start = range.start as u32;
                    let end = range.end as u32;
                    if start > end
                        || previous_end.is_some_and(|previous| previous.saturating_add(1) >= start)
                    {
                        return Err(ProgramInvariant::ClassRangeOrder);
                    }
                    previous_end = Some(end);
                }
                inspected_ranges = inspected_ranges
                    .checked_add(class.ranges.len())
                    .ok_or(ProgramInvariant::RangeCount)?;
            }
            Inst::Assert(assertion) => {
                check_fallthrough(pc, len)?;
                if !matches!(assertion, Assertion::StartText | Assertion::EndText) {
                    return Err(ProgramInvariant::UnsupportedAssertion);
                }
            }
            Inst::Split(first, second) => {
                if *first >= len || *second >= len {
                    return Err(ProgramInvariant::SplitTarget);
                }
            }
            Inst::Jmp(target) => {
                if *target >= len {
                    return Err(ProgramInvariant::JumpTarget);
                }
            }
            Inst::Save(slot) => {
                check_fallthrough(pc, len)?;
                if *slot >= program.slot_count {
                    return Err(ProgramInvariant::SaveSlot);
                }
            }
            Inst::Match => {}
        }
    }
    if inspected_ranges != expected_ranges {
        return Err(ProgramInvariant::RangeCount);
    }
    if program
        .insts
        .first()
        .is_none_or(|inst| !matches!(inst, Inst::Save(0)))
    {
        return Err(ProgramInvariant::EntryWrapper);
    }
    if !matches!(program.insts[len - 2], Inst::Save(1)) {
        return Err(ProgramInvariant::ExitWrapper);
    }
    if !matches!(program.insts[len - 1], Inst::Match) {
        return Err(ProgramInvariant::MatchWrapper);
    }
    if program.slot_count < 2
        || !program.slot_count.is_multiple_of(2)
        || program.slot_count != expected_slots
    {
        return Err(ProgramInvariant::SlotCount);
    }
    if !program.unicode {
        return Err(ProgramInvariant::UnicodeMode);
    }
    if program.anchored_start != expected_anchored_start {
        return Err(ProgramInvariant::AnchoredStart);
    }
    Ok(())
}

fn check_fallthrough(pc: usize, len: usize) -> Result<(), ProgramInvariant> {
    if pc.checked_add(1).is_none_or(|next| next >= len) {
        Err(ProgramInvariant::Fallthrough)
    } else {
        Ok(())
    }
}

/// Exact emitted-instruction count for the regular checked AST. This is computed
/// before emission, so the configured instruction limit is never discovered by
/// growing the instruction vector past its boundary.
fn checked_instruction_count(ast: &Ast) -> Result<usize, ParseError> {
    let overflow = || ParseError("resource limit: instructions".into());
    Ok(match ast {
        Ast::Empty => 0,
        Ast::Literal(_) | Ast::AnyChar | Ast::Class(_) | Ast::Assert(_) => 1,
        Ast::Concat(nodes) | Ast::Alternate(nodes) => {
            let mut total = if matches!(ast, Ast::Alternate(_)) {
                nodes
                    .len()
                    .saturating_sub(1)
                    .checked_mul(2)
                    .ok_or_else(overflow)?
            } else {
                0
            };
            for node in nodes {
                total = total
                    .checked_add(checked_instruction_count(node)?)
                    .ok_or_else(overflow)?;
            }
            total
        }
        Ast::Group { inner, capture } => checked_instruction_count(inner)?
            .checked_add(if capture.is_some() { 2 } else { 0 })
            .ok_or_else(overflow)?,
        Ast::Flagged { inner, .. } => checked_instruction_count(inner)?,
        Ast::Repeat {
            inner, min, max, ..
        } => {
            let body = checked_instruction_count(inner)?;
            match max {
                None if *min == 0 => body.checked_add(2).ok_or_else(overflow)?,
                None => (*min as usize)
                    .checked_mul(body)
                    .and_then(|n| n.checked_add(1))
                    .ok_or_else(overflow)?,
                Some(maximum) => {
                    let required = (*min as usize).checked_mul(body).ok_or_else(overflow)?;
                    let optional = (*maximum - *min) as usize;
                    required
                        .checked_add(
                            optional
                                .checked_mul(body.checked_add(1).ok_or_else(overflow)?)
                                .ok_or_else(overflow)?,
                        )
                        .ok_or_else(overflow)?
                }
            }
        }
    })
}

fn checked_compile_work(ast: &Ast) -> Result<usize, ParseError> {
    let overflow = || ParseError("resource limit: compile steps".into());
    Ok(match ast {
        Ast::Empty => 1,
        Ast::Literal(_) | Ast::AnyChar | Ast::Class(_) | Ast::Assert(_) => 2,
        Ast::Concat(nodes) => {
            let mut total = 1usize;
            for node in nodes {
                total = total
                    .checked_add(checked_compile_work(node)?)
                    .ok_or_else(overflow)?;
            }
            total
        }
        Ast::Alternate(nodes) => {
            let mut total = nodes
                .len()
                .checked_mul(2)
                .and_then(|n| n.checked_add(1))
                .ok_or_else(overflow)?;
            for node in nodes {
                total = total
                    .checked_add(checked_compile_work(node)?)
                    .ok_or_else(overflow)?;
            }
            total
        }
        Ast::Group { inner, capture } => {
            let saves: usize = if capture.is_some() { 3 } else { 1 };
            saves
                .checked_add(checked_compile_work(inner)?)
                .ok_or_else(overflow)?
        }
        Ast::Flagged { inner, .. } => checked_compile_work(inner)?
            .checked_add(1)
            .ok_or_else(overflow)?,
        Ast::Repeat {
            inner, min, max, ..
        } => {
            let copies = max.unwrap_or(min.saturating_add(1)).max(*min) as usize;
            let child = checked_compile_work(inner)?;
            let ast_node = 1usize;
            match max {
                None if *min == 0 => copies
                    .checked_mul(child)
                    .and_then(|n| n.checked_add(2)) // entry + loop/exit splits
                    .and_then(|n| n.checked_add(ast_node))
                    .ok_or_else(overflow)?,
                None => copies
                    .checked_mul(child)
                    .and_then(|n| n.checked_add(1)) // final loop split
                    .and_then(|n| n.checked_add(ast_node))
                    .ok_or_else(overflow)?,
                Some(maximum) => {
                    let optional = (*maximum - *min) as usize;
                    (copies.checked_mul(child).ok_or_else(overflow)?)
                        .checked_add(optional)
                        .and_then(|n| n.checked_add(ast_node))
                        .ok_or_else(overflow)?
                }
            }
        }
    })
}

/// Whether `ast` can match the empty string. Used to pick the correct star
/// compilation: a star whose body is nullable needs the "optional-plus" shape so
/// an empty iteration routes to the exit (matching the `regex` crate's extent),
/// whereas a star with a non-nullable body uses the simpler single-split loop.
fn is_nullable(ast: &Ast) -> bool {
    match ast {
        Ast::Empty | Ast::Assert(_) => true,
        Ast::Literal(_) | Ast::AnyChar | Ast::Class(_) => false,
        Ast::Concat(items) => items.iter().all(is_nullable),
        Ast::Alternate(branches) => branches.iter().any(is_nullable),
        Ast::Group { inner, .. } | Ast::Flagged { inner, .. } => is_nullable(inner),
        Ast::Repeat { inner, min, .. } => *min == 0 || is_nullable(inner),
    }
}

fn starts_with_start_anchor(ast: &Ast) -> bool {
    match ast {
        Ast::Assert(Assertion::StartText) => true,
        Ast::Concat(items) => items.first().is_some_and(starts_with_start_anchor),
        Ast::Group { inner, .. } => starts_with_start_anchor(inner),
        // An alternation is only anchored if *every* branch is.
        Ast::Alternate(branches) => branches.iter().all(starts_with_start_anchor),
        _ => false,
    }
}

struct Compiler {
    insts: Vec<Inst>,
    /// The `s` and `i` values for the instructions being emitted.
    dot_all: bool,
    fold: bool,
    cap: usize,
}

impl Compiler {
    fn emit(&mut self, ast: &Ast) {
        // Stop growing once over the cap; `compile` turns this into an error.
        // This bounds memory even for `{0,huge}` expansions.
        if self.insts.len() > self.cap {
            return;
        }
        match ast {
            Ast::Empty => {}
            Ast::Literal(c) => self.insts.push(Inst::Char(*c, self.fold)),
            Ast::AnyChar => self.insts.push(Inst::Any {
                dot_all: self.dot_all,
            }),
            // The one place a range table is built. A repetition duplicates the
            // instruction, not the table (see `emit_copy`).
            Ast::Class(class) => self.insts.push(Inst::Class(
                SharedClass {
                    negated: class.negated,
                    ranges: Arc::from(class.ranges.as_slice()),
                },
                self.fold,
            )),
            // A scoped flag change: emit the atom under it, then restore.
            Ast::Flagged {
                case_insensitive,
                dot_all,
                inner,
            } => {
                let outer = (self.fold, self.dot_all);
                (self.fold, self.dot_all) = (*case_insensitive, *dot_all);
                self.emit(inner);
                (self.fold, self.dot_all) = outer;
            }
            Ast::Assert(a) => self.insts.push(Inst::Assert(*a)),
            Ast::Concat(items) => {
                for item in items {
                    self.emit(item);
                }
            }
            // A capturing group brackets its body with the two `Save`s for that
            // group's slots (`2g`/`2g+1`); a non-capturing `(?:…)` group just emits
            // its body. The `Save`s are epsilon for `is_match`/`find`, so those
            // paths are unaffected — only `captures` records the boundaries.
            Ast::Group { inner, capture } => match capture {
                Some(g) => {
                    self.insts.push(Inst::Save(2 * g));
                    self.emit(inner);
                    if self.insts.len() > self.cap {
                        return;
                    }
                    self.insts.push(Inst::Save(2 * g + 1));
                }
                None => self.emit(inner),
            },
            Ast::Alternate(branches) => self.emit_alternation(branches),
            Ast::Repeat {
                inner,
                min,
                max,
                greedy,
            } => self.emit_repeat(inner, *min, *max, *greedy),
        }
    }

    fn emit_alternation(&mut self, branches: &[Ast]) {
        // a|b|c  =>  split a, (split b, c). Jumps route each branch to the end.
        if branches.len() == 1 {
            self.emit(&branches[0]);
            return;
        }
        let mut jmp_fixups = Vec::new();
        for (i, branch) in branches.iter().enumerate() {
            if i + 1 < branches.len() {
                let split_at = self.insts.len();
                self.insts.push(Inst::Split(0, 0)); // patched below
                let branch_start = self.insts.len();
                self.emit(branch);
                let jmp_at = self.insts.len();
                self.insts.push(Inst::Jmp(0)); // to end, patched later
                jmp_fixups.push(jmp_at);
                let next = self.insts.len();
                self.insts[split_at] = Inst::Split(branch_start, next);
            } else {
                self.emit(branch); // last branch: no split/jmp
            }
        }
        let end = self.insts.len();
        for j in jmp_fixups {
            self.insts[j] = Inst::Jmp(end);
        }
    }

    /// Append one more copy of a repeated body. The first call compiles
    /// `inner`; later calls duplicate the instructions it produced.
    ///
    /// ## Why not compile the body again each time
    ///
    /// The instruction cap bounds what is *written*, but compiling also *reads*
    /// the tree, and some trees write little or nothing:
    ///
    /// ```text
    ///   (?:(?:){100000}){100000}    24 bytes, no instructions, 10^10 rounds
    ///   (?:a(?:)(?:)...){100000}    one instruction, thousands of nodes per copy
    /// ```
    ///
    /// Duplicating reads only instructions, so compiling visits every tree node
    /// exactly once, however the repetitions are nested.
    ///
    /// ## Why a duplicate is the same program
    ///
    /// A body's instructions refer to one another only by `Split` and `Jmp`
    /// targets, all between the body's start and its end. Moving the block
    /// means adding the distance moved to each target; everything else
    /// (characters, flags, shared class tables, capture slots) is identical in
    /// every copy:
    ///
    /// ```text
    ///   0: split 1, 3        3: split 4, 6     <- same instructions, +3
    ///   1: char a            4: char a
    ///   2: jmp 0             5: jmp 3
    /// ```
    fn emit_copy(&mut self, inner: &Ast, block: &mut Option<Range<usize>>) {
        let start = self.insts.len();
        match block {
            None => {
                self.emit(inner);
                *block = Some(start..self.insts.len());
            }
            Some(first) => {
                let moved = start - first.start;
                for pc in first.clone() {
                    let inst = match &self.insts[pc] {
                        Inst::Split(a, b) => Inst::Split(a + moved, b + moved),
                        Inst::Jmp(target) => Inst::Jmp(target + moved),
                        other => other.clone(),
                    };
                    self.insts.push(inst);
                }
            }
        }
    }

    /// `count` back-to-back copies of a body, stopping at the cap. A body that
    /// compiles to nothing (`(?:)`, `x{0}`) also stops: more copies of nothing
    /// are nothing. An assertion such as `^` or `\b` is one instruction, so the
    /// cap stops it.
    fn emit_mandatory(&mut self, inner: &Ast, count: u32, block: &mut Option<Range<usize>>) {
        for _ in 0..count {
            if self.insts.len() > self.cap || block.as_ref().is_some_and(Range::is_empty) {
                return;
            }
            self.emit_copy(inner, block);
        }
    }

    fn emit_repeat(&mut self, inner: &Ast, min: u32, max: Option<u32>, greedy: bool) {
        match max {
            None if min == 0 && is_nullable(inner) => {
                // `e*` with a **nullable body** — compile as the optional plus
                // `(e+)?`: an *entry* split and an *after-body* split, both choosing
                // between the body start and the exit. The after-body split loops
                // back to the body start (the `+` loop-back), so an empty iteration
                // re-enters the already-`seen` body start and dead-ends into the exit
                // at the correct priority — `(a??)*` on "aa" ⇒ the empty `0..0`, not
                // `0..2`. The textbook single-split loop would instead rank the body's
                // own consume alternative above the exit and over-match here. (Both
                // forms accept the same language, so `is_match` is unaffected; only
                // the reported extent differs.)
                let entry = self.insts.len();
                self.insts.push(Inst::Split(0, 0)); // patched below
                let body = self.insts.len();
                self.emit(inner);
                if self.insts.len() > self.cap {
                    return;
                }
                let after = self.insts.len();
                self.insts.push(Inst::Split(0, 0)); // patched below
                let exit = self.insts.len();
                let arms = if greedy { (body, exit) } else { (exit, body) };
                self.insts[entry] = Inst::Split(arms.0, arms.1);
                self.insts[after] = Inst::Split(arms.0, arms.1);
            }
            None if min == 0 => {
                // `e*` with a **non-nullable body** — the simple single-split loop
                // `U: split(body, exit); body; jmp U` (also the `regex` crate's
                // shape). The body always consumes at least one character per
                // iteration, so there is no empty-iteration priority subtlety, and an
                // inner lazy star (e.g. `(..)*?`) keeps its minimal-consumption
                // preference rather than being forced wider by the optional-plus form.
                let u = self.insts.len();
                self.insts.push(Inst::Split(0, 0)); // patched below
                let body = self.insts.len();
                self.emit(inner);
                if self.insts.len() > self.cap {
                    return;
                }
                self.insts.push(Inst::Jmp(u));
                let exit = self.insts.len();
                self.insts[u] = if greedy {
                    Inst::Split(body, exit)
                } else {
                    Inst::Split(exit, body)
                };
            }
            None => {
                // `e{min,}` with min ≥ 1 — emit `min - 1` mandatory copies, then a
                // final body whose loop-back split targets *that body's start* (not a
                // separate entry split): `…copies…; body; U: split(body, exit)`. This
                // is the `regex` crate's `+`/`{n,}` shape; looping to the body start
                // is what makes the extent match for a nullable body — `(a??)+` on
                // "aa" ⇒ `0..0`. (Looping to a separate entry split instead would
                // rank the body's consume alternative above the exit and over-match.)
                let mut block = None;
                self.emit_mandatory(inner, min - 1, &mut block);
                if self.insts.len() > self.cap {
                    return;
                }
                let body = self.insts.len();
                self.emit_copy(inner, &mut block);
                if self.insts.len() > self.cap {
                    return;
                }
                let u = self.insts.len();
                self.insts.push(Inst::Split(0, 0)); // patched below
                let exit = self.insts.len();
                self.insts[u] = if greedy {
                    Inst::Split(body, exit)
                } else {
                    Inst::Split(exit, body)
                };
            }
            Some(max) => {
                // Emit `min` mandatory copies, then the optional ones. The cap check
                // bails early so a large `min` cannot spin past the program-size cap.
                let mut block = None;
                self.emit_mandatory(inner, min, &mut block);
                if self.insts.len() > self.cap {
                    return;
                }
                // `{min,max}` — (max - min) optional copies. The cap check must be
                // *inside* the loop and before the `Split` push, otherwise a large
                // `max` (e.g. `a{0,4000000000}`) would push billions of `Split`
                // instructions before `compile` ever sees the cap — an OOM DoS.
                let mut split_positions = Vec::new();
                for _ in min..max {
                    if self.insts.len() > self.cap {
                        break;
                    }
                    let split_at = self.insts.len();
                    self.insts.push(Inst::Split(0, 0));
                    split_positions.push(split_at);
                    let body = self.insts.len();
                    self.emit_copy(inner, &mut block);
                    // Patch: on entry, try body (greedy) or skip to end.
                    self.insts[split_at] = if greedy {
                        Inst::Split(body, 0) // second target patched to end below
                    } else {
                        Inst::Split(0, body)
                    };
                }
                let end = self.insts.len();
                for split_at in split_positions {
                    self.insts[split_at] = match &self.insts[split_at] {
                        Inst::Split(a, _) if greedy => Inst::Split(*a, end),
                        Inst::Split(_, b) => Inst::Split(end, *b),
                        _ => unreachable!(),
                    };
                }
            }
        }
    }
}

/// Start a new generation of a thread list: forget which instructions are taken.
///
/// `seen[pc] == generation` means "`pc` is taken in the current generation", so
/// moving to a number no entry holds empties the set without touching it. A long
/// enough run could use up all the numbers (a `u32` takes one per character per
/// list). Wrapping around would make an entry left from long ago look current,
/// so on the wrap the entries are cleared and counting starts again at 1, above
/// the cleared value 0.
fn next_generation(generation: &mut u32, seen: &mut [u32]) {
    *generation = generation.wrapping_add(1);
    if *generation == 0 {
        seen.fill(0);
        *generation = 1;
    }
}

/// A priority-ordered set of program counters with O(1) "already added" dedup.
///
/// For `is_match` a thread is just a program counter — no capture slots are
/// tracked. That keeps memory at O(instructions) regardless of how many capture
/// groups the pattern has (a pattern with thousands of groups would otherwise
/// clone a large slot vector per thread per step — an accidental DoS). Capture
/// tracking is reintroduced separately when match *extents* are added.
struct PcList {
    dense: Vec<usize>,
    seen: Vec<u32>,
    generation: u32,
}

impl PcList {
    fn new(n: usize) -> Self {
        PcList {
            dense: Vec::with_capacity(n),
            seen: vec![0; n],
            generation: 0,
        }
    }
    fn clear(&mut self) {
        self.dense.clear();
        next_generation(&mut self.generation, &mut self.seen);
    }
    fn contains(&self, pc: usize) -> bool {
        self.seen[pc] == self.generation
    }
    fn mark(&mut self, pc: usize) {
        self.seen[pc] = self.generation;
    }
}

/// A priority-ordered thread list for `find`, where each thread additionally
/// remembers the input position at which its match *started*. Reporting the
/// overall match extent needs the start (the end is simply the position at which
/// a thread reaches `Match`), so a thread carries exactly one extra `usize` — no
/// per-group capture vector, so this stays O(instructions) per step and cannot
/// blow up on a pattern with many groups (that is the [`PcList`] DoS argument,
/// preserved here). Dedup is still by program counter: the first thread to reach
/// a `pc` at a given step has the highest priority, so a later thread reaching
/// the same `pc` (necessarily lower priority, hence a less-preferred start) is
/// correctly dropped.
struct StartThread {
    pc: usize,
    start: usize,
    /// Which of [`Scan`]'s searches this thread belongs to; `find` has only one.
    search: usize,
}

struct StartList {
    dense: Vec<StartThread>,
    seen: Vec<u32>,
    generation: u32,
}

impl StartList {
    fn new(n: usize) -> Self {
        StartList {
            dense: Vec::with_capacity(n),
            seen: vec![0; n],
            generation: 0,
        }
    }
    fn clear(&mut self) {
        self.dense.clear();
        next_generation(&mut self.generation, &mut self.seen);
    }
    fn contains(&self, pc: usize) -> bool {
        self.seen[pc] == self.generation
    }
    fn mark(&mut self, pc: usize) {
        self.seen[pc] = self.generation;
    }
    /// Drop the threads from index `keep` on, and forget which instructions are
    /// taken, so that a new search can be seeded at the same position.
    fn cut(&mut self, keep: usize) {
        self.dense.truncate(keep);
        next_generation(&mut self.generation, &mut self.seen);
    }
}

/// Every non-overlapping match of a text, found in **one pass**.
///
/// ## The problem with restarting
///
/// The obvious iterator runs one search, then starts another at the end of the
/// match. But a search cannot report a match while a higher-priority thread is
/// still alive, because that thread may yet produce a preferred match. With
/// `a*b|a` on `aaaa...`, the `a*b` thread stays alive to the end of the text,
/// looking for its `b`, so every match reads the whole rest of the text: 20,000
/// `a`s cost 200 million character steps.
///
/// ## Searching ahead
///
/// When a search finds a *candidate* match but still has live threads, `Scan`
/// starts the next search right away, at the candidate's end, in the same thread
/// list and at lower priority:
///
/// ```text
///   text      a    a    a    a
///   search 0  [a]..............  candidate 0..1, its a*b thread lives on
///   search 1       [a].........  candidate 1..2
///   search 2            [a]....  candidate 2..3
/// ```
///
/// If a search's candidate is replaced by a preferred one, the searches after it
/// started in the wrong place, so their threads and candidates are discarded. A
/// candidate becomes a match once no thread of its search is left.
///
/// One instruction still holds only one thread. That is safe across searches: two
/// threads at the same instruction and position have the same future, and the
/// earlier search's thread wins the instruction. If it goes on to match, the
/// later search is discarded anyway; if it does not, neither would the other.
/// So a whole pass costs at most (program size x text length) thread steps.
///
/// The empty-match rules are those of the `regex` crate: after an empty match the
/// next search starts one character on, and an empty match at the end of the
/// previous match is not a match.
pub(crate) struct Scan {
    clist: StartList,
    nlist: StartList,
    /// The next character index to process.
    pos: usize,
    /// Candidate matches, oldest search first. Entry `i` belongs to search
    /// `emitted + i`; the search after the last entry is the one seeding threads.
    pending: VecDeque<(usize, usize)>,
    /// How many matches have been handed out.
    emitted: usize,
    /// Where the last handed-out match ended.
    last_end: Option<usize>,
    done: bool,
}

impl Scan {
    pub(crate) fn new(program: &Program) -> Self {
        let n = program.insts.len();
        let mut clist = StartList::new(n);
        clist.clear();
        Scan {
            clist,
            nlist: StartList::new(n),
            pos: 0,
            pending: VecDeque::new(),
            emitted: 0,
            last_end: None,
            done: false,
        }
    }

    /// End the iteration. Used after a meter stops a run half-way through a
    /// position, when the thread lists no longer mean anything.
    pub(crate) fn stop(&mut self) {
        self.pending.clear();
        self.done = true;
    }

    /// The next match as a `(start, end)` pair of **char** indices.
    pub(crate) fn next<M: Meter>(
        &mut self,
        program: &Program,
        input: &Input,
        meter: &mut M,
    ) -> Result<Option<(usize, usize)>, M::Stop> {
        loop {
            if let Some(&(start, end)) = self.pending.front() {
                // Invariant: between steps `clist` is ordered by search number,
                // oldest first. A step runs the threads in list order, so their
                // successors reach `nlist` in that order, and a new search is
                // seeded only after every thread it must outrank. So the first
                // thread belongs to the oldest search still alive; if that is
                // newer than the oldest candidate's (`emitted`), no thread can
                // change that candidate any more.
                let settled = self
                    .clist
                    .dense
                    .first()
                    .is_none_or(|thread| thread.search > self.emitted);
                if self.done || settled {
                    self.pending.pop_front();
                    self.emitted += 1;
                    self.last_end = Some(end);
                    return Ok(Some((start, end)));
                }
            } else if self.done {
                return Ok(None);
            }
            self.step(program, &input.chars, meter)?;
        }
    }

    /// Start a match attempt at `pos` for the newest search.
    fn seed<M: Meter>(
        &mut self,
        program: &Program,
        chars: &[char],
        meter: &mut M,
    ) -> Result<(), M::Stop> {
        if program.anchored_start && self.pos > 0 {
            return Ok(());
        }
        let search = self.emitted + self.pending.len();
        program.add_start_thread(&mut self.clist, 0, self.pos, search, chars, self.pos, meter)
    }

    /// Run every live thread over the character at `pos`.
    fn step<M: Meter>(
        &mut self,
        program: &Program,
        chars: &[char],
        meter: &mut M,
    ) -> Result<(), M::Stop> {
        let pos = self.pos;
        self.seed(program, chars, meter)?;
        let cur_char = chars.get(pos).copied();
        self.nlist.clear();
        let mut i = 0;
        while i < self.clist.dense.len() {
            let StartThread { pc, start, search } = self.clist.dense[i];
            match &program.insts[pc] {
                Inst::Match => {
                    // This search's candidate changes, so every later search
                    // started in the wrong place.
                    self.pending.truncate(search - self.emitted);
                    let previous_end = match self.pending.back() {
                        Some(&(_, end)) => Some(end),
                        None => self.last_end,
                    };
                    // An empty match where the previous one ended is not a match.
                    // It still outranks the rest of this step: the threads after
                    // it are dropped, not given another try.
                    //
                    // Example: `a|(?:)|b` on "ab" gives 0..1 and 2..2, not
                    // 0..1 and 1..2. The first match is `a`, so the next search
                    // starts at 1. There the empty branch matches at once, and
                    // it is preferred to the `b` branch written after it. The
                    // empty match touches the previous one and is not reported,
                    // but it was still this search's preference at position 1,
                    // so the lower-priority `b` thread is dropped. The search
                    // tries again at position 2, where the empty branch gives
                    // 2..2. The `regex` crate answers the same.
                    if start == pos && previous_end == Some(pos) {
                        break;
                    }
                    self.pending.push_back((start, pos));
                    if start == pos {
                        // The next search starts one character on.
                        break;
                    }
                    // The next search starts here: replace the lower-priority
                    // threads with its first ones and carry on with those.
                    self.clist.cut(i);
                    self.seed(program, chars, meter)?;
                    continue;
                }
                inst => {
                    if cur_char.is_some_and(|ch| program.consumes(inst, ch)) {
                        program.add_start_thread(
                            &mut self.nlist,
                            pc + 1,
                            start,
                            search,
                            chars,
                            pos + 1,
                            meter,
                        )?;
                    }
                }
            }
            i += 1;
        }

        std::mem::swap(&mut self.clist, &mut self.nlist);
        // Nothing can start later in a start-anchored pattern.
        if pos >= chars.len() || (program.anchored_start && self.clist.dense.is_empty()) {
            self.done = true;
        } else {
            self.pos += 1;
        }
        Ok(())
    }
}

/// A priority-ordered thread list for `captures`, where each thread carries the
/// full capture-slot vector recorded so far. The slots are `Rc`-shared and only
/// cloned when a `Save` actually writes (`Rc::make_mut`), so branching threads
/// (a `Split`) share one allocation until they diverge — copy-on-write keeps the
/// common case cheap. Dedup is still by program counter (the highest-priority
/// thread to reach a `pc` wins and keeps its slots), exactly as for `find`; only
/// the per-thread payload is larger, which is why the group count is capped.
type Slots = Rc<Vec<Option<usize>>>;

struct CaptureThread {
    pc: usize,
    slots: Slots,
}

pub(crate) struct CaptureList {
    dense: Vec<CaptureThread>,
    seen: Vec<u32>,
    generation: u32,
}

impl CaptureList {
    fn new(n: usize) -> Self {
        CaptureList {
            dense: Vec::with_capacity(n),
            seen: vec![0; n],
            generation: 0,
        }
    }
    fn clear(&mut self) {
        self.dense.clear();
        next_generation(&mut self.generation, &mut self.seen);
    }
    fn contains(&self, pc: usize) -> bool {
        self.seen[pc] == self.generation
    }
    fn mark(&mut self, pc: usize) {
        self.seen[pc] = self.generation;
    }
}

impl Program {
    /// Whether `inst` consumes the character `ch`.
    fn consumes(&self, inst: &Inst, ch: char) -> bool {
        match inst {
            Inst::Char(c, fold) => self.char_eq(ch, *c, *fold),
            Inst::Any { dot_all } => *dot_all || ch != '\n',
            Inst::Class(class, fold) => self.class_matches(class, ch, *fold),
            _ => false,
        }
    }

    /// Whether the pattern matches at or after char index `from`. The first
    /// thread to reach `Match` answers the question, so the scan stops there.
    fn matches<M: Meter>(
        &self,
        chars: &[char],
        from: usize,
        meter: &mut M,
    ) -> Result<bool, M::Stop> {
        let n = self.insts.len();
        let mut clist = PcList::new(n);
        let mut nlist = PcList::new(n);

        clist.clear();
        let mut pos = from;
        loop {
            // Seed a start thread at this position, unless the pattern is
            // start-anchored and we're past the very start.
            if !(self.anchored_start && pos > 0) {
                self.add_thread(&mut clist, 0, chars, pos, meter)?;
            }

            let cur_char = chars.get(pos).copied();
            nlist.clear();
            for &pc in &clist.dense {
                match &self.insts[pc] {
                    Inst::Match => return Ok(true),
                    // Epsilon instructions were already expanded by add_thread.
                    inst => {
                        if cur_char.is_some_and(|ch| self.consumes(inst, ch)) {
                            self.add_thread(&mut nlist, pc + 1, chars, pos + 1, meter)?;
                        }
                    }
                }
            }

            std::mem::swap(&mut clist, &mut nlist);
            if pos >= chars.len() {
                return Ok(false);
            }
            pos += 1;
        }
    }

    /// Find the leftmost match at or after char index `from`, returning its
    /// `(start, end)` in **char indices** (map to byte offsets via `Input.offsets`).
    ///
    /// Same lockstep Pike-VM scan as [`matches`](Self::matches), but each thread
    /// carries the position at which it started, and instead of a boolean we keep
    /// the best match's `(start, end)`. The leftmost-first priority the existing
    /// scan already implements — process threads in priority order, and on `Match`
    /// stop scanning *lower*-priority threads at this step while letting the
    /// already-advanced *higher*-priority threads run on — is exactly what yields
    /// the correct greedy extent: a greedy quantifier keeps a higher-priority
    /// "match more" thread alive, so when it reaches `Match` at a later position it
    /// overwrites the shorter match. This holds for nullable loops too (e.g.
    /// `(a?)*` on `"aaa"` ⇒ `0..3`): the per-position `seen` dedup stops an
    /// empty-body iteration from re-entering the loop, so the scan terminates while
    /// the longest greedy path still wins.
    fn find<M: Meter>(
        &self,
        chars: &[char],
        from: usize,
        meter: &mut M,
    ) -> Result<Option<(usize, usize)>, M::Stop> {
        let n = self.insts.len();
        let mut clist = StartList::new(n);
        let mut nlist = StartList::new(n);
        let mut best: Option<(usize, usize)> = None;

        clist.clear();
        let mut pos = from;
        loop {
            // Seed a start thread at this position, unless we already have a match
            // (a later start is lower priority — leftmost wins) or the pattern is
            // start-anchored and we are past position 0.
            if best.is_none() && !(self.anchored_start && pos > 0) {
                self.add_start_thread(&mut clist, 0, pos, 0, chars, pos, meter)?;
            }
            if clist.dense.is_empty() && best.is_some() {
                break;
            }

            let cur_char = chars.get(pos).copied();
            nlist.clear();
            let mut i = 0;
            while i < clist.dense.len() {
                let StartThread { pc, start, .. } = clist.dense[i];
                match &self.insts[pc] {
                    Inst::Match => {
                        // This thread is higher-priority than everything after it in
                        // `clist`, so its match is preferred over theirs: record it
                        // and cut the rest of this step. Higher-priority threads have
                        // already advanced into `nlist` and may still overwrite this.
                        best = Some((start, pos));
                        break;
                    }
                    inst => {
                        if cur_char.is_some_and(|ch| self.consumes(inst, ch)) {
                            self.add_start_thread(
                                &mut nlist,
                                pc + 1,
                                start,
                                0,
                                chars,
                                pos + 1,
                                meter,
                            )?;
                        }
                    }
                }
                i += 1;
            }

            std::mem::swap(&mut clist, &mut nlist);
            if pos >= chars.len() {
                break;
            }
            pos += 1;
        }
        Ok(best)
    }

    /// Epsilon-closure for [`find`](Self::find): identical walk to
    /// [`add_thread`](Self::add_thread) but propagating each thread's `start`
    /// position and parking `StartThread`s.
    #[allow(clippy::too_many_arguments)]
    fn add_start_thread<M: Meter>(
        &self,
        list: &mut StartList,
        pc_start: usize,
        start: usize,
        search: usize,
        chars: &[char],
        pos: usize,
        meter: &mut M,
    ) -> Result<(), M::Stop> {
        let mut stack = vec![pc_start];
        let mut visits = 0;
        while let Some(pc) = stack.pop() {
            visits += 1;
            if list.contains(pc) {
                continue;
            }
            list.mark(pc);
            match &self.insts[pc] {
                Inst::Jmp(t) => stack.push(*t),
                Inst::Split(a, b) => {
                    stack.push(*b); // push `b` first so `a` is popped/processed first
                    stack.push(*a);
                }
                // `Save` is a no-op for `find` (it does not track per-group slots);
                // just step past it.
                Inst::Save(_) => stack.push(pc + 1),
                Inst::Assert(a) => {
                    if self.assertion_holds(*a, chars, pos) {
                        stack.push(pc + 1);
                    }
                }
                Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {
                    list.dense.push(StartThread { pc, start, search });
                }
            }
        }
        meter.charge(visits)
    }

    /// Find the leftmost match at or after char index `from`, returning the full
    /// capture-slot vector in **char indices** (slot `2i`/`2i+1` = group `i`'s
    /// start/end; `None` for a group that did not participate). Same lockstep,
    /// same leftmost-first priority as [`find`](Self::find) — but each thread
    /// carries a copy-on-write slot vector that the `Save` instructions populate.
    fn captures<M: Meter>(
        &self,
        chars: &[char],
        from: usize,
        meter: &mut M,
    ) -> Result<Option<Vec<Option<usize>>>, M::Stop> {
        let mut lists = self.capture_lists();
        self.run_captures(&mut lists, chars, from, None, meter)
    }

    fn capture_lists(&self) -> (CaptureList, CaptureList) {
        let n = self.insts.len();
        (CaptureList::new(n), CaptureList::new(n))
    }

    /// The loop behind [`captures`](Self::captures). With `only = Some(end)` it
    /// reads the groups of a match already known to run `from..end`: threads
    /// start at `from` alone and the run stops at `end`, so reading the groups of
    /// every match costs no more than the matches are long.
    ///
    /// The restricted run finds the same winning thread as a full search would.
    /// Threads from earlier starts outrank it there and can take an instruction
    /// from it, but only on paths that never reach `Match`, since otherwise the
    /// match would have started earlier.
    fn run_captures<M: Meter>(
        &self,
        lists: &mut (CaptureList, CaptureList),
        chars: &[char],
        from: usize,
        only: Option<usize>,
        meter: &mut M,
    ) -> Result<Option<Vec<Option<usize>>>, M::Stop> {
        let (clist, nlist) = lists;
        let mut best: Option<Slots> = None;
        let empty: Slots = Rc::new(vec![None; self.slot_count]);

        clist.clear();
        let mut pos = from;
        loop {
            if best.is_none()
                && (only.is_none() || pos == from)
                && !(self.anchored_start && pos > 0)
            {
                self.add_capture_thread(clist, 0, empty.clone(), chars, pos, meter)?;
            }
            if clist.dense.is_empty() && best.is_some() {
                break;
            }

            let cur_char = chars.get(pos).copied();
            nlist.clear();
            let mut i = 0;
            while i < clist.dense.len() {
                let pc = clist.dense[i].pc;
                match &self.insts[pc] {
                    Inst::Match => {
                        // Highest-priority thread to reach Match wins; record its
                        // slots and cut the lower-priority rest of this step. Higher-
                        // priority threads already advanced into `nlist` may still
                        // overwrite this with a preferred (e.g. longer greedy) match.
                        best = Some(clist.dense[i].slots.clone());
                        break;
                    }
                    inst => {
                        if cur_char.is_some_and(|ch| self.consumes(inst, ch)) {
                            let slots = clist.dense[i].slots.clone();
                            self.add_capture_thread(nlist, pc + 1, slots, chars, pos + 1, meter)?;
                        }
                    }
                }
                i += 1;
            }

            std::mem::swap(clist, nlist);
            if pos >= chars.len() || only == Some(pos) {
                break;
            }
            pos += 1;
        }
        Ok(best.map(|rc| (*rc).clone()))
    }

    /// Epsilon-closure for [`captures`](Self::captures): like the others, but each
    /// stack entry carries the thread's slots, and a `Save(n)` writes `pos` into
    /// slot `n` (copy-on-write via `Rc::make_mut`) before continuing.
    fn add_capture_thread<M: Meter>(
        &self,
        list: &mut CaptureList,
        pc_start: usize,
        slots: Slots,
        chars: &[char],
        pos: usize,
        meter: &mut M,
    ) -> Result<(), M::Stop> {
        let mut stack: Vec<(usize, Slots)> = vec![(pc_start, slots)];
        let mut visits = 0;
        while let Some((pc, slots)) = stack.pop() {
            visits += 1;
            if list.contains(pc) {
                continue;
            }
            list.mark(pc);
            match &self.insts[pc] {
                Inst::Jmp(t) => stack.push((*t, slots)),
                Inst::Split(a, b) => {
                    // `a` before `b` in priority: push `b` first so `a` pops first.
                    // The two branches share the slot allocation until one writes.
                    stack.push((*b, slots.clone()));
                    stack.push((*a, slots));
                }
                Inst::Save(slot) => {
                    let mut slots = slots;
                    if *slot < slots.len() {
                        // A shared vector is about to be copied. Charge before
                        // copying: with many groups this is the bulk of the work.
                        if Rc::strong_count(&slots) > 1 {
                            meter.charge(UNITS_PER_COPIED_SLOT * slots.len())?;
                        }
                        Rc::make_mut(&mut slots)[*slot] = Some(pos);
                    }
                    stack.push((pc + 1, slots));
                }
                Inst::Assert(a) => {
                    if self.assertion_holds(*a, chars, pos) {
                        stack.push((pc + 1, slots));
                    }
                }
                Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {
                    list.dense.push(CaptureThread { pc, slots });
                }
            }
        }
        meter.charge(visits)
    }

    /// Follow epsilon transitions (Save/Split/Jmp/Assert) from `pc`, adding the
    /// reachable Char/Any/Class/Match instructions to `list` in priority order.
    ///
    /// Implemented with an explicit stack rather than recursion so a pathological
    /// pattern with a long chain of epsilon transitions cannot overflow the call
    /// stack (a DoS on arbitrary `re:` input). To preserve depth-first priority
    /// order (try a Split's first target before its second), the second target is
    /// pushed before the first, so the first is popped and processed earlier.
    fn add_thread<M: Meter>(
        &self,
        list: &mut PcList,
        start: usize,
        chars: &[char],
        pos: usize,
        meter: &mut M,
    ) -> Result<(), M::Stop> {
        let mut stack = vec![start];
        let mut visits = 0;
        while let Some(pc) = stack.pop() {
            visits += 1;
            if list.contains(pc) {
                continue;
            }
            list.mark(pc);
            match &self.insts[pc] {
                Inst::Jmp(t) => stack.push(*t),
                Inst::Split(a, b) => {
                    stack.push(*b); // push `b` first so `a` is popped first
                    stack.push(*a);
                }
                // `Save` is a no-op for `is_match` (no slot tracking); step past it.
                Inst::Save(_) => stack.push(pc + 1),
                Inst::Assert(a) => {
                    if self.assertion_holds(*a, chars, pos) {
                        stack.push(pc + 1);
                    }
                }
                // A consuming instruction or Match: park it in the list.
                Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {
                    list.dense.push(pc);
                }
            }
        }
        meter.charge(visits)
    }

    fn assertion_holds(&self, a: Assertion, chars: &[char], pos: usize) -> bool {
        match a {
            Assertion::StartText => pos == 0,
            Assertion::EndText => pos == chars.len(),
            // A line starts at the start of the text and after each `\n`, and
            // ends before each `\n` and at the end of the text. `pos == 0` is
            // tested first, so `pos - 1` cannot underflow.
            Assertion::StartLine => pos == 0 || chars[pos - 1] == '\n',
            Assertion::EndLine => pos == chars.len() || chars[pos] == '\n',
            Assertion::WordBoundary => self.word_boundary(chars, pos),
            Assertion::NotWordBoundary => !self.word_boundary(chars, pos),
        }
    }

    fn word_boundary(&self, chars: &[char], pos: usize) -> bool {
        let before = pos.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let after = chars.get(pos).copied();
        self.is_word(before) != self.is_word(after)
    }

    /// Whether `c` is a "word" character for `\b`: the Unicode word set in
    /// Unicode mode, else ASCII `[0-9A-Za-z_]`.
    fn is_word(&self, c: Option<char>) -> bool {
        match c {
            None => false,
            Some(ch) if self.unicode => in_table(crate::unicode_tables::WORD, ch),
            Some(ch) => ch.is_ascii_alphanumeric() || ch == '_',
        }
    }

    fn char_eq(&self, input: char, pat: char, fold: bool) -> bool {
        if input == pat {
            return true;
        }
        if !fold {
            return false;
        }
        // Case-insensitive: Unicode simple case folding in Unicode mode, else
        // ASCII case folding (matching the `regex` crate's `(?i)` vs `(?i-u)`).
        if self.unicode {
            crate::casefold::fold_eq(input, pat)
        } else {
            input.eq_ignore_ascii_case(&pat)
        }
    }

    fn class_matches(&self, class: &SharedClass, input: char, fold: bool) -> bool {
        let mut hit = class_contains(class, input);
        if !hit && fold {
            if self.unicode {
                // The class matches if any case-fold mate of `input` is in it
                // (the `regex` crate folds the class under `(?i)`).
                if let Some(orbit) = crate::casefold::orbit(input) {
                    hit = orbit.iter().any(|&m| class_contains(class, m));
                }
            } else {
                hit = class_contains(class, swap_ascii_case(input));
            }
        }
        hit != class.negated
    }
}

/// Binary-search membership over a class's sorted, merged ranges (built by
/// `ast::make_class`), so Unicode classes with hundreds of ranges stay fast.
fn class_contains(class: &SharedClass, c: char) -> bool {
    class
        .ranges
        .binary_search_by(|r| {
            if c < r.start {
                std::cmp::Ordering::Greater
            } else if c > r.end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Binary-search membership over a sorted `(u32, u32)` range table.
fn in_table(table: &[(u32, u32)], c: char) -> bool {
    let cp = c as u32;
    table
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn swap_ascii_case(c: char) -> char {
    if c.is_ascii_uppercase() {
        c.to_ascii_lowercase()
    } else if c.is_ascii_lowercase() {
        c.to_ascii_uppercase()
    } else {
        c
    }
}

// --- Public surface used by `lib.rs` ----------------------------------------

/// A prepared input: the characters of the text plus, for each character, the
/// byte offset at which it starts. `offsets[i]` is the byte offset of `chars[i]`,
/// and `offsets[chars.len()]` is the total byte length — so a match spanning
/// character indices `s..e` maps to byte range `offsets[s]..offsets[e]`, which is
/// what callers (and the `regex` crate) report.
pub(crate) struct Input {
    pub chars: Vec<char>,
    pub offsets: Vec<usize>,
}

impl Input {
    pub fn new(text: &str) -> Self {
        let mut chars = Vec::new();
        let mut offsets = Vec::new();
        for (byte, ch) in text.char_indices() {
            chars.push(ch);
            offsets.push(byte);
        }
        offsets.push(text.len()); // sentinel: byte length, = end of the last char
        Input { chars, offsets }
    }
}

impl Program {
    /// The number of instructions.
    pub(crate) fn len(&self) -> usize {
        self.insts.len()
    }

    /// The ranges in the class tables this program holds. The copies of a
    /// repeated class share one table, so each table is counted once.
    pub(crate) fn class_range_count(&self) -> usize {
        let mut counted = HashSet::new();
        self.insts
            .iter()
            .filter_map(|inst| match inst {
                Inst::Class(class, _) => counted
                    .insert(Arc::as_ptr(&class.ranges))
                    .then_some(class.ranges.len()),
                _ => None,
            })
            .sum()
    }

    /// Whether the pattern matches `input` at or after char index `from`.
    pub(crate) fn is_match_from<M: Meter>(
        &self,
        input: &Input,
        from: usize,
        meter: &mut M,
    ) -> Result<bool, M::Stop> {
        self.matches(&input.chars, from, meter)
    }

    /// The leftmost match at or after char index `from`, as a **byte** range
    /// `start..end` into the original text (via `input.offsets`), or `None`.
    pub(crate) fn find_from<M: Meter>(
        &self,
        input: &Input,
        from: usize,
        meter: &mut M,
    ) -> Result<Option<(usize, usize)>, M::Stop> {
        Ok(self
            .find(&input.chars, from, meter)?
            .map(|(s, e)| (input.offsets[s], input.offsets[e])))
    }

    /// The leftmost match's capture slots as **byte** offsets into the original
    /// text (each `Some(char_index)` mapped through `input.offsets`), or `None` if
    /// the pattern does not match. Slot `2i`/`2i+1` are group `i`'s start/end.
    pub(crate) fn captures_from<M: Meter>(
        &self,
        input: &Input,
        from: usize,
        meter: &mut M,
    ) -> Result<Option<Vec<Option<usize>>>, M::Stop> {
        Ok(self
            .captures(&input.chars, from, meter)?
            .map(|slots| input.byte_slots(slots)))
    }

    /// The byte capture slots of the match spanning char indices `start..end`,
    /// as reported by [`Scan`]. `lists` is scratch space kept between calls, so
    /// that a match does not cost an allocation the size of the program.
    pub(crate) fn captures_of<M: Meter>(
        &self,
        input: &Input,
        (start, end): (usize, usize),
        lists: &mut Option<(CaptureList, CaptureList)>,
        meter: &mut M,
    ) -> Result<Vec<Option<usize>>, M::Stop> {
        // Without groups, the two slots are the match itself.
        if self.slot_count == 2 {
            return Ok(input.byte_slots(vec![Some(start), Some(end)]));
        }
        let lists = lists.get_or_insert_with(|| self.capture_lists());
        let slots = self
            .run_captures(lists, &input.chars, start, Some(end), meter)?
            .expect("a match the scan found is found again from its own start");
        debug_assert_eq!((slots[0], slots[1]), (Some(start), Some(end)));
        Ok(input.byte_slots(slots))
    }
}

impl Input {
    fn byte_slots(&self, char_slots: Vec<Option<usize>>) -> Vec<Option<usize>> {
        char_slots
            .into_iter()
            .map(|slot| slot.map(|char_index| self.offsets[char_index]))
            .collect()
    }
}

// --- Bounded boolean execution for checked patterns ------------------------
//
// Kept separate from the legacy methods above: only CheckedPattern calls these
// routines, and the old Regex surface retains its compatibility behavior.

struct CheckedPcList {
    dense: Vec<usize>,
    seen: Vec<u32>,
    generation: u32,
}

impl CheckedPcList {
    fn try_new(
        instruction_count: usize,
        max_live_threads: usize,
    ) -> Result<Self, crate::checked::runtime::MatchError> {
        use crate::checked::runtime::MatchError;

        let mut dense = Vec::new();
        dense
            .try_reserve_exact(max_live_threads.min(instruction_count))
            .map_err(|_| MatchError::AllocationFailed {
                resource: "active thread list",
            })?;
        let mut seen = Vec::new();
        seen.try_reserve_exact(instruction_count)
            .map_err(|_| MatchError::AllocationFailed {
                resource: "active thread dedup table",
            })?;
        seen.resize(instruction_count, 0);
        Ok(Self {
            dense,
            seen,
            generation: 0,
        })
    }

    fn clear(&mut self) -> Result<(), crate::checked::runtime::MatchError> {
        self.dense.clear();
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or(crate::checked::runtime::MatchError::CounterOverflow)?;
        Ok(())
    }

    fn contains(&self, pc: usize) -> bool {
        self.seen[pc] == self.generation
    }

    fn mark(&mut self, pc: usize) {
        self.seen[pc] = self.generation;
    }

    fn add(
        &mut self,
        pc: usize,
        max_live_threads: usize,
    ) -> Result<(), crate::checked::runtime::MatchError> {
        use crate::checked::runtime::MatchError;

        if self.dense.len() >= max_live_threads {
            return Err(MatchError::MatchStateLimitExceeded {
                limit: max_live_threads,
            });
        }
        self.dense.push(pc);
        Ok(())
    }
}

impl Program {
    /// Conservative logical capacity for the reusable VM vectors.
    /// Input is borrowed and decoded one scalar at a time without owned storage.
    fn checked_workspace_bytes(
        &self,
        max_live_threads: usize,
    ) -> Result<usize, crate::checked::runtime::MatchError> {
        use crate::checked::runtime::MatchError;

        let n = self.insts.len();
        let stack_capacity = n
            .checked_mul(2)
            .and_then(|count| count.checked_add(1))
            .ok_or(MatchError::CounterOverflow)?;
        let seen_bytes = n
            .checked_mul(2)
            .and_then(|count| count.checked_mul(std::mem::size_of::<u32>()))
            .ok_or(MatchError::CounterOverflow)?;
        let list_capacity = max_live_threads.min(n);
        let thread_bytes = list_capacity
            .checked_mul(2)
            .and_then(|count| count.checked_mul(std::mem::size_of::<usize>()))
            .ok_or(MatchError::CounterOverflow)?;
        let stack_bytes = stack_capacity
            .checked_mul(std::mem::size_of::<usize>())
            .ok_or(MatchError::CounterOverflow)?;
        seen_bytes
            .checked_add(thread_bytes)
            .and_then(|bytes| bytes.checked_add(stack_bytes))
            .ok_or(MatchError::CounterOverflow)
    }

    /// Run boolean search/full-match on borrowed UTF-8 with separate decode and
    /// VM meters. No input-sized decoded vector or byte-offset vector is built.
    pub(crate) fn is_match_checked(
        &self,
        text: &str,
        mode: crate::checked::runtime::MatchMode,
        limits: crate::checked::runtime::MatchLimits,
        decode_meter: &mut crate::checked::runtime::DecodeMeter,
        meter: &mut crate::checked::runtime::WorkMeter,
    ) -> Result<bool, crate::checked::runtime::MatchError> {
        use crate::checked::runtime::MatchError;

        let required_bytes = self.checked_workspace_bytes(limits.max_live_threads)?;
        if required_bytes > limits.max_working_memory_bytes {
            return Err(MatchError::WorkingMemoryLimitExceeded {
                required_bytes,
                limit_bytes: limits.max_working_memory_bytes,
            });
        }

        let n = self.insts.len();
        let mut clist = CheckedPcList::try_new(n, limits.max_live_threads)?;
        let mut nlist = CheckedPcList::try_new(n, limits.max_live_threads)?;
        let stack_capacity = n
            .checked_mul(2)
            .and_then(|count| count.checked_add(1))
            .ok_or(MatchError::CounterOverflow)?;
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(stack_capacity)
            .map_err(|_| MatchError::AllocationFailed {
                resource: "epsilon closure stack",
            })?;

        clist.clear()?;
        let mut chars = text.char_indices();
        let mut pos = 0usize;
        loop {
            let may_seed = match mode {
                crate::checked::runtime::MatchMode::FullMatch => pos == 0,
                crate::checked::runtime::MatchMode::Search => !(self.anchored_start && pos > 0),
            };
            if may_seed {
                self.add_checked_thread(
                    &mut clist,
                    0,
                    text,
                    pos,
                    &mut stack,
                    meter,
                    limits.max_live_threads,
                )?;
            }
            if clist.dense.is_empty()
                && (mode == crate::checked::runtime::MatchMode::FullMatch
                    || (mode == crate::checked::runtime::MatchMode::Search
                        && self.anchored_start
                        && pos > 0))
            {
                break;
            }

            let mut current_char = None;
            let mut current_decoded = false;
            nlist.clear()?;
            let mut i = 0;
            while i < clist.dense.len() {
                meter.charge()?;
                let pc = clist.dense[i];
                match &self.insts[pc] {
                    Inst::Char(c, _) => {
                        let ch = Self::checked_current_char(
                            text,
                            pos,
                            &mut chars,
                            &mut current_char,
                            &mut current_decoded,
                            decode_meter,
                        )?;
                        if ch == Some(*c) {
                            self.add_checked_thread(
                                &mut nlist,
                                pc + 1,
                                text,
                                pos.checked_add(c.len_utf8())
                                    .ok_or(MatchError::CounterOverflow)?,
                                &mut stack,
                                meter,
                                limits.max_live_threads,
                            )?;
                        }
                    }
                    Inst::Any { .. } => {
                        let ch = Self::checked_current_char(
                            text,
                            pos,
                            &mut chars,
                            &mut current_char,
                            &mut current_decoded,
                            decode_meter,
                        )?;
                        if ch.is_some_and(|scalar| scalar != '\n') {
                            let scalar = ch.ok_or(MatchError::CounterOverflow)?;
                            self.add_checked_thread(
                                &mut nlist,
                                pc + 1,
                                text,
                                pos.checked_add(scalar.len_utf8())
                                    .ok_or(MatchError::CounterOverflow)?,
                                &mut stack,
                                meter,
                                limits.max_live_threads,
                            )?;
                        }
                    }
                    Inst::Class(class, _) => {
                        let ch = Self::checked_current_char(
                            text,
                            pos,
                            &mut chars,
                            &mut current_char,
                            &mut current_decoded,
                            decode_meter,
                        )?;
                        let class_matches = match ch {
                            Some(scalar) => self.class_matches_checked(class, scalar, meter)?,
                            None => false,
                        };
                        if class_matches {
                            let scalar = ch.ok_or(MatchError::CounterOverflow)?;
                            self.add_checked_thread(
                                &mut nlist,
                                pc + 1,
                                text,
                                pos.checked_add(scalar.len_utf8())
                                    .ok_or(MatchError::CounterOverflow)?,
                                &mut stack,
                                meter,
                                limits.max_live_threads,
                            )?;
                        }
                    }
                    Inst::Match => {
                        if mode == crate::checked::runtime::MatchMode::Search || pos == text.len() {
                            return Ok(true);
                        }
                    }
                    Inst::Assert(_) | Inst::Split(_, _) | Inst::Jmp(_) | Inst::Save(_) => {}
                }
                i += 1;
            }

            std::mem::swap(&mut clist, &mut nlist);
            if pos >= text.len() {
                break;
            }
            let scalar = match current_char {
                Some(ch) => ch,
                None => {
                    decode_meter.charge()?;
                    let (byte, ch) = chars.next().ok_or(MatchError::CounterOverflow)?;
                    if byte != pos {
                        return Err(MatchError::CounterOverflow);
                    }
                    ch
                }
            };
            pos = pos
                .checked_add(scalar.len_utf8())
                .ok_or(MatchError::CounterOverflow)?;
        }
        Ok(false)
    }

    /// Decode the current scalar at most once for all active threads at this byte
    /// position. Charge the independent decode budget before advancing the UTF-8
    /// iterator. The `&str` invariant guarantees a scalar at every in-range offset.
    fn checked_current_char(
        text: &str,
        pos: usize,
        chars: &mut std::str::CharIndices<'_>,
        current_char: &mut Option<char>,
        current_decoded: &mut bool,
        decode_meter: &mut crate::checked::runtime::DecodeMeter,
    ) -> Result<Option<char>, crate::checked::runtime::MatchError> {
        use crate::checked::runtime::MatchError;

        if pos >= text.len() {
            return Ok(None);
        }
        if !*current_decoded {
            decode_meter.charge()?;
            let (byte, ch) = chars.next().ok_or(MatchError::CounterOverflow)?;
            if byte != pos {
                return Err(MatchError::CounterOverflow);
            }
            *current_char = Some(ch);
            *current_decoded = true;
        }
        Ok(*current_char)
    }

    /// Checked v0 admits explicit scalar ranges only. Charge every binary-search
    /// comparison so long classes cannot hide work inside one VM transition.
    fn class_matches_checked(
        &self,
        class: &SharedClass,
        ch: char,
        meter: &mut crate::checked::runtime::WorkMeter,
    ) -> Result<bool, crate::checked::runtime::MatchError> {
        let mut low = 0;
        let mut high = class.ranges.len();
        while low < high {
            meter.charge()?;
            let mid = low + (high - low) / 2;
            let range = class.ranges[mid];
            match scalar_range_relation(u32::from(ch), u32::from(range.start), u32::from(range.end))
            {
                0 => high = mid,
                1 => return Ok(!class.negated),
                2 => low = mid + 1,
                _ => unreachable!("scalar range relation has three result codes"),
            }
        }
        Ok(class.negated)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_checked_thread(
        &self,
        list: &mut CheckedPcList,
        start: usize,
        text: &str,
        pos: usize,
        stack: &mut Vec<usize>,
        meter: &mut crate::checked::runtime::WorkMeter,
        max_live_threads: usize,
    ) -> Result<(), crate::checked::runtime::MatchError> {
        stack.clear();
        stack.push(start);
        while !stack.is_empty() {
            meter.charge()?;
            let pc = stack
                .pop()
                .ok_or(crate::checked::runtime::MatchError::CounterOverflow)?;
            if list.contains(pc) {
                continue;
            }
            list.mark(pc);
            match &self.insts[pc] {
                Inst::Jmp(target) => stack.push(*target),
                Inst::Split(a, b) => {
                    stack.push(*b);
                    stack.push(*a);
                }
                Inst::Save(_) => stack.push(pc + 1),
                Inst::Assert(assertion) => {
                    let holds = match assertion {
                        Assertion::StartText => pos == 0,
                        Assertion::EndText => pos == text.len(),
                        // Never emitted for checked patterns, which
                        // `validate_checked_program` enforces.
                        Assertion::StartLine
                        | Assertion::EndLine
                        | Assertion::WordBoundary
                        | Assertion::NotWordBoundary => false,
                    };
                    if holds {
                        stack.push(pc + 1);
                    }
                }
                Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {
                    list.add(pc, max_live_threads)?;
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod checked_program_validation_tests {
    use super::{
        anchor_after_group_limit, compile_with_anchor_static, map_checked_emit_error,
        validate_checked_program, CheckedCompileError, Inst, Program, ProgramInvariant,
        SharedClass, StaticCompileError, MAX_GROUPS,
    };
    use crate::ast::{self, Assertion, ClassRange};

    fn program(body: Vec<Inst>) -> Program {
        let mut insts = Vec::with_capacity(body.len() + 3);
        insts.push(Inst::Save(0));
        insts.extend(body);
        insts.push(Inst::Save(1));
        insts.push(Inst::Match);
        Program {
            insts,
            unicode: true,
            anchored_start: false,
            slot_count: 2,
        }
    }

    fn expect(program: &Program, slots: usize, anchored: bool, expected: ProgramInvariant) {
        assert_eq!(
            validate(
                program,
                program.insts.len(),
                range_count(program),
                slots,
                anchored
            ),
            Err(expected)
        );
    }

    fn range_count(program: &Program) -> usize {
        program
            .insts
            .iter()
            .map(|inst| match inst {
                Inst::Class(class, _) => class.ranges.len(),
                _ => 0,
            })
            .sum()
    }

    fn validate(
        program: &Program,
        expected_instructions: usize,
        expected_ranges: usize,
        slots: usize,
        anchored: bool,
    ) -> Result<(), ProgramInvariant> {
        validate_checked_program(
            program,
            expected_instructions,
            expected_ranges,
            slots,
            anchored,
        )
    }

    fn range(start: char, end: char) -> ClassRange {
        ClassRange { start, end }
    }

    fn class(ranges: Vec<ClassRange>) -> Inst {
        Inst::Class(
            SharedClass {
                negated: false,
                ranges: ranges.into(),
            },
            false,
        )
    }

    #[test]
    fn validates_minimal_program_and_epsilon_cycles() {
        let empty = program(Vec::new());
        assert!(validate(&empty, empty.insts.len(), 0, 2, false).is_ok());
        let cycle = program(vec![Inst::Split(1, 2), Inst::Jmp(1)]);
        assert!(validate(&cycle, cycle.insts.len(), 0, 2, false).is_ok());
    }

    #[test]
    fn rejects_program_framing_and_each_control_edge_kind() {
        let too_short = Program {
            insts: vec![Inst::Save(0), Inst::Match],
            ..program(Vec::new())
        };
        expect(&too_short, 2, false, ProgramInvariant::TooShort);
        expect(
            &Program {
                insts: vec![Inst::Save(1), Inst::Save(1), Inst::Match],
                ..program(Vec::new())
            },
            2,
            false,
            ProgramInvariant::EntryWrapper,
        );
        expect(
            &Program {
                insts: vec![Inst::Save(0), Inst::Save(0), Inst::Match],
                ..program(Vec::new())
            },
            2,
            false,
            ProgramInvariant::ExitWrapper,
        );
        expect(
            &Program {
                insts: vec![Inst::Save(0), Inst::Save(1), Inst::Jmp(2)],
                ..program(Vec::new())
            },
            2,
            false,
            ProgramInvariant::MatchWrapper,
        );
        expect(
            &Program {
                insts: vec![Inst::Save(0), Inst::Save(1), Inst::Char('x', false)],
                ..program(Vec::new())
            },
            2,
            false,
            ProgramInvariant::Fallthrough,
        );
        expect(
            &program(vec![Inst::Jmp(usize::MAX)]),
            2,
            false,
            ProgramInvariant::JumpTarget,
        );
        expect(
            &program(vec![Inst::Split(usize::MAX, 1)]),
            2,
            false,
            ProgramInvariant::SplitTarget,
        );
        expect(
            &program(vec![Inst::Split(1, usize::MAX)]),
            2,
            false,
            ProgramInvariant::SplitTarget,
        );
    }

    #[test]
    fn rejects_slot_and_class_payload_invariants() {
        let bad_count = Program {
            slot_count: 3,
            ..program(Vec::new())
        };
        expect(&bad_count, 2, false, ProgramInvariant::SlotCount);
        expect(
            &program(vec![Inst::Save(2)]),
            2,
            false,
            ProgramInvariant::SaveSlot,
        );
        expect(
            &program(vec![class(Vec::new())]),
            2,
            false,
            ProgramInvariant::EmptyClass,
        );
        for ranges in [
            vec![range('z', 'a')],
            vec![range('a', 'd'), range('c', 'e')],
            vec![range('a', 'b'), range('b', 'c')],
            vec![range('m', 'n'), range('a', 'b')],
        ] {
            expect(
                &program(vec![class(ranges)]),
                2,
                false,
                ProgramInvariant::ClassRangeOrder,
            );
        }
    }

    #[test]
    fn checks_unreachable_instructions_assertions_and_closed_flags() {
        let unreachable = program(vec![Inst::Jmp(4), Inst::Split(usize::MAX, 1)]);
        expect(&unreachable, 2, false, ProgramInvariant::SplitTarget);
        expect(
            &program(vec![Inst::Assert(Assertion::WordBoundary)]),
            2,
            false,
            ProgramInvariant::UnsupportedAssertion,
        );
        for folded in [
            Inst::Char('a', true),
            Inst::Class(
                SharedClass {
                    negated: false,
                    ranges: vec![range('a', 'b')].into(),
                },
                true,
            ),
        ] {
            expect(
                &program(vec![folded]),
                2,
                false,
                ProgramInvariant::CaseInsensitive,
            );
        }
        let unicode_off = Program {
            unicode: false,
            ..program(Vec::new())
        };
        expect(&unicode_off, 2, false, ProgramInvariant::UnicodeMode);
        expect(
            &program(vec![Inst::Any { dot_all: true }]),
            2,
            false,
            ProgramInvariant::DotAll,
        );
        let wrong_anchor = Program {
            anchored_start: true,
            ..program(Vec::new())
        };
        expect(&wrong_anchor, 2, false, ProgramInvariant::AnchoredStart);
    }

    #[test]
    fn checks_group_slot_count_and_allows_valid_group_saves() {
        let grouped = Program {
            slot_count: 4,
            ..program(vec![Inst::Save(2), Inst::Char('g', false), Inst::Save(3)])
        };
        assert!(validate(&grouped, grouped.insts.len(), 0, 4, false).is_ok());
        expect(&grouped, 6, false, ProgramInvariant::SlotCount);
    }

    #[test]
    fn count_guards_stop_before_scanning_unprecharged_output() {
        let base = program(Vec::new());
        expect_count(
            &base,
            base.insts.len() + 1,
            0,
            ProgramInvariant::InstructionCount,
        );
        expect_count(
            &base,
            base.insts.len() - 1,
            0,
            ProgramInvariant::InstructionCount,
        );

        let extra_ranges = program(vec![class(vec![range('a', 'b'), range('d', 'e')])]);
        expect_count(
            &extra_ranges,
            extra_ranges.insts.len(),
            1,
            ProgramInvariant::RangeCount,
        );

        let fewer_ranges = program(vec![class(vec![range('a', 'b')])]);
        expect_count(
            &fewer_ranges,
            fewer_ranges.insts.len(),
            2,
            ProgramInvariant::RangeCount,
        );
    }

    #[test]
    fn checked_emitter_failure_maps_without_a_legacy_string() {
        let failure =
            compile_with_anchor_static(&ast::Ast::Literal('x'), 0, ast::Flags::default(), 3, false)
                .unwrap_err();
        assert_eq!(
            failure,
            StaticCompileError::TooManyInstructions { limit: 3 }
        );
        assert_eq!(
            map_checked_emit_error(failure),
            CheckedCompileError::Invariant
        );
        assert_eq!(
            StaticCompileError::TooManyInstructions { limit: 3 }
                .into_parse_error()
                .0,
            "compiled program too large (> 3 instructions)"
        );
        assert_eq!(
            StaticCompileError::TooManyGroups.into_parse_error().0,
            "too many capture groups (> 1000)"
        );
    }

    #[test]
    fn public_group_limit_short_circuits_anchor_derivation() {
        let result = anchor_after_group_limit(&ast::Ast::Empty, MAX_GROUPS + 1, |_| {
            panic!("anchor traversal must not run after the group limit fails")
        });
        assert_eq!(result, Err(StaticCompileError::TooManyGroups));
        assert_eq!(
            super::compile(&ast::Ast::Empty, MAX_GROUPS + 1, ast::Flags::default(), 16,)
                .unwrap_err()
                .0,
            "too many capture groups (> 1000)"
        );
    }

    fn expect_count(
        program: &Program,
        expected_instructions: usize,
        expected_ranges: usize,
        expected: ProgramInvariant,
    ) {
        assert_eq!(
            validate(program, expected_instructions, expected_ranges, 2, false),
            Err(expected)
        );
    }
}

#[cfg(test)]
mod micro_nfa_model_tests {
    use super::{compile_checked, Inst, Program};
    use crate::ast;
    use crate::checked::runtime::{DecodeMeter, MatchError, MatchLimits, MatchMode, WorkMeter};
    use crate::checked::CompileLimits;
    use std::collections::BTreeSet;

    const FIXTURES: [(&str, usize); 3] = [("", 3), ("a|a", 7), ("(?:a?)*b", 8)];

    fn checked_program(source: &str) -> Program {
        let limits = CompileLimits::default();
        let (ast, groups, flags) = ast::parse_checked(
            source,
            limits.max_parse_steps,
            limits.max_ast_nodes,
            limits.max_nesting,
            limits.max_repeat,
        )
        .expect("fixture is admitted by the checked parser");
        compile_checked(
            &ast,
            groups,
            flags,
            limits.max_compile_steps,
            limits.max_instructions,
        )
        .expect("fixture is admitted by the checked compiler")
    }

    fn assert_fixture_shape(program: &Program, source: &str, expected_instructions: usize) {
        assert_eq!(program.insts.len(), expected_instructions, "{source:?}");
        assert!(matches!(&program.insts[0], Inst::Save(0)));
        assert!(matches!(
            &program.insts[expected_instructions - 2],
            Inst::Save(1)
        ));
        assert!(matches!(
            &program.insts[expected_instructions - 1],
            Inst::Match
        ));
        for (pc, inst) in program.insts.iter().enumerate() {
            match inst {
                Inst::Jmp(target) => assert!(*target < expected_instructions, "pc {pc}"),
                Inst::Split(first, second) => {
                    assert!(*first < expected_instructions, "pc {pc}");
                    assert!(*second < expected_instructions, "pc {pc}");
                }
                Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) => {
                    assert!(pc + 1 < expected_instructions, "pc {pc} falls off program");
                }
                Inst::Assert(_) | Inst::Save(_) | Inst::Match => {}
            }
        }
        match source {
            "" => {
                assert!(matches!(
                    program.insts.as_slice(),
                    [Inst::Save(0), Inst::Save(1), Inst::Match]
                ));
            }
            "a|a" => {
                assert!(matches!(
                    program.insts.as_slice(),
                    [
                        Inst::Save(0),
                        Inst::Split(2, 4),
                        Inst::Char('a', false),
                        Inst::Jmp(5),
                        Inst::Char('a', false),
                        Inst::Save(1),
                        Inst::Match
                    ]
                ));
            }
            "(?:a?)*b" => {
                assert!(matches!(
                    program.insts.as_slice(),
                    [
                        Inst::Save(0),
                        Inst::Split(2, 5),
                        Inst::Split(3, 4),
                        Inst::Char('a', false),
                        Inst::Split(2, 5),
                        Inst::Char('b', false),
                        Inst::Save(1),
                        Inst::Match
                    ]
                ));
            }
            _ => unreachable!("only finite fixed fixtures are admitted"),
        }
    }

    fn finite_inputs() -> Vec<String> {
        let mut inputs = Vec::new();
        for length in 0..=3 {
            for mask in 0..(1usize << length) {
                let mut input = String::new();
                for index in 0..length {
                    input.push(if (mask >> index) & 1 == 0 { 'a' } else { 'b' });
                }
                inputs.push(input);
            }
        }
        assert_eq!(inputs.len(), 15);
        inputs
    }

    fn epsilon_closure(program: &Program, seeds: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut states = seeds.clone();
        loop {
            let before = states.len();
            for pc in 0..program.insts.len() {
                if !states.contains(&pc) {
                    continue;
                }
                match &program.insts[pc] {
                    Inst::Save(_) => {
                        assert!(pc + 1 < program.insts.len());
                        states.insert(pc + 1);
                    }
                    Inst::Jmp(target) => {
                        states.insert(*target);
                    }
                    Inst::Split(first, second) => {
                        states.insert(*first);
                        states.insert(*second);
                    }
                    Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {}
                    Inst::Assert(_) => panic!("assertions are outside this finite oracle domain"),
                }
            }
            if states.len() == before {
                return states;
            }
        }
    }

    fn product_oracle(program: &Program, text: &str, mode: MatchMode) -> (bool, usize) {
        assert!(
            !program.anchored_start,
            "fixtures are intentionally unanchored"
        );
        let scalars: Vec<char> = text.chars().collect();
        let mut carried = BTreeSet::new();
        let mut peak_active = 0;
        for position in 0..=scalars.len() {
            let mut seeds = std::mem::take(&mut carried);
            if position == 0 || mode == MatchMode::Search {
                seeds.insert(0);
            }
            let closure = epsilon_closure(program, &seeds);
            let active: Vec<usize> = closure
                .iter()
                .copied()
                .filter(|pc| {
                    matches!(
                        &program.insts[*pc],
                        Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match
                    )
                })
                .collect();
            peak_active = peak_active.max(active.len());
            assert!(active.len() <= program.insts.len());
            let accepts = active
                .iter()
                .any(|pc| matches!(&program.insts[*pc], Inst::Match));
            if accepts && (mode == MatchMode::Search || position == scalars.len()) {
                return (true, peak_active);
            }
            if position == scalars.len() {
                break;
            }
            let scalar = scalars[position];
            for pc in active {
                match &program.insts[pc] {
                    Inst::Char(expected, _) if *expected == scalar => {
                        assert!(pc + 1 < program.insts.len());
                        carried.insert(pc + 1);
                    }
                    Inst::Char(..) | Inst::Any { .. } | Inst::Class(..) | Inst::Match => {}
                    Inst::Assert(_) | Inst::Save(_) | Inst::Split(_, _) | Inst::Jmp(_) => {
                        unreachable!()
                    }
                }
            }
        }
        (false, peak_active)
    }

    fn workspace_bytes(instruction_count: usize, max_live_threads: usize) -> usize {
        let n = instruction_count;
        let seen = 2 * n * std::mem::size_of::<u32>();
        let list_capacity = max_live_threads.min(n);
        let lists = 2 * list_capacity * std::mem::size_of::<usize>();
        let stack = (2 * n + 1) * std::mem::size_of::<usize>();
        seen + lists + stack
    }

    fn run(
        program: &Program,
        text: &str,
        mode: MatchMode,
        limits: MatchLimits,
    ) -> (Result<bool, MatchError>, usize) {
        let mut decoder = DecodeMeter::new(limits.max_decode_steps);
        let mut meter = WorkMeter::new(limits.max_match_steps);
        let result = program.is_match_checked(text, mode, limits, &mut decoder, &mut meter);
        (result, meter.used_steps())
    }

    fn test_limits(
        program: &Program,
        max_match_steps: usize,
        max_live_threads: usize,
    ) -> MatchLimits {
        MatchLimits {
            max_input_bytes: 3,
            max_decode_steps: 3,
            max_decoded_bytes: 0,
            max_match_steps,
            max_live_threads,
            max_working_memory_bytes: workspace_bytes(program.insts.len(), max_live_threads),
        }
    }

    #[test]
    fn finite_checked_graphs_agree_with_product_state_fixed_point_oracle() {
        let inputs = finite_inputs();
        let mut tuples_checked = 0usize;
        for (source, expected_count) in FIXTURES {
            let program = checked_program(source);
            assert_fixture_shape(&program, source, expected_count);
            for input in &inputs {
                for mode in [MatchMode::FullMatch, MatchMode::Search] {
                    let (expected, _oracle_peak) = product_oracle(&program, input, mode);
                    let limits = test_limits(&program, 4_096, program.insts.len());
                    let (actual, _) = run(&program, input, mode, limits);
                    assert_eq!(actual, Ok(expected), "{source:?} {input:?} {mode:?}");
                    tuples_checked += 1;
                }
            }
        }
        assert_eq!(tuples_checked, 90);
        eprintln!(
            "bounded VM model check: tuples={tuples_checked} graphs={} inputs={} modes=2; VM executed the three compiler-produced graphs and the separate fixed-point model checked their graph transitions. This is not compiler/source-semantic validation, arbitrary-program coverage, or proof of complete work charging.",
            FIXTURES.len(),
            inputs.len()
        );
    }

    #[test]
    fn epsilon_cycle_work_budget_has_exact_and_one_under_boundaries() {
        let program = checked_program("(?:a?)*b");
        assert_fixture_shape(&program, "(?:a?)*b", 8);
        let mut observed_steps = Vec::new();
        for (input, expected) in [("aab", true), ("aaa", false)] {
            assert_eq!(
                product_oracle(&program, input, MatchMode::FullMatch).0,
                expected
            );
            let base = test_limits(&program, 4_096, program.insts.len());
            let (result, used) = run(&program, input, MatchMode::FullMatch, base);
            assert_eq!(result, Ok(expected), "baseline {input:?}");
            assert!(used > 0);

            let exact = MatchLimits {
                max_match_steps: used,
                ..base
            };
            assert_eq!(
                run(&program, input, MatchMode::FullMatch, exact).0,
                Ok(expected),
                "exact charged-work budget {used} for {input:?}"
            );
            let one_under = MatchLimits {
                max_match_steps: used - 1,
                ..base
            };
            assert_eq!(
                run(&program, input, MatchMode::FullMatch, one_under).0,
                Err(MatchError::MatchLimitExceeded { limit: used - 1 }),
                "one-under charged-work budget must remain an error for {input:?}"
            );
            observed_steps.push(used);
        }
        eprintln!(
            "bounded VM work boundaries: nullable-cycle FullMatch measured steps for aab/aaa={observed_steps:?}; exact limits completed and one-under limits returned MatchLimitExceeded. This tests the meter's boundary for charged operations, not completeness of work charging."
        );
    }

    #[test]
    fn converged_split_states_have_exact_and_one_under_live_state_limits() {
        let program = checked_program("a|a");
        assert_fixture_shape(&program, "a|a", 7);
        let (expected, peak) = product_oracle(&program, "a", MatchMode::FullMatch);
        assert!(expected);
        assert_eq!(peak, 2, "both duplicate branches are distinct active PCs");
        let exact = test_limits(&program, 4_096, peak);
        assert_eq!(run(&program, "a", MatchMode::FullMatch, exact).0, Ok(true));
        let one_under = MatchLimits {
            max_live_threads: peak - 1,
            ..exact
        };
        assert_eq!(
            run(&program, "a", MatchMode::FullMatch, one_under).0,
            Err(MatchError::MatchStateLimitExceeded { limit: peak - 1 })
        );
        eprintln!(
            "bounded VM live-state boundary: a|a on a peak-per-list={peak}; exact limit completed and one-under returned MatchStateLimitExceeded."
        );
    }

    #[test]
    fn a_generation_that_wraps_forgets_every_mark() {
        let mut list = super::PcList::new(2);
        list.generation = u32::MAX - 1;
        list.clear();
        list.mark(0);
        assert!(list.contains(0) && !list.contains(1));
        // The next number would be 0, which an untouched entry holds.
        list.clear();
        assert!(!list.contains(0) && !list.contains(1));
        assert_eq!(list.generation, 1);
    }

    #[test]
    fn workspace_bound_has_exact_and_one_under_boundaries() {
        let program = checked_program("a");
        let instruction_count = program.insts.len();
        assert_eq!(instruction_count, 4);
        let exact_bytes = workspace_bytes(instruction_count, instruction_count);
        let exact = MatchLimits {
            max_input_bytes: 1,
            max_decode_steps: 1,
            max_decoded_bytes: 0,
            max_match_steps: 4_096,
            max_live_threads: instruction_count,
            max_working_memory_bytes: exact_bytes,
        };
        assert_eq!(run(&program, "a", MatchMode::FullMatch, exact).0, Ok(true));
        let one_under = MatchLimits {
            max_working_memory_bytes: exact_bytes - 1,
            ..exact
        };
        assert_eq!(
            run(&program, "a", MatchMode::FullMatch, one_under).0,
            Err(MatchError::WorkingMemoryLimitExceeded {
                required_bytes: exact_bytes,
                limit_bytes: exact_bytes - 1,
            })
        );
        eprintln!(
            "bounded VM workspace boundary: literal a instructions={instruction_count}, logical bytes={exact_bytes}; exact limit completed and one-byte-under returned WorkingMemoryLimitExceeded."
        );
    }
}
