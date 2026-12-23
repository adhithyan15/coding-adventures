//! # Typed tree → `safex-vm` IR (SAFEX21 §3)
//!
//! | SafeX | IR |
//! |---|---|
//! | `"ab"` | `Literal` |
//! | `"ab" ignoring case` | `Set [aA]`, `Set [bB]` |
//! | any set | one `Set` (union and difference computed here) |
//! | `optional` / `N of` / plurals | `Repeat` |
//! | `X, separated by S` | `X (S X)*` |
//! | `either` | `Choice` |
//! | `line break` | `end of line`, then CR LF \| LF \| CR, then `start of line` |
//! | `rest of line` | `(any but CR, LF)*`, `end of line` |
//! | `rest of text` | `any*`, `end of text` |
//! | `after X`, `before X` | `Context` |
//! | `X as a whole word` | `not after W`, `X`, `not before W` |
//! | `text up to X` | `ScanUpTo` |
//! | `optionally wrapped in` | `Choice(open X close, X)` |
//! | `the text of P` | the value as a `Literal`, or an empty `Seq` |
//!
//! ## Why `line break` is bracketed by two positions
//!
//! A CR followed by LF is always **one** break. Between the two there is
//! neither an end of line nor a start of line, so requiring both positions
//! means a break can neither stop after the CR nor begin at the LF:
//!
//! ```text
//!   x \r \n y
//!    ^  ^  ^
//!    |  |  └─ start of line: a break may end here
//!    |  └──── neither
//!    └─────── end of line: a break may begin here
//! ```
//!
//! ## Budgets
//!
//! Separated repetition and `wrapped` copy their item, so nesting them grows
//! exponentially. Every node is charged to `max_ast_nodes` **as it is made**,
//! and every `wrapped` to `max_choice_expansion`, so the copying stops at the
//! budget (CWE-409).

use crate::ast::*;
use crate::diag::{Code, Diagnostic};
use crate::sets::{self, Ranges};
use safex_vm::ir::{
    CaseMode, Extent, LineFamily, Node, NodeId, NodeKind, Pattern, Policies, PositionKind,
    ValueModifier, IR_VERSION,
};
use std::collections::BTreeMap;

/// A construct the language has and the VM build in this tree cannot run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// `the same text as` (the VM's `EqualText`).
    SameText,
    /// `nested … at most D deep`.
    Nested,
    /// `the same NAME`.
    SameChoice,
    /// `count of`, `the same count of`, `at least as many`.
    SameCount,
    /// `a run of the same character`.
    RunSame,
    /// `all of:`.
    Intersect,
    /// `X, except Y` where X and Y are not both sets.
    Except,
    /// `, trimmed`.
    TrimmedCapture,
    /// `ignoring case (Unicode)`.
    UnicodeFold,
    /// `each line (Unicode line breaks)`.
    UnicodeLines,
    /// `a line starting with`.
    AnchoredStop,
    /// A capture inside `optionally wrapped in`: the VM takes a name once.
    CaptureInWrapped,
}

/// **The one place** that turns a construct the VM cannot run yet into a
/// diagnostic. When the VM gains a construct, remove its arm here and lower it
/// in [`Lowerer::step`].
pub(crate) fn unsupported_by_vm(construct: Unsupported, span: Span) -> Diagnostic {
    let what = match construct {
        Unsupported::SameText => "`the same text as`",
        Unsupported::Nested => "`nested … at most D deep`",
        Unsupported::SameChoice => "`the same NAME`",
        Unsupported::SameCount => "comparing counts",
        Unsupported::RunSame => "`a run of the same character`",
        Unsupported::Intersect => "`all of:`",
        Unsupported::Except => "`except` between things that are not both character sets",
        Unsupported::TrimmedCapture => "`trimmed`",
        Unsupported::UnicodeFold => "`ignoring case (Unicode)`",
        Unsupported::UnicodeLines => "`each line (Unicode line breaks)`",
        Unsupported::AnchoredStop => "`a line starting with`",
        Unsupported::CaptureInWrapped => "a capture inside `optionally wrapped in`",
    };
    Diagnostic::new(
        Code::NotYetSupported,
        span,
        format!("{what} is not yet supported by this VM build"),
    )
}

/// What lowering is bounded by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    pub max_nodes: usize,
    pub max_choice_expansion: u32,
}

/// The finished IR and where its repetitions are, for diagnostics.
#[derive(Debug)]
pub(crate) struct Lowered {
    pub pattern: Pattern,
    /// Node ranges made by repetitions: `(first, last, separated)`.
    pub repetitions: Vec<(usize, usize, bool)>,
    /// Node ranges made by separators, both ends included.
    pub separators: Vec<(usize, usize)>,
}

