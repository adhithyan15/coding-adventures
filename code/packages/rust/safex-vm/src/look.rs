//! # `after` and `before`: a bounded look at the text next door
//!
//! A window asks whether some text ending here (`after X`) or starting here
//! (`before X`) matches `X`. It consumes nothing.
//!
//! `X` is lowered to a few instructions of its own, which follow the `Look`
//! instruction and end with `Match`. For `after X` the code is **reversed**
//! (the last character of `X` first), so that both directions are the same
//! small simulation, walking away from the position:
//!
//! ```text
//!   after "ab"      text  . . a b | . . .        code: b a Match
//!                              <---
//!   before "ab"     text  . . . . | a b . .      code: a b Match
//!                                  --->
//! ```
//!
//! Every thread of the window starts at the position itself and reads one
//! character a round, so there is one list of threads per round and no thread
//! is ever added twice. `X` matches at most `L` characters
//! (`max_context_chars`), so there are at most `L + 1` rounds, and the work of
//! one test is at most `(L + 1) × the weight of the code`: the cost factor `L`
//! of SAFEX21 §5.1.
//!
//! Position tests inside the window are answered at their real offsets. Under
//! `each line` the window ends at a line break, as if the text did.

use crate::class::{self, AsciiSet};
use crate::error::MatchError;
use crate::ir::Extent;
use crate::program::{Inst, Program};
use crate::vm::{frozen, holds};

/// The lists one window simulation uses, reused from test to test.
#[derive(Default)]
pub(crate) struct Scratch {
    /// `seen[pc] == generation`: `pc` already ran in this round.
    seen: Vec<u64>,
    generation: u64,
    stack: Vec<usize>,
    waiting: Vec<usize>,
}

impl Scratch {
    /// The bytes [`Scratch::new`] reserves for `program`.
    pub(crate) fn bytes(program: &Program) -> Option<u64> {
        if program.looks.is_empty() {
            return Some(0);
        }
        // A fixed size, not the build's (see [`frozen`]).
        let word = frozen::WORD;
        let code = program.longest_look() as u64;
        // `seen` is one word an instruction; the stack holds each round's
        // starts and two successors of each instruction run.
        (program.insts.len() as u64 + 4 * code + 1).checked_mul(word)
    }

    pub(crate) fn new(program: &Program) -> Result<Self, MatchError> {
        let mut scratch = Self::default();
        if program.looks.is_empty() {
            return Ok(scratch);
        }
        let code = program.longest_look();
        let failed = |_| MatchError::AllocationFailed;
        scratch
            .seen
            .try_reserve_exact(program.insts.len())
            .map_err(failed)?;
        scratch.seen.resize(program.insts.len(), 0);
        scratch
            .stack
            .try_reserve_exact(3 * code + 1)
            .map_err(failed)?;
        scratch.waiting.try_reserve_exact(code).map_err(failed)?;
        Ok(scratch)
    }

    /// Does the window of the `Look` at `pc` pass at byte `at`? `charge` is
    /// given the weight of every instruction run, before it runs.
    // One simulation's inputs; a struct for them would be built at every call.
    // Keep the window dispatcher out of the already-large search loop.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn test<E>(
        &mut self,
        program: &Program,
        class_sets: &[AsciiSet],
        text: &str,
        pc: usize,
        window: usize,
        at: usize,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<bool, E> {
        let look = program.looks[window];
        if let Some(atom) = single_atom(program, pc, look.exit) {
            // This is exactly the interpreter's charge sequence: the atom
            // first, and Match only after it accepts one adjacent scalar.
            charge(program.weight(atom))?;
            let next = if look.behind {
                text[..at].chars().next_back()
            } else {
                text[at..].chars().next()
            };
            let lines = matches!(program.extent, Extent::EachLine(_));
            let accepts = next
                .filter(|&c| !(lines && matches!(c, '\n' | '\r')))
                .is_some_and(|c| match atom {
                    Inst::Char(expected) => c == expected,
                    Inst::Class(class) => {
                        class::contains(class_sets.get(class), &program.classes[class], c)
                    }
                    _ => false,
                });
            if accepts {
                charge(program.weight(Inst::Match))?;
            }
            return Ok(accepts != look.negated);
        }
        self.interpreted(program, class_sets, text, pc, window, at, charge)
    }

    /// The general interpreter is also the independent test reference for
    /// specialized windows. Each call initializes its lists and generation;
    /// a direct test need not modify this scratch between general calls.
    // A general window keeps its own interpreter and stack-frame layout.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn interpreted<E>(
        &mut self,
        program: &Program,
        class_sets: &[AsciiSet],
        text: &str,
        pc: usize,
        window: usize,
        at: usize,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<bool, E> {
        let look = program.looks[window];
        let lines = matches!(program.extent, Extent::EachLine(_));
        let mut cursor = at;
        self.waiting.clear();
        self.stack.clear();
        self.stack.push(pc + 1);
        let found = loop {
            self.generation += 1;
            let mut found = false;
            while let Some(pc) = self.stack.pop() {
                if self.seen[pc] == self.generation {
                    continue;
                }
                self.seen[pc] = self.generation;
                let inst = program.insts[pc];
                charge(program.weight(inst))?;
                match inst {
                    Inst::Char(_) | Inst::Class(_) => self.waiting.push(pc),
                    Inst::Match => found = true,
                    Inst::Jmp(target) => self.stack.push(target),
                    Inst::Split(first, second) => {
                        self.stack.push(second);
                        self.stack.push(first);
                    }
                    Inst::Assert(assertion) if holds(assertion, text, cursor) => {
                        self.stack.push(pc + 1);
                    }
                    // A test that fails ends the thread. The program validator
                    // allows nothing else in a window.
                    _ => {}
                }
            }
            if found || self.waiting.is_empty() {
                break found;
            }
            let next = if look.behind {
                text[..cursor].chars().next_back()
            } else {
                text[cursor..].chars().next()
            };
            let Some(c) = next.filter(|&c| !(lines && matches!(c, '\n' | '\r'))) else {
                break false;
            };
            cursor = if look.behind {
                cursor - c.len_utf8()
            } else {
                cursor + c.len_utf8()
            };
            for pc in self.waiting.drain(..) {
                let accepts = match program.insts[pc] {
                    Inst::Char(expected) => expected == c,
                    Inst::Class(class) => {
                        class::contains(class_sets.get(class), &program.classes[class], c)
                    }
                    _ => false,
                };
                if accepts {
                    self.stack.push(pc + 1);
                }
            }
        };
        Ok(found != look.negated)
    }
}

