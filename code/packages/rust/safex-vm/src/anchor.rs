//! # Which searches can only match where the text begins (SAFEX21 §5.2)
//!
//! An unanchored search starts a thread at every position. For `^abc` that is
//! wasted work: at offset 0 the thread may go on, and at every other offset it
//! runs into the `^` and dies.
//!
//! ```text
//! text:    x   x   x   x   x   ...
//! offset:  0   1   2   3   4
//! seed:    ok  die die die die  ...   N wasted positions
//! ```
//!
//! So if **every** way from the first instruction to a consuming instruction,
//! or to `Match`, goes through `Assert start-of-text`, then no thread started
//! past offset 0 can ever do anything, and the VM need only start one where
//! the search starts. The search then ends as soon as that thread's family
//! dies, however long the text is.
//!
//! `start-of-text` is a fact about the **whole** input ([`crate::vm::holds`]:
//! offset 0), not about the window a search runs in. So a later search of
//! `find_all`, which starts past offset 0, finds nothing, and may as well not
//! be run.
//!
//! ## The walk
//!
//! A walk of the control flow from instruction 0, following only edges that
//! consume nothing, and **stopping** at `Assert start-of-text`:
//!
//! | Reached | Means | Answer |
//! |---|---|---|
//! | `Assert start-of-text` | this way is shut past offset 0 | do not follow |
//! | `Jmp`, `Split`, `Save` | goes on without reading | follow |
//! | any other `Assert`, `Look` | a test that **may** pass | follow |
//! | `Char`, `Class`, `Switch` | a way to read at any offset | not anchored |
//! | `Scan`, `EqualText` | may read, or may go on | not anchored |
//! | `Match` | an empty match at any offset | not anchored |
//!
//! Following a test as though it passed, and refusing at the first instruction
//! that might read, errs on one side only: an anchored pattern may be taken
//! for an unanchored one (which costs time, as before), never the reverse
//! (which would lose matches). Examples:
//!
//! ```text
//! ^abc            anchored
//! ^a|^b           anchored: both branches
//! ^a|b            not: the second branch reads anywhere
//! (?:^a)+         anchored: the first round must pass the ^
//! (?:^a)*         not: no rounds at all is an empty match anywhere
//! (?:^)?a         not: the ^ may be left out
//! a^              not: it reads first (and can never match)
//! line-start^ a   not: a line may start anywhere
//! ```
//!
//! A `^` inside an `after` window (`(?<=^ab)c`) is not looked at: the window is
//! a test, followed as one that may pass.

use crate::program::{Assertion, Inst, Program};

/// Can a match of `program` begin only at offset 0 of the text?
///
/// `false` when in doubt, including for a program this cannot read.
pub(crate) fn starts_only_at_text_start(program: &Program) -> bool {
    let mut visited = vec![false; program.insts.len()];
    let mut stack = vec![0_usize];
    while let Some(pc) = stack.pop() {
        let (Some(seen), Some(&inst)) = (visited.get_mut(pc), program.insts.get(pc)) else {
            return false;
        };
        if std::mem::replace(seen, true) {
            continue;
        }
        // Exhaustive **on purpose**: a new instruction does not compile until
        // someone has decided whether it can read or finish. No wildcard arm.
        match inst {
            Inst::Assert(Assertion::StartOfText) => {}
            Inst::Assert(
                Assertion::EndOfText
                | Assertion::StartOfLine
                | Assertion::EndOfLine
                | Assertion::WordBoundary
                | Assertion::NotWordBoundary,
            )
            | Inst::Save(_) => stack.push(pc + 1),
            Inst::Jmp(target) => stack.push(target),
            Inst::Split(first, second) => {
                stack.push(first);
                stack.push(second);
            }
            // The window itself runs apart from the threads; a thread that
            // passes it goes on at `exit`.
            Inst::Look(window) => match program.looks.get(window) {
                Some(look) => stack.push(look.exit),
                None => return false,
            },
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
    true
}
