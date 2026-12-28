//! # Derivation-level unambiguity before a capture (`SFX-PRIM-006`)
//!
//! `the same text as NAME` compares text with what a capture recorded. SAFEX20
//! §7.3 asks that everything from the start of the match up to and including
//! that capture can read any text in **one way only**: not merely one result,
//! one derivation. `a* a*` then a capture is refused, although no capture can
//! tell its two splits apart.
//!
//! ## The question, on the program
//!
//! The program is a nondeterministic automaton. The prefix of a capture is
//! every path from instruction 0 to the `Save` that closes it (the *target*).
//! It is ambiguous when two different paths read the same text to the target.
//!
//! ```text
//! 1. two ways without reading:  from one point, two paths (or a loop) lead to
//!                               the same instruction, which can still reach
//!                               the target;
//! 2. two ways while reading:    two readers in step on one text, having been
//!                               at different instructions at least once,
//!                               both arrive at the target.
//! ```
//!
//! With (1) ruled out, two paths differ exactly when the instructions they
//! read at differ, which is what (2) looks for.
//!
//! ## Only more careful than the truth
//!
//! The program is the check's form: a later-read `the same text as` is a copy
//! of its capture's sub-language, and a `text up to` is written out. Position
//! tests, and the obligation a `text up to` leaves behind, are taken to
//! **pass**. That only adds paths, so a prefix found unambiguous is
//! unambiguous; a prefix refused may have been refused for a path that a test
//! forbids.
//!
//! Every instruction visited and every pair of readers is charged to the
//! check's budgets, and running out is "not analysed".

use super::search::{Budget, Exhausted, GROWTH};
use crate::program::{Inst, Program};
use std::collections::BTreeSet;
use std::mem::size_of;

/// Where a reader that consumes nothing can go from `pc`, or `None` if `pc`
/// consumes a character.
fn silent(program: &Program, pc: usize) -> Option<[Option<usize>; 2]> {
    match *program.insts.get(pc)? {
        Inst::Char(_) | Inst::Class(_) => None,
        Inst::Split(a, b) => Some([Some(a), Some(b)]),
        Inst::Jmp(to) => Some([Some(to), None]),
        Inst::Assert(_) | Inst::Save(_) | Inst::Oblige(..) => Some([Some(pc + 1), None]),
        // `Match` leads nowhere. The check's form holds none of the others.
        _ => Some([None, None]),
    }
}

/// The characters `pc` consumes, as sorted ranges.
fn ranges<'a>(program: &'a Program, pc: usize, one: &'a mut [(u32, u32); 1]) -> &'a [(u32, u32)] {
    match program.insts.get(pc) {
        Some(&Inst::Char(c)) => {
            one[0] = (u32::from(c), u32::from(c));
            one
        }
        Some(&Inst::Class(i)) => program.classes.get(i).map_or(&[], |c| c),
        _ => &[],
    }
}

/// Can one character be consumed at both `a` and `b`?
fn overlap(program: &Program, a: usize, b: usize, budget: &mut Budget) -> Result<bool, Exhausted> {
    let (mut one_a, mut one_b) = ([(0, 0)], [(0, 0)]);
    let (mut left, mut right) = (
        ranges(program, a, &mut one_a),
        ranges(program, b, &mut one_b),
    );
    while let (Some(&(low_a, high_a)), Some(&(low_b, high_b))) = (left.first(), right.first()) {
        budget.charge(1)?;
        if high_a < low_b {
            left = &left[1..];
        } else if high_b < low_a {
            right = &right[1..];
        } else {
            return Ok(true);
        }
    }
    Ok(false)
}

fn filled<T: Clone>(value: T, length: usize, budget: &mut Budget) -> Result<Vec<T>, Exhausted> {
    budget.keep(length.saturating_mul(size_of::<T>()))?;
    let mut v = Vec::new();
    v.try_reserve_exact(length).map_err(|_| Exhausted)?;
    v.resize(length, value);
    Ok(v)
}

fn push<T>(to: &mut Vec<T>, item: T, budget: &mut Budget) -> Result<(), Exhausted> {
    // Vec starts with at least four elements (eight for byte elements).
    // Charge that floor before the first reserve, as well as growth headroom per
    // logical element for the old and new buffers during relocation. Popping never refunds these charges.
    let bytes = size_of::<T>();
    let initial = if to.capacity() == 0 {
        bytes.saturating_mul(if bytes == 1 { 8 } else { 4 })
    } else {
        0
    };
    budget.keep(bytes.saturating_mul(GROWTH).saturating_add(initial))?;
    to.try_reserve(1).map_err(|_| Exhausted)?;
    to.push(item);
    Ok(())
}

