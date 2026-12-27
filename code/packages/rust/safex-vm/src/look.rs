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
        let lines = matches!(program.extent, Extent::EachLine(_));
        let mut cursor = at;
        self.waiting.clear();
        self.stack.clear();
        // Keep the next instruction off the stack. It is exactly the value
        // the old LIFO walk would pop next; older alternatives stay below it.
        // A linear path thus avoids a vector push followed by an immediate pop.
        let mut immediate = Some(pc + 1);
        let found = loop {
            self.generation += 1;
            let mut found = false;
            while let Some(pc) = immediate.take().or_else(|| self.stack.pop()) {
                if self.seen[pc] == self.generation {
                    continue;
                }
                self.seen[pc] = self.generation;
                let inst = program.insts[pc];
                charge(program.weight(inst))?;
                match inst {
                    Inst::Char(_) | Inst::Class(_) => self.waiting.push(pc),
                    Inst::Match => found = true,
                    Inst::Jmp(target) => immediate = Some(target),
                    Inst::Split(first, second) => {
                        self.stack.push(second);
                        immediate = Some(first);
                    }
                    Inst::Assert(assertion) if holds(assertion, text, cursor) => {
                        immediate = Some(pc + 1);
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
                    // The last accepted successor ran first in the original
                    // walk. Save the previous one before replacing it, so
                    // charge order (including an early error) stays the same.
                    if let Some(previous) = immediate.replace(pc + 1) {
                        self.stack.push(previous);
                    }
                }
            }
        };
        Ok(found != look.negated)
    }
}
