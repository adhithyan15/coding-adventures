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
    /// An instruction that belongs to a node whose code ends at `usize`.
    Emit(Inst, usize, usize),
}

/// One emitted choice of two or more branches.
#[derive(Debug)]
pub(crate) struct Site {
    /// The `Choice` node.
    pub node: usize,
    /// Its first instruction (a `Split`).
    pub start: usize,
    /// The first instruction after it: where every branch leads.
    pub end: usize,
    /// The first instruction of each branch, in child order.
    pub entries: Vec<usize>,
}

/// Where instructions came from. The VM never reads this; the ambiguity check
/// uses it to talk about the program in terms of the tree.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    /// For each instruction: the node that emitted it, and the first
    /// instruction after that node's code (for this copy of the node).
    pub origin: Vec<(usize, usize)>,
    /// Every copy of every choice with at least two branches.
    pub sites: Vec<Site>,
}

/// Lower a validated pattern. Returns `None` only if the validator and this
/// function disagree, which the caller reports as `SFX-INT-001`.
pub(crate) fn lower(pattern: &Pattern, facts: &Validated) -> Option<(Program, Layout)> {
    let mut insts = Vec::new();
    let mut layout = Layout::default();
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
    let root = pattern.root.0;
    // The two anchors and `Match` are attributed to the root.
    layout.origin.resize(insts.len(), (root, insts.len()));

    let mut stack = vec![Task::Node(pattern.root.0)];
    while let Some(task) = stack.pop() {
        let index = match task {
            Task::Emit(inst, node, end) => {
                insts.push(inst);
                layout.origin.push((node, end));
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
                let mut entries = Vec::with_capacity(children.len());
                let (last, rest) = children.split_last()?;
                for child in rest {
                    let entry = at.checked_add(1)?;
                    // Split, the branch, then the jump over the others.
                    let after = at.checked_add(size(child.0)?)?.checked_add(2)?;
                    next.push(Task::Emit(Inst::Split(entry, after), index, end));
                    next.push(Task::Node(child.0));
                    next.push(Task::Emit(Inst::Jmp(end), index, end));
                    entries.push(entry);
                    at = after;
                }
                next.push(Task::Node(last.0));
                entries.push(at);
                if entries.len() > 1 {
                    layout.sites.push(Site {
                        node: index,
                        start,
                        end,
                        entries,
                    });
                }
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let each = size(child.0)?;
                let end = start.checked_add(size(index)?)?;
                next.extend((0..*min).map(|_| Task::Node(child.0)));
                let mandatory = each.checked_mul(usize::try_from(*min).ok()?)?;
                let mut at = start.checked_add(mandatory)?;
                match max {
                    None => {
                        let body = at.checked_add(1)?;
                        next.push(Task::Emit(Inst::Split(body, end), index, end));
                        next.push(Task::Node(child.0));
                        next.push(Task::Emit(Inst::Jmp(at), index, end));
                    }
                    Some(max) => {
                        for _ in *min..*max {
                            let body = at.checked_add(1)?;
                            next.push(Task::Emit(Inst::Split(body, end), index, end));
                            next.push(Task::Node(child.0));
                            at = body.checked_add(each)?;
                        }
                    }
                }
            }
            NodeKind::Capture { child, .. } => {
                let slot = facts.capture_index[index].checked_mul(2)?;
                let end = start.checked_add(size(index)?)?;
                next.push(Task::Emit(Inst::Save(slot), index, end));
                next.push(Task::Node(child.0));
                next.push(Task::Emit(Inst::Save(slot.checked_add(1)?), index, end));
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
        // Instructions pushed directly by this node (literal, set, position).
        let end = start.checked_add(size(index)?)?;
        layout.origin.resize(insts.len(), (index, end));
        stack.extend(next.into_iter().rev());
    }

    insts.extend(close.map(Inst::Assert));
    insts.push(Inst::Match);
    layout.origin.resize(insts.len(), (root, insts.len()));
    let program = Program {
        version: ISA_VERSION,
        extent: pattern.extent,
        policies: pattern.policies,
        insts,
        classes,
        slot_count: facts.capture_names.len().checked_mul(2)?,
    };
    Some((program, layout))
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
        let (program, layout) = lower(&pattern, &facts).unwrap();
        assert_eq!(layout.origin.len(), program.insts.len());
        assert_eq!(program.insts.len() as u64, facts.size[k.0] + 3);
        assert_eq!(program.classes.len(), 1, "copies share one class table");
        program.validate(&Limits::default()).unwrap();
    }

    /// The validator makes these sizes impossible. If it were ever wrong,
    /// lowering must give up (reported as `SFX-INT-001`), not wrap or panic.
    #[test]
    fn impossible_sizes_stop_lowering_instead_of_overflowing() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let b = ir.literal("b");
        let choice = ir.choice(&[a, b]);
        let choice = ir.finish(choice, Extent::Search);
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let repeat = ir.repeat(a, 2, Some(3));
        let repeat = ir.finish(repeat, Extent::Search);
        for pattern in [choice, repeat] {
            let mut facts = validate(&pattern, &Limits::default()).unwrap();
            facts.size[0] = usize::MAX as u64;
            assert!(lower(&pattern, &facts).is_none(), "{pattern:?}");
        }
    }
}