/// No assertion, jump, alternative or nested window is bypassed: recognize
/// only an entire two-instruction body ending at this window's declared exit.
fn single_atom(program: &Program, pc: usize, exit: usize) -> Option<Inst> {
    let code = program.insts.get(pc.checked_add(1)?..exit)?;
    match code {
        [atom @ (Inst::Char(_) | Inst::Class(_)), Inst::Match] => Some(*atom),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::LineFamily;
    use crate::{CheckedPattern, Ir, Limits};

    fn checked(extent: Extent, behind: bool, negated: bool, shape: usize) -> CheckedPattern {
        let mut ir = Ir::new();
        let atom = match shape {
            0 => ir.literal("x"),
            1 => ir.literal("é"),
            2 => ir.literal("\r"),
            _ => ir.set(&[('\n', '\r'), ('a', 'z'), ('α', 'ω')]),
        };
        let first = ir.context(behind, negated, atom);
        // Mix direct and general windows through the same scratch object.
        let pair = ir.literal("xy");
        let second = ir.context(!behind, !negated, pair);
        let root = ir.seq(&[first, second]);
        CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).unwrap()
    }

    #[test]
    fn direct_windows_match_the_interpreter_and_charge_sequence() {
        let mut comparisons = 0;
        for extent in [Extent::Search, Extent::EachLine(LineFamily::Safex)] {
            for behind in [false, true] {
                for negated in [false, true] {
                    for shape in 0..4 {
                        let checked = checked(extent, behind, negated, shape);
                        let program = checked.program();
                        let maps = class::ascii_sets(program);
                        let mut direct = Scratch::new(program).unwrap();
                        let mut reference = Scratch::new(program).unwrap();
                        let mut specialized = false;
                        let mut general = false;
                        for text in ["", "x", "xy", "éλx", "a\r\nαz", "\r\nxé"] {
                            for at in text
                                .char_indices()
                                .map(|(i, _)| i)
                                .chain(std::iter::once(text.len()))
                            {
                                for (pc, inst) in program.insts.iter().enumerate() {
                                    let Inst::Look(window) = *inst else {
                                        continue;
                                    };
                                    specialized |=
                                        single_atom(program, pc, program.looks[window].exit)
                                            .is_some();
                                    general |= single_atom(program, pc, program.looks[window].exit)
                                        .is_none();
                                    let mut a = Vec::new();
                                    let mut b = Vec::new();
                                    let got = direct
                                        .test(program, &maps, text, pc, window, at, |cost| {
                                            a.push(cost);
                                            Ok::<(), ()>(())
                                        })
                                        .unwrap();
                                    let want = reference
                                        .interpreted(program, &maps, text, pc, window, at, |cost| {
                                            b.push(cost);
                                            Ok::<(), ()>(())
                                        })
                                        .unwrap();
                                    assert_eq!(
                                        got, want,
                                        "{extent:?} {behind} {negated} {shape} {text:?} {at}"
                                    );
                                    assert_eq!(a, b, "charge order and amount");
                                    comparisons += 1;
                                }
                            }
                        }
                        assert!(specialized && general);
                    }
                }
            }
        }
        assert!(comparisons > 1_000);
    }

    #[test]
    fn budget_cutoffs_match_the_general_interpreter() {
        for behind in [false, true] {
            for negated in [false, true] {
                let checked = checked(Extent::Search, behind, negated, 3);
                let program = checked.program();
                let maps = class::ascii_sets(program);
                for text in ["", "a", "éα", "a\r\nz"] {
                    for at in text
                        .char_indices()
                        .map(|(i, _)| i)
                        .chain(std::iter::once(text.len()))
                    {
                        for (pc, inst) in program.insts.iter().enumerate() {
                            let Inst::Look(window) = *inst else {
                                continue;
                            };
                            for limit in 0_u64..=12 {
                                let mut a = Scratch::new(program).unwrap();
                                let mut b = Scratch::new(program).unwrap();
                                let (mut used_a, mut used_b) = (0_u64, 0_u64);
                                let got = a.test(program, &maps, text, pc, window, at, |cost| {
                                    used_a = used_a
                                        .checked_add(cost)
                                        .filter(|&n| n <= limit)
                                        .ok_or(limit)?;
                                    Ok::<(), u64>(())
                                });
                                let want =
                                    b.interpreted(program, &maps, text, pc, window, at, |cost| {
                                        used_b = used_b
                                            .checked_add(cost)
                                            .filter(|&n| n <= limit)
                                            .ok_or(limit)?;
                                        Ok::<(), u64>(())
                                    });
                                assert_eq!((got, used_a), (want, used_b));
                            }
                        }
                    }
                }
            }
        }
    }
}