type Result<T> = std::result::Result<T, Diagnostic>;

/// Builds the arena.
pub(crate) struct Lowerer<'a> {
    nodes: Vec<Node>,
    budget: Budget,
    expansions: u32,
    parameters: &'a BTreeMap<String, String>,
    repetitions: Vec<(usize, usize, bool)>,
    separators: Vec<(usize, usize)>,
    /// Probe mode: wrap steps in captures so that splits that no result
    /// shows become visible to the ambiguity check (the `-W` warnings).
    probe: bool,
    probes: usize,
    /// Inside a repetition or a window, where no capture may be added.
    closed: usize,
}

impl<'a> Lowerer<'a> {
    pub(crate) fn new(
        budget: Budget,
        parameters: &'a BTreeMap<String, String>,
        probe: bool,
    ) -> Self {
        Lowerer {
            nodes: Vec::new(),
            budget,
            expansions: 0,
            parameters,
            repetitions: Vec::new(),
            separators: Vec::new(),
            probe,
            probes: 0,
            closed: 0,
        }
    }

    /// Lower `steps` under `scope`. `span` is the pattern's, for whole-pattern
    /// problems.
    pub(crate) fn pattern(mut self, scope: Scope, steps: &[Step], span: Span) -> Result<Lowered> {
        let extent = match scope {
            Scope::WholeText => Extent::WholeText,
            Scope::Anywhere => Extent::Search,
            Scope::AtStart => Extent::AtStart,
            Scope::EachLine => Extent::EachLine(LineFamily::Safex),
            Scope::EachLineUnicode => {
                return Err(unsupported_by_vm(Unsupported::UnicodeLines, span))
            }
        };
        let root = self.sequence(steps, span)?;
        Ok(Lowered {
            pattern: Pattern {
                ir_version: IR_VERSION,
                extent,
                policies: Policies::default(),
                nodes: self.nodes,
                root,
            },
            repetitions: self.repetitions,
            separators: self.separators,
        })
    }

    fn add(&mut self, kind: NodeKind, span: Span) -> Result<NodeId> {
        if self.nodes.len() >= self.budget.max_nodes {
            return Err(Diagnostic::new(
                Code::CompileLimit,
                span,
                format!(
                    "the expanded pattern has more than {} nodes",
                    self.budget.max_nodes
                ),
            ));
        }
        self.nodes.push(Node {
            span: safex_vm::ir::Span {
                start: span.start,
                end: span.end,
            },
            kind,
        });
        Ok(NodeId(self.nodes.len() - 1))
    }

    fn literal(&mut self, text: &str, span: Span) -> Result<NodeId> {
        self.add(
            NodeKind::Literal {
                text: text.to_owned(),
                case: CaseMode::Exact,
            },
            span,
        )
    }

    fn set_node(&mut self, ranges: Ranges, span: Span) -> Result<NodeId> {
        if ranges.is_empty() {
            return Err(Diagnostic::new(
                Code::SetOperand,
                span,
                "this set holds no character",
            ));
        }
        self.add(NodeKind::Set { ranges }, span)
    }

    fn seq(&mut self, children: Vec<NodeId>, span: Span) -> Result<NodeId> {
        self.add(NodeKind::Seq(children), span)
    }

    fn choice(&mut self, children: Vec<NodeId>, span: Span) -> Result<NodeId> {
        self.add(NodeKind::Choice(children), span)
    }

    fn repeat(&mut self, child: NodeId, min: u32, max: Option<u32>, span: Span) -> Result<NodeId> {
        self.add(
            NodeKind::Repeat {
                child,
                min,
                max,
                lazy: false,
            },
            span,
        )
    }

    fn position(&mut self, kind: PositionKind, span: Span) -> Result<NodeId> {
        self.add(NodeKind::Position(kind), span)
    }

    fn capture(&mut self, name: String, child: NodeId, span: Span) -> Result<NodeId> {
        self.add(
            NodeKind::Capture {
                name: vec![name],
                child,
                modifier: ValueModifier::Raw,
            },
            span,
        )
    }

    /// In probe mode, wrap `child` in a fresh capture where one is allowed.
    fn probed(&mut self, child: NodeId, span: Span) -> Result<NodeId> {
        if !self.probe || self.closed > 0 {
            return Ok(child);
        }
        self.probes += 1;
        self.capture(format!("probe_{}", self.probes), child, span)
    }

    fn sequence(&mut self, steps: &[Step], span: Span) -> Result<NodeId> {
        let mut children = Vec::with_capacity(steps.len());
        for step in steps {
            let node = self.step(step)?;
            children.push(self.probed(node, step.span)?);
        }
        self.seq(children, span)
    }

