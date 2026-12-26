//! # From the parsed pattern to the engine's IR
//!
//! Most nodes map one to one. Two do not, because the engine has no node for
//! them; both are written out as windows ([`safex_vm::NodeKind::Context`]),
//! which express them exactly:
//!
//! ```text
//! ^ in LF mode    not after [anything but LF]     (true at offset 0 too)
//! $ in LF mode    not before [anything but LF]    (true at the end too)
//! \b over W       (after W, not before W) or (not after W, before W)
//! \B over W       (after W, before W) or (not after W, not before W)
//! ```
//!
//! The walk uses its own stack, so a deep tree cannot overflow the call stack.

use crate::ast::{children, Assertion, Ast, Kind, Set};
use safex_vm::ir::{
    AmbiguityPolicy, LineFamily, MatchPolicy, PositionKind, ScopePolicy, Span, ValueModifier,
};
use safex_vm::{Extent, Ir, NodeId, NodeKind, Pattern};
use std::ops::Range;

/// A translated pattern: the engine's tree, plus how its captures map back to
/// the regex's groups.
#[derive(Clone, Debug)]
pub struct Translation {
    /// The IR, with `leftmost-first` policies.
    pub pattern: Pattern,
    /// The name of each group, in group order (group 1 first).
    pub group_names: Vec<Option<String>>,
    /// For each group, its index in the engine's captures; `None` when
    /// captures are discarded.
    pub slots: Vec<Option<usize>>,
    /// Can the pattern match the empty string? (Assertions count as able to.)
    pub nullable: bool,
}

enum Task {
    Enter(usize),
    Exit(usize),
    /// A run of adjacent literal characters.
    Literal(String, Range<usize>),
}

struct Builder {
    ir: Ir,
    spans: Vec<Range<usize>>,
}

impl Builder {
    fn add(&mut self, kind: NodeKind, span: &Range<usize>) -> NodeId {
        self.spans.push(span.clone());
        self.ir.add(kind)
    }

    fn set(&mut self, set: &Set, span: &Range<usize>) -> NodeId {
        self.add(
            NodeKind::Set {
                ranges: set.to_vec(),
            },
            span,
        )
    }

    fn window(&mut self, behind: bool, negated: bool, set: &Set, span: &Range<usize>) -> NodeId {
        let child = self.set(set, span);
        self.add(
            NodeKind::Context {
                behind,
                negated,
                child,
            },
            span,
        )
    }

    fn assertion(&mut self, assertion: &Assertion, span: &Range<usize>) -> NodeId {
        let position = match assertion {
            Assertion::TextStart => PositionKind::StartOfText,
            Assertion::TextEnd => PositionKind::EndOfText,
            Assertion::LineStartCrlf => PositionKind::StartOfLine(LineFamily::Safex),
            Assertion::LineEndCrlf => PositionKind::EndOfLine(LineFamily::Safex),
            Assertion::AsciiWord { negated: false } => PositionKind::WordBoundary,
            Assertion::AsciiWord { negated: true } => PositionKind::NotWordBoundary,
            Assertion::LineStart { others } => return self.window(true, true, others, span),
            Assertion::LineEnd { others } => return self.window(false, true, others, span),
            Assertion::Word { negated, word } => {
                // (behind holds, ahead holds) for the two cases.
                let cases = if *negated {
                    [(true, true), (false, false)]
                } else {
                    [(true, false), (false, true)]
                };
                let branches = cases.map(|(behind, ahead)| {
                    let before = self.window(true, !behind, word, span);
                    let after = self.window(false, !ahead, word, span);
                    self.add(NodeKind::Seq(vec![before, after]), span)
                });
                return self.add(NodeKind::Choice(branches.to_vec()), span);
            }
        };
        self.add(NodeKind::Position(position), span)
    }
}

/// The set ranges the IR would hold: every use of a table is a copy there.
pub(crate) fn ranges_needed(ast: &Ast) -> usize {
    let mut total = 0_usize;
    let mut open = vec![ast.root];
    while let Some(index) = open.pop() {
        let Some(node) = ast.nodes.get(index) else {
            continue;
        };
        total = total.saturating_add(match &node.kind {
            Kind::Class(set) => set.len(),
            Kind::Assert(Assertion::LineStart { others } | Assertion::LineEnd { others }) => {
                others.len()
            }
            // Four windows, each with its own copy.
            Kind::Assert(Assertion::Word { word, .. }) => word.len().saturating_mul(4),
            _ => 0,
        });
        open.extend(children(&node.kind));
    }
    total
}