/// Which instructions can still reach `target`.
fn reaches(program: &Program, target: usize, budget: &mut Budget) -> Result<Vec<bool>, Exhausted> {
    let count = program.insts.len();
    let mut into: Vec<Vec<usize>> = filled(Vec::new(), count, budget)?;
    for pc in 0..count {
        budget.charge(1)?;
        let next = silent(program, pc).unwrap_or([Some(pc + 1), None]);
        for to in next.into_iter().flatten() {
            if let Some(list) = into.get_mut(to) {
                push(list, pc, budget)?;
            }
        }
    }
    let mut live = filled(false, count, budget)?;
    let mut work = Vec::new();
    push(&mut work, target, budget)?;
    while let Some(pc) = work.pop() {
        budget.charge(1)?;
        let Some(seen) = live.get_mut(pc) else {
            continue;
        };
        if !*seen {
            *seen = true;
            for &from in &into[pc] {
                push(&mut work, from, budget)?;
            }
        }
    }
    Ok(live)
}

/// The places a reader starting at `from` can next stop: instructions that
/// consume, and the target. `None` if there are two silent ways to one live
/// instruction, or a silent loop through one.
struct Closure<'a> {
    program: &'a Program,
    target: usize,
    live: Vec<bool>,
    /// The closure that last visited each instruction.
    seen: Vec<u64>,
    round: u64,
    work: Vec<usize>,
}

impl Closure<'_> {
    fn from(&mut self, from: usize, budget: &mut Budget) -> Result<Option<Vec<usize>>, Exhausted> {
        self.round += 1;
        self.work.clear();
        let mut leaves = Vec::new();
        push(&mut self.work, from, budget)?;
        while let Some(pc) = self.work.pop() {
            budget.charge(1)?;
            if !self.live.get(pc).copied().unwrap_or(false) {
                continue;
            }
            if self.seen[pc] == self.round {
                return Ok(None);
            }
            self.seen[pc] = self.round;
            match silent(self.program, pc) {
                // The target is where the prefix ends.
                _ if pc == self.target => push(&mut leaves, pc, budget)?,
                None => push(&mut leaves, pc, budget)?,
                Some(next) => {
                    for to in next.into_iter().flatten() {
                        push(&mut self.work, to, budget)?;
                    }
                }
            }
        }
        Ok(Some(leaves))
    }
}

/// Can the paths from instruction 0 to `target` read every text in at most one
/// way?
pub(super) fn unambiguous_up_to(
    program: &Program,
    target: usize,
    budget: &mut Budget,
) -> Result<bool, Exhausted> {
    let count = program.insts.len();
    let mut closure = Closure {
        program,
        target,
        live: reaches(program, target, budget)?,
        seen: filled(0, count, budget)?,
        round: 0,
        work: Vec::new(),
    };
    // (reader, reader, have they ever been apart?)
    let mut seen: BTreeSet<(usize, usize, bool)> = BTreeSet::new();
    let mut work: Vec<(usize, usize, bool)> = Vec::new();
    let mut add = |leaves_a: &[usize],
                   leaves_b: &[usize],
                   apart: bool,
                   work: &mut Vec<(usize, usize, bool)>,
                   budget: &mut Budget|
     -> Result<(), Exhausted> {
        for &a in leaves_a {
            for &b in leaves_b {
                budget.charge(1)?;
                let state = (a, b, apart || a != b);
                if !seen.contains(&state) {
                    budget.keep(3 * size_of::<(usize, usize, bool)>())?;
                    seen.insert(state);
                    push(work, state, budget)?;
                }
            }
        }
        Ok(())
    };
    let Some(start) = closure.from(0, budget)? else {
        return Ok(false);
    };
    add(&start, &start, false, &mut work, budget)?;
    while let Some((a, b, apart)) = work.pop() {
        if a == target || b == target {
            if a == b && apart {
                return Ok(false);
            }
            continue;
        }
        if !overlap(program, a, b, budget)? {
            continue;
        }
        let (Some(next_a), Some(next_b)) =
            (closure.from(a + 1, budget)?, closure.from(b + 1, budget)?)
        else {
            return Ok(false);
        };
        add(&next_a, &next_b, apart, &mut work, budget)?;
    }
    Ok(true)
}

#[cfg(test)]
mod allocation_tests {
    use super::*;

    // Check actual container capacity, independently of the accounting formula.
    // Most reverse-edge lists contain a single usize; the first reserve matters.
    #[test]
    fn vector_capacity_is_paid_for_before_and_after_growth() {
        let mut budget = Budget::new(u64::MAX - 1, 8192);
        let mut values = Vec::<usize>::new();
        for value in 0..64 {
            let old = values.capacity();
            push(&mut values, value, &mut budget).unwrap_or_else(|_| panic!("budget"));
            let charged = 8192 - budget.bytes_left();
            let possible_peak = if values.capacity() > old {
                old + values.capacity()
            } else {
                values.capacity()
            };
            assert!(possible_peak * size_of::<usize>() <= charged as usize);
        }
    }
}