    /// Lower something no capture may be added inside.
    fn closed(&mut self, step: &Step) -> Result<NodeId> {
        self.closed += 1;
        let node = self.step(step);
        self.closed -= 1;
        node
    }

    /// `min..max` copies of `item`, with `separator` between if there is one.
    ///
    /// In probe mode an outermost repetition is **unrolled once**, so that
    /// where the first round ends becomes a capture:
    /// `x{min,max}` → `(p: x) x{min-1,max-1}`, and optional when `min` is 0.
    fn rounds(
        &mut self,
        item: &Step,
        separator: Option<&Step>,
        (min, max): (u32, Option<u32>),
        span: Span,
    ) -> Result<NodeId> {
        let first_node = self.nodes.len();
        let many = max.is_none_or(|m| m > 1);
        // With at most one round there is no separator and nothing to unroll,
        // and copying the item would copy its captures.
        let unroll = many && (separator.is_some() || (self.probe && self.closed == 0));
        let node = if !unroll {
            let child = if many {
                self.closed(item)?
            } else {
                self.step(item)?
            };
            self.repeat(child, min, max, span)?
        } else {
            let head = self.closed(item)?;
            let head = self.probed(head, item.span)?;
            self.closed += 1;
            let tail = (|| {
                let again = self.step(item)?;
                match separator {
                    Some(s) => {
                        let first = self.nodes.len();
                        let s = self.step(s)?;
                        self.separators.push((first, s.0));
                        self.seq(vec![s, again], span)
                    }
                    None => Ok(again),
                }
            })();
            self.closed -= 1;
            let rest = self.repeat(tail?, min.saturating_sub(1), max.map(|m| m - 1), span)?;
            let one_or_more = self.seq(vec![head, rest], span)?;
            if min == 0 {
                self.repeat(one_or_more, 0, Some(1), span)?
            } else {
                one_or_more
            }
        };
        if many {
            self.repetitions
                .push((first_node, node.0, separator.is_some()));
        }
        Ok(node)
    }

    /// The set a step denotes, if it is a set.
    fn ranges_of(&self, step: &Step) -> Option<Ranges> {
        match &step.kind {
            StepKind::Set(set) => Some(set_ranges(set)),
            StepKind::Text(t, Case::Exact) if t.chars().count() == 1 => {
                t.chars().next().map(|c| vec![(c as u32, c as u32)])
            }
            _ => None,
        }
    }

    fn line_break(&mut self, unicode: bool, span: Span) -> Result<NodeId> {
        let before = self.position(PositionKind::EndOfLine(LineFamily::Safex), span)?;
        let crlf = self.literal("\r\n", span)?;
        let lf = self.literal("\n", span)?;
        let cr = self.literal("\r", span)?;
        let either = self.choice(vec![crlf, lf, cr], span)?;
        let after = self.position(PositionKind::StartOfLine(LineFamily::Safex), span)?;
        let ascii = self.seq(vec![before, either, after], span)?;
        if !unicode {
            return Ok(ascii);
        }
        let others = self.set_node(vec![(0x85, 0x85), (0x2028, 0x2029)], span)?;
        self.choice(vec![ascii, others], span)
    }

    fn text(&mut self, text: &str, case: Case, span: Span) -> Result<NodeId> {
        match case {
            Case::Exact => self.literal(text, span),
            Case::IgnoreUnicode => Err(unsupported_by_vm(Unsupported::UnicodeFold, span)),
            Case::IgnoreAscii => {
                // Letters become two-character sets; runs of everything else
                // stay literals.
                let mut parts = Vec::new();
                let mut run = String::new();
                for c in text.chars() {
                    if !c.is_ascii_alphabetic() {
                        run.push(c);
                        continue;
                    }
                    if !run.is_empty() {
                        parts.push(self.literal(&run, span)?);
                        run.clear();
                    }
                    let upper = u32::from(c.to_ascii_uppercase());
                    let lower = u32::from(c.to_ascii_lowercase());
                    parts.push(self.set_node(vec![(upper, upper), (lower, lower)], span)?);
                }
                if !run.is_empty() {
                    parts.push(self.literal(&run, span)?);
                }
                match parts.as_slice() {
                    [one] => Ok(*one),
                    _ => self.seq(parts, span),
                }
            }
        }
    }