/// Translate a tree that parsed without diagnostics.
pub(crate) fn lower(ast: &Ast, extent: Extent) -> Translation {
    let mut builder = Builder {
        ir: Ir::new(),
        spans: Vec::new(),
    };
    let mut slots = vec![None; ast.group_names.len()];
    let mut captures = 0;
    let mut done: Vec<NodeId> = Vec::new();
    let mut tasks = vec![Task::Enter(ast.root)];
    while let Some(task) = tasks.pop() {
        match task {
            Task::Literal(text, span) => {
                let kind = NodeKind::Literal {
                    text,
                    case: safex_vm::ir::CaseMode::Exact,
                };
                done.push(builder.add(kind, &span));
            }
            Task::Enter(index) => {
                let node = &ast.nodes[index];
                match &node.kind {
                    Kind::Char(c) => tasks.push(Task::Literal(c.to_string(), node.span.clone())),
                    Kind::Concat(items) => {
                        tasks.push(Task::Exit(index));
                        let first = tasks.len();
                        let mut run: Option<(String, Range<usize>)> = None;
                        for &item in items {
                            let child = &ast.nodes[item];
                            if let Kind::Char(c) = child.kind {
                                let (text, span) =
                                    run.get_or_insert((String::new(), child.span.clone()));
                                text.push(c);
                                span.end = child.span.end;
                                continue;
                            }
                            if let Some((text, span)) = run.take() {
                                tasks.push(Task::Literal(text, span));
                            }
                            tasks.push(Task::Enter(item));
                        }
                        if let Some((text, span)) = run {
                            tasks.push(Task::Literal(text, span));
                        }
                        // The stack runs backwards.
                        tasks[first..].reverse();
                    }
                    _ => {
                        tasks.push(Task::Exit(index));
                        tasks.extend(children(&node.kind).iter().rev().map(|&c| Task::Enter(c)));
                    }
                }
            }
            Task::Exit(index) => {
                let node = &ast.nodes[index];
                let span = &node.span;
                let id = match &node.kind {
                    // Entered as a literal, so never left.
                    Kind::Char(_) => continue,
                    Kind::Class(set) => builder.set(set, span),
                    Kind::Assert(assertion) => builder.assertion(assertion, span),
                    Kind::Concat(items) => {
                        // One result per non-literal item and per literal run.
                        let mut parts = 0;
                        let mut in_run = false;
                        for &item in items {
                            let literal = matches!(ast.nodes[item].kind, Kind::Char(_));
                            parts += usize::from(!(literal && in_run));
                            in_run = literal;
                        }
                        let kids = done.split_off(done.len() - parts);
                        match kids.len() {
                            1 => {
                                done.extend(kids);
                                continue;
                            }
                            _ => builder.add(NodeKind::Seq(kids), span),
                        }
                    }
                    Kind::Alt(branches) => {
                        let kids = done.split_off(done.len() - branches.len());
                        builder.add(NodeKind::Choice(kids), span)
                    }
                    Kind::Capture { group, .. } => {
                        let child = done.pop().unwrap_or(NodeId(0));
                        // A group repeated zero times may have no slot.
                        if let Some(slot) = slots.get_mut(group - 1) {
                            *slot = Some(captures);
                        }
                        captures += 1;
                        let kind = NodeKind::Capture {
                            name: vec![format!("g{group}")],
                            child,
                            modifier: ValueModifier::Raw,
                        };
                        builder.add(kind, span)
                    }
                    Kind::Repeat { min, max, .. } => {
                        let child = done.pop().unwrap_or(NodeId(0));
                        let kind = NodeKind::Repeat {
                            child,
                            min: *min,
                            max: *max,
                            lazy: false,
                        };
                        builder.add(kind, span)
                    }
                };
                done.push(id);
            }
        }
    }
    let root = done.pop().unwrap_or(NodeId(0));
    let mut pattern = builder.ir.finish(root, extent);
    for (node, span) in pattern.nodes.iter_mut().zip(builder.spans) {
        node.span = Span {
            start: span.start,
            end: span.end,
        };
    }
    pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    pattern.policies.scope = ScopePolicy::Api;
    Translation {
        pattern,
        group_names: ast.group_names.clone(),
        slots,
        nullable: ast.nodes.get(ast.root).is_some_and(|n| n.nullable),
    }
}
