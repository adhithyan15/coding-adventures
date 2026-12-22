//! # Lowering: IR tree to instruction list (SAFEX21 §3.2, §5)
//!
//! An explicit task stack replaces recursion. Because the validator already
//! knows the exact lowered size of every node, each jump target is computed
//! when the jump is created; nothing is patched afterwards.
//!
//! ```text
//! choice of x, y            repeat {0, unbounded} of x     repeat {0, 2} of x
//!   Split L1 L2               L0: Split L1 L3                  Split L1 end
//!   L1: x                     L1: x                        L1: x
//!       Jmp end                   Jmp L0                       Split L2 end
//!   L2: y                     L3:                          L2: x
//!   end:                                                   end:
//! ```
//!
//! The **extent** is emitted around the body, so a scope can never be lost or
//! applied after the fact:
//!
//! | Extent | Program |
//! |---|---|
//! | whole text | `Assert start-of-text`, body, `Assert end-of-text`, `Match` |
//! | at start | `Assert start-of-text`, body, `Match` |
//! | search | body, `Match` |
//! | each line | `Assert start-of-line`, body, `Assert end-of-line`, `Match` |
//!
//! For `each line` the VM additionally runs once per line, and never consumes
//! past the line's end; inside one line, those two assertions hold only at
//! its two ends.

use crate::ir::{Extent, NodeKind, Pattern, PositionKind};
use crate::program::{Assertion, Inst, Program, ISA_VERSION};
use crate::validate::Validated;

/// What remains to be emitted.
enum Task {
    Node(usize),
    Emit(Inst),
}

/// Lower a validated pattern. Returns `None` only if the validator and this
/// function disagree, which the caller reports as `SFX-INT-001`.
pub(crate) fn lower(pattern: &Pattern, facts: &Validated) -> Option<Program> {
    let mut insts = Vec::new();
    let mut classes: Vec<Box<[(u32, u32)]>> = Vec::new();
    // Node index -> its class table, so repeated copies share one table.
    let mut class_of: Vec<Option<usize>> = vec![None; pattern.nodes.len()];

    let (open, close) = match pattern.extent {
        Extent::WholeText => (Some(Assertion::StartOfText), Some(Assertion::EndOfText)),
        Extent::AtStart => (Some(Assertion::StartOfText), None),
        Extent::Search => (None, None),
        Extent::EachLine(_) => (Some(Assertion::StartOfLine), Some(Assertion::EndOfLine)),
    };
    insts.extend(open.map(Inst::Assert));

    let mut stack = vec![Task::Node(pattern.root.0)];
    while let Some(task) = stack.pop() {
        let index = match task {
            Task::Emit(inst) => {
                insts.push(inst);
                continue;
            }
            Task::Node(index) => index,
        };
        let start = insts.len();
        let size = |node: usize| usize::try_from(facts.size[node]).ok();
        // Tasks in emission order; pushed reversed.
        let mut next = Vec::new();
        match &pattern.nodes.get(index)?.kind {
            NodeKind::Literal { text, .. } => insts.extend(text.chars().map(Inst::Char)),
            NodeKind::Set { ranges } => {
                let class = *class_of[index].get_or_insert_with(|| {
                    classes.push(ranges.clone().into_boxed_slice());
                    classes.len() - 1
                });
                insts.push(Inst::Class(class));
            }
            NodeKind::Seq(children) => next.extend(children.iter().map(|c| Task::Node(c.0))),
            NodeKind::Choice(children) => {
                let end = start.checked_add(size(index)?)?;
                let mut at = start;
                let (last, rest) = children.split_last()?;
                for child in rest {
                    let after = at + size(child.0)? + 2;
                    next.push(Task::Emit(Inst::Split(at + 1, after)));
                    next.push(Task::Node(child.0));
                    next.push(Task::Emit(Inst::Jmp(end)));
                    at = after;
                }
                next.push(Task::Node(last.0));
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let each = size(child.0)?;
                let end = start.checked_add(size(index)?)?;
                next.extend((0..*min).map(|_| Task::Node(child.0)));
                let mut at = start + each * (*min as usize);
                match max {
                    None => {
                        next.push(Task::Emit(Inst::Split(at + 1, end)));
                        next.push(Task::Node(child.0));
                        next.push(Task::Emit(Inst::Jmp(at)));
                    }
                    Some(max) => {
                        for _ in *min..*max {
                            next.push(Task::Emit(Inst::Split(at + 1, end)));
                            next.push(Task::Node(child.0));
                            at += each + 1;
                        }
                    }
                }
            }
            NodeKind::Capture { child, .. } => {
                let slot = 2 * facts.capture_index[index];
                next.push(Task::Emit(Inst::Save(slot)));
                next.push(Task::Node(child.0));
                next.push(Task::Emit(Inst::Save(slot + 1)));
            }
            NodeKind::Position(kind) => insts.push(Inst::Assert(match kind {
                PositionKind::StartOfText => Assertion::StartOfText,
                PositionKind::EndOfText => Assertion::EndOfText,
                PositionKind::StartOfLine(_) => Assertion::StartOfLine,
                PositionKind::EndOfLine(_) => Assertion::EndOfLine,
                _ => return None,
            })),
            NodeKind::NotInM1(_) => return None,
        }
        stack.extend(next.into_iter().rev());
    }

    insts.extend(close.map(Inst::Assert));
    insts.push(Inst::Match);
    Some(Program {
        version: ISA_VERSION,
        extent: pattern.extent,
        policies: pattern.policies,
        insts,
        classes,
        slot_count: 2 * facts.capture_names.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Ir;
    use crate::limits::Limits;
    use crate::validate::validate;

    #[test]
    fn emitted_size_matches_the_validators_prediction() {
        let mut ir = Ir::new();
        let a = ir.literal("ab");
        let b = ir.set(&[('0', '9')]);
        let c = ir.choice(&[a, b]);
        let r = ir.repeat(c, 2, Some(4));
        let s = ir.repeat(r, 1, None);
        let k = ir.capture("x", s);
        let pattern = ir.finish(k, Extent::WholeText);
        let facts = validate(&pattern, &Limits::default()).unwrap();
        let program = lower(&pattern, &facts).unwrap();
        assert_eq!(program.insts.len() as u64, facts.size[k.0] + 3);
        assert_eq!(program.classes.len(), 1, "copies share one class table");
        program.validate(&Limits::default()).unwrap();
    }
}