    pub(crate) fn step(&mut self, step: &Step) -> Result<NodeId> {
        let span = step.span;
        match &step.kind {
            StepKind::Text(t, case) => self.text(t, *case, span),
            StepKind::Param(name) => match self.parameters.get(&name.text) {
                Some(value) if value.is_empty() => self.seq(Vec::new(), span),
                Some(value) => self.literal(value, span),
                None => Err(Diagnostic::new(
                    Code::ParameterMissing,
                    span,
                    format!("no value was given for the parameter {}", name.text),
                )),
            },
            StepKind::Set(set) => self.set_node(set_ranges(set), span),
            StepKind::Plural(p) => {
                let item: Step = Step {
                    span,
                    kind: StepKind::Set(SetExpr {
                        first: AtomKind::Named(p.set()).into(),
                        rest: Vec::new(),
                    }),
                };
                self.rounds(&item, None, (1, None), span)
            }
            StepKind::Optional(x) => self.rounds(x, None, (0, Some(1)), span),
            StepKind::Repeat {
                count,
                item,
                separator,
            } => self.rounds(item, separator.as_deref(), count.bounds(), span),
            StepKind::Separated { item, separator } => {
                self.rounds(item, Some(separator), (1, None), span)
            }
            StepKind::InlineEither(branches) => {
                let mut children = Vec::with_capacity(branches.len());
                for b in branches {
                    children.push(self.step(b)?);
                }
                self.choice(children, span)
            }
            StepKind::BlockEither(branches) => {
                let mut children = Vec::with_capacity(branches.len());
                for b in branches {
                    children.push(self.sequence(b, span)?);
                }
                self.choice(children, span)
            }
            StepKind::AllOf(_) => Err(unsupported_by_vm(Unsupported::Intersect, span)),
            StepKind::Group(steps) => self.sequence(steps, span),
            StepKind::Capture {
                name,
                count,
                body,
                trimmed,
            } => {
                if *count {
                    return Err(unsupported_by_vm(Unsupported::SameCount, span));
                }
                if *trimmed {
                    return Err(unsupported_by_vm(Unsupported::TrimmedCapture, span));
                }
                let child = self.step(body)?;
                let name = if self.probe {
                    format!("user_{}", name.text)
                } else {
                    name.text.clone()
                };
                self.capture(name, child, span)
            }
            StepKind::Context {
                behind,
                negated,
                child,
            } => {
                let child = self.closed(child)?;
                self.add(
                    NodeKind::Context {
                        behind: *behind,
                        negated: *negated,
                        child,
                    },
                    span,
                )
            }
            StepKind::RestOfLine => {
                let any = self.set_node(sets::named(NamedSet::AnyExceptLineBreak), span)?;
                let all = self.repeat(any, 0, None, span)?;
                let end = self.position(PositionKind::EndOfLine(LineFamily::Safex), span)?;
                self.seq(vec![all, end], span)
            }
            StepKind::RestOfText => {
                let any = self.set_node(sets::named(NamedSet::AnyCharacter), span)?;
                let all = self.repeat(any, 0, None, span)?;
                let end = self.position(PositionKind::EndOfText, span)?;
                self.seq(vec![all, end], span)
            }
            StepKind::LineBreak { unicode } => self.line_break(*unicode, span),
            StepKind::Position(anchor) => {
                let kind = match anchor {
                    Anchor::StartOfLine => PositionKind::StartOfLine(LineFamily::Safex),
                    Anchor::EndOfLine => PositionKind::EndOfLine(LineFamily::Safex),
                    Anchor::StartOfText => PositionKind::StartOfText,
                    Anchor::EndOfText => PositionKind::EndOfText,
                };
                self.position(kind, span)
            }
            StepKind::UpTo { include, stops } => {
                let stops = match stops {
                    Stops::One(s) => vec![s.clone()],
                    Stops::OneOf(l) => l.clone(),
                    Stops::LineStartingWith(_) => {
                        return Err(unsupported_by_vm(Unsupported::AnchoredStop, span))
                    }
                };
                self.add(
                    NodeKind::ScanUpTo {
                        stops,
                        include: *include,
                    },
                    span,
                )
            }
            StepKind::WholeWord { item, word } => {
                let word = match word {
                    Some(set) => set_ranges(set),
                    None => sets::normalize(
                        [
                            sets::named(NamedSet::AsciiLetter),
                            sets::named(NamedSet::Digit),
                            vec![(u32::from('_'), u32::from('_'))],
                        ]
                        .concat(),
                    ),
                };
                let left = self.set_node(word.clone(), span)?;
                let before = self.add(
                    NodeKind::Context {
                        behind: true,
                        negated: true,
                        child: left,
                    },
                    span,
                )?;
                let item = self.step(item)?;
                let right = self.set_node(word, span)?;
                let after = self.add(
                    NodeKind::Context {
                        behind: false,
                        negated: true,
                        child: right,
                    },
                    span,
                )?;
                self.seq(vec![before, item, after], span)
            }
            StepKind::Except { item, except } => {
                match (self.ranges_of(item), self.ranges_of(except)) {
                    (Some(a), Some(b)) => self.set_node(sets::difference(&a, &b), span),
                    _ => Err(unsupported_by_vm(Unsupported::Except, span)),
                }
            }
            StepKind::SameName(_) => Err(unsupported_by_vm(Unsupported::SameChoice, span)),
            StepKind::SameText(_) => Err(unsupported_by_vm(Unsupported::SameText, span)),
            StepKind::SameCount { .. } => Err(unsupported_by_vm(Unsupported::SameCount, span)),
            StepKind::RunSame(_) => Err(unsupported_by_vm(Unsupported::RunSame, span)),
            StepKind::Nested { .. } => Err(unsupported_by_vm(Unsupported::Nested, span)),
            StepKind::Wrapped { open, close, item } => {
                self.expansions = self.expansions.saturating_add(2);
                if self.expansions > self.budget.max_choice_expansion {
                    return Err(Diagnostic::new(
                        Code::CompileLimit,
                        span,
                        "too many expanded choices (max_choice_expansion)",
                    ));
                }
                if holds_capture(item) {
                    return Err(unsupported_by_vm(Unsupported::CaptureInWrapped, span));
                }
                let open = self.literal(open, span)?;
                let inner = self.step(item)?;
                let close = self.literal(close, span)?;
                let wrapped = self.seq(vec![open, inner, close], span)?;
                let bare = self.step(item)?;
                self.choice(vec![wrapped, bare], span)
            }
        }
    }
}

/// Is there a capture anywhere in `step`? A loop, not recursion.
fn holds_capture(step: &Step) -> bool {
    let mut stack = vec![step];
    while let Some(s) = stack.pop() {
        match &s.kind {
            StepKind::Capture { .. } => return true,
            StepKind::Optional(x)
            | StepKind::Context { child: x, .. }
            | StepKind::Nested { inner: x, .. }
            | StepKind::SameCount { counted: x, .. }
            | StepKind::Wrapped { item: x, .. }
            | StepKind::WholeWord { item: x, .. } => stack.push(x),
            StepKind::Repeat {
                item, separator, ..
            } => {
                stack.push(item);
                stack.extend(separator.as_deref());
            }
            StepKind::Separated {
                item,
                separator: other,
            }
            | StepKind::Except {
                item,
                except: other,
            } => stack.extend([&**item, &**other]),
            StepKind::InlineEither(b) | StepKind::Group(b) | StepKind::AllOf(b) => stack.extend(b),
            StepKind::BlockEither(b) => stack.extend(b.iter().flatten()),
            _ => {}
        }
    }
    false
}

/// The ranges of a set expression, read left to right.
pub(crate) fn set_ranges(set: &SetExpr) -> Ranges {
    let atom = |a: &SetAtom| -> Ranges {
        let chars = |s: &str| s.chars().next().map(u32::from);
        match &a.kind {
            AtomKind::Named(n) => sets::named(*n),
            AtomKind::Char(c, case) => {
                let mut r = Vec::new();
                if let Some(c) = c.chars().next() {
                    r.push((u32::from(c), u32::from(c)));
                    if *case != Case::Exact {
                        for other in [c.to_ascii_lowercase(), c.to_ascii_uppercase()] {
                            r.push((u32::from(other), u32::from(other)));
                        }
                    }
                }
                sets::normalize(r)
            }
            AtomKind::OneOf(list) => sets::normalize(
                list.iter()
                    .filter_map(|s| chars(s))
                    .map(|c| (c, c))
                    .collect(),
            ),
            AtomKind::Range(from, to) => match (chars(from), chars(to)) {
                // A range may straddle the surrogates; cut them out.
                (Some(a), Some(b)) if a <= b => sets::difference(&[(a, b)], &[(0xD800, 0xDFFF)]),
                _ => Vec::new(),
            },
        }
    };
    let mut out = atom(&set.first);
    // Unions gather and are sorted once, so a chain of a thousand `or`s costs
    // n log n, not n².
    let mut pending: Ranges = Vec::new();
    for (op, a) in &set.rest {
        match op {
            SetOp::Or => pending.extend(atom(a)),
            SetOp::Except => {
                if !pending.is_empty() {
                    out.append(&mut pending);
                    out = sets::normalize(out);
                }
                out = sets::difference(&out, &atom(a));
            }
        }
    }
    out.append(&mut pending);
    sets::normalize(out)
}
