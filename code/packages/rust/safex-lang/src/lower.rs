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
//! | `capture N: X, trimmed` | `Capture` with the `Trimmed` modifier |
//! | `the text of P` | the value as a `Literal`, or an empty `Seq` |
//! | `nested O and C, at most D deep, containing X` | `Nested`, X as one `Set` or character |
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
//! Every node, every set range and every literal byte is charged **before**
//! it is stored, against the VM's own limits, so the first overrun stops the
//! lowering. Computing sets is charged too. Separated repetition and `wrapped` copy their item, so nesting them grows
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
    /// `nested` outside what the VM runs: a delimiter longer than one
    /// character, or content that is not one character of a set.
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
        Unsupported::Nested => {
            "`nested` with anything but delimiters of one character each, around \
             content that is one character or one character set (for example \
             `containing letter or digit`),"
        }
        Unsupported::SameChoice => "`the same NAME`",
        Unsupported::SameCount => "comparing counts",
        Unsupported::RunSame => "`a run of the same character`",
        Unsupported::Intersect => "`all of:`",
        Unsupported::Except => "`except` between things that are not both character sets",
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
    /// Set ranges, summed over all `Set` nodes (the VM's own rule).
    pub max_class_ranges: usize,
    /// Bytes of literal and stop text, summed over all copies.
    pub max_literal_bytes: u64,
    pub max_choice_expansion: u32,
}

/// The nodes of one `separated by` list, which lowers to `X (S X)*`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ListNodes {
    /// The sequence of the first item and the rounds after it.
    pub whole: usize,
    /// S and X, as copied into a round.
    pub separator: NodeId,
    pub item: NodeId,
    /// The count of items, at least one (none is an `optional` around it).
    pub bounds: (u32, Option<u32>),
}

/// The finished IR and where its repetitions are, for diagnostics.
#[derive(Debug)]
pub(crate) struct Lowered {
    pub pattern: Pattern,
    /// Node ranges made by repetitions: `(first, last, separated)`.
    pub repetitions: Vec<(usize, usize, bool)>,
    /// Node ranges made by separators, both ends included.
    pub separators: Vec<(usize, usize)>,
    /// The `separated by` lists.
    pub lists: Vec<ListNodes>,
}

type Result<T> = std::result::Result<T, Diagnostic>;

/// Builds the arena.
pub(crate) struct Lowerer<'a> {
    nodes: Vec<Node>,
    budget: Budget,
    expansions: u32,
    class_ranges: usize,
    literal_bytes: u64,
    set_work: usize,
    parameters: &'a BTreeMap<String, String>,
    repetitions: Vec<(usize, usize, bool)>,
    separators: Vec<(usize, usize)>,
    lists: Vec<ListNodes>,
    /// Probe mode: wrap steps in captures so that splits that no result
    /// shows become visible to the ambiguity check (the `-W` warnings).
    probe: bool,
    probes: usize,
    /// Inside a repetition or a window, where no capture may be added.
    closed: usize,
    /// Told which branches were taken ([`crate::observe`]). Never set
    /// outside the fuzz tests.
    note: Option<&'a mut dyn FnMut(&str)>,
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
            class_ranges: 0,
            literal_bytes: 0,
            set_work: 0,
            parameters,
            repetitions: Vec::new(),
            separators: Vec::new(),
            lists: Vec::new(),
            probe,
            probes: 0,
            closed: 0,
            note: None,
        }
    }

    /// Report the branches taken to `sink`.
    #[cfg(feature = "observe")]
    pub(crate) fn observed(mut self, sink: &'a mut dyn FnMut(&str)) -> Self {
        self.note = Some(sink);
        self
    }

    /// The branch `what` of the step or helper `at` was taken.
    ///
    /// `what` is a closure, so that nothing is formatted unless there is a
    /// sink to tell. Without the `observe` feature no sink can be set, and
    /// the closure is never called.
    fn note(&mut self, at: &str, what: impl FnOnce() -> String) {
        if let Some(sink) = self.note.as_mut() {
            sink(&format!("lower:{at}:{}", what()));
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
            lists: self.lists,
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

    fn over(span: Span, what: &str) -> Diagnostic {
        Diagnostic::new(
            Code::CompileLimit,
            span,
            format!("the expanded pattern holds too {what}"),
        )
    }

    fn charge_literal(&mut self, bytes: usize, span: Span) -> Result<()> {
        self.literal_bytes = self.literal_bytes.saturating_add(bytes as u64);
        if self.literal_bytes > self.budget.max_literal_bytes {
            return Err(Self::over(span, "much literal text"));
        }
        Ok(())
    }

    fn literal(&mut self, text: &str, span: Span) -> Result<NodeId> {
        self.charge_literal(text.len(), span)?;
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
        self.class_ranges = self.class_ranges.saturating_add(ranges.len());
        if self.class_ranges > self.budget.max_class_ranges {
            return Err(Self::over(span, "many character ranges"));
        }
        self.add(NodeKind::Set { ranges }, span)
    }

    /// The ranges of `set`, with the work of computing them charged.
    fn ranges(&mut self, set: &SetExpr, span: Span) -> Result<Ranges> {
        // Four hundred times what an accepted pattern can store.
        let allowed = self.budget.max_class_ranges.saturating_mul(64);
        match set_ranges(set, &mut self.set_work, allowed) {
            Ok(ranges) => Ok(ranges),
            Err(SetFault::Work) => Err(Self::over(span, "much set arithmetic")),
            Err(SetFault::NotACharacter) => Err(Diagnostic::new(
                Code::SetOperand,
                span,
                "a set holds single characters",
            )),
        }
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

    fn capture(
        &mut self,
        name: String,
        child: NodeId,
        modifier: ValueModifier,
        span: Span,
    ) -> Result<NodeId> {
        self.add(
            NodeKind::Capture {
                // A qualified capture is a path; no segment can hold a dot.
                name: name.split('.').map(str::to_owned).collect(),
                child,
                modifier,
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
        let name = format!("probe_{}", self.probes);
        self.capture(name, child, ValueModifier::Raw, span)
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
        self.note("rounds", || {
            let how = match (unroll, many) {
                (true, _) => "unrolled",
                (false, true) => "repeated",
                (false, false) => "at-most-one",
            };
            format!("{how}:{}:{}", min.min(2), separator.is_some())
        });
        let node = if !unroll {
            let child = if many {
                self.closed(item)?
            } else {
                // At most one round. Which of two nested such steps matched
                // nothing is a difference a probe must see: `optional
                // optional x` has the two ways `optional (optional x)` has.
                let child = self.step(item)?;
                self.probed(child, item.span)?
            };
            self.repeat(child, min, max, span)?
        } else {
            let head = self.closed(item)?;
            let head = self.probed(head, item.span)?;
            self.closed += 1;
            let mut copied = None;
            let tail = (|| {
                let again = self.step(item)?;
                match separator {
                    Some(s) => {
                        let first = self.nodes.len();
                        let s = self.step(s)?;
                        self.separators.push((first, s.0));
                        copied = Some((s, again));
                        self.seq(vec![s, again], span)
                    }
                    None => Ok(again),
                }
            })();
            self.closed -= 1;
            let rest = self.repeat(tail?, min.saturating_sub(1), max.map(|m| m - 1), span)?;
            let one_or_more = self.seq(vec![head, rest], span)?;
            if let Some((separator, item)) = copied {
                self.lists.push(ListNodes {
                    whole: one_or_more.0,
                    separator,
                    item,
                    bounds: (min.max(1), max),
                });
            }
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

    /// The set a step denotes, or `None` if it is not a set: a word, or a
    /// list holding one, is not.
    fn ranges_of(&mut self, step: &Step) -> Result<Option<Ranges>> {
        match &step.kind {
            StepKind::Set(set) if holds_only_characters(set) => {
                self.ranges(set, step.span).map(Some)
            }
            StepKind::Text(t, Case::Exact) => {
                Ok(single(t).map(|c| vec![(u32::from(c), u32::from(c))]))
            }
            _ => Ok(None),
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
        self.note("line_break", || {
            if unicode { "unicode" } else { "ascii" }.to_owned()
        });
        if !unicode {
            return Ok(ascii);
        }
        let others = self.set_node(vec![(0x85, 0x85), (0x2028, 0x2029)], span)?;
        self.choice(vec![ascii, others], span)
    }

    fn text(&mut self, text: &str, case: Case, span: Span) -> Result<NodeId> {
        self.note("text", || format!("{case:?}"));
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

    /// Balanced delimiters to a bounded depth.
    ///
    /// ```text
    ///   nested "(" and ")", at most 2 deep, containing digit
    ///
    ///   ( 1 ( 2 3 ) )        yes: two open at once
    ///   ( ( ( 1 ) ) )        no: three
    /// ```
    ///
    /// The VM runs delimiters of one character around one character set. The
    /// content is "any number of X", so a plural (`digits`, one or more
    /// digits) says the same language as its set (`digit`) and is lowered to
    /// it. Parentheses around a single step change nothing and are looked
    /// through. Everything else is refused: nothing is narrowed to a set it
    /// does not name.
    ///
    /// The delimiters' being equal and the depth limit are left to the VM,
    /// which has a code for each.
    fn nested(
        &mut self,
        (open, close): (&str, &str),
        depth: u32,
        inner: &Step,
        span: Span,
    ) -> Result<NodeId> {
        if single(open).is_none() || single(close).is_none() {
            return Err(unsupported_by_vm(Unsupported::Nested, span));
        }
        let mut content = inner;
        while let StepKind::Group(steps) = &content.kind {
            match steps.as_slice() {
                [one] => content = one,
                _ => return Err(unsupported_by_vm(Unsupported::Nested, content.span)),
            }
        }
        let node = match &content.kind {
            StepKind::Plural(p) => self.set_node(sets::named(p.set()), content.span)?,
            _ => self.closed(content)?,
        };
        let one_of_a_set = match &self.nodes[node.0].kind {
            NodeKind::Set { .. } => true,
            NodeKind::Literal { text, .. } => single(text).is_some(),
            _ => false,
        };
        if !one_of_a_set {
            return Err(unsupported_by_vm(Unsupported::Nested, content.span));
        }
        self.charge_literal(open.len() + close.len(), span)?;
        self.add(
            NodeKind::Nested {
                open: open.to_owned(),
                close: close.to_owned(),
                depth,
                content: node,
            },
            span,
        )
    }

    pub(crate) fn step(&mut self, step: &Step) -> Result<NodeId> {
        crate::work::tick(1);
        let span = step.span;
        #[cfg(feature = "observe")]
        if self.note.is_some() {
            let inside = self.closed.min(2);
            self.note(crate::observe::kind_name(&step.kind), || {
                format!("inside{inside}")
            });
        }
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
            StepKind::Set(set) => {
                let ranges = self.ranges(set, span)?;
                self.set_node(ranges, span)
            }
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
            StepKind::Use { .. } => Err(Diagnostic::new(
                Code::Internal,
                span,
                "a snippet use reached lowering",
            )),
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
                let child = self.step(body)?;
                let name = if self.probe {
                    format!("user_{}", name.text)
                } else {
                    name.text.clone()
                };
                // `trimmed` changes the value handed back, not what matches.
                let modifier = if *trimmed {
                    ValueModifier::Trimmed
                } else {
                    ValueModifier::Raw
                };
                self.capture(name, child, modifier, span)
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
                let list: &[String] = match stops {
                    Stops::One(s) => std::slice::from_ref(s),
                    Stops::OneOf(l) => l,
                    Stops::LineStartingWith(_) => {
                        return Err(unsupported_by_vm(Unsupported::AnchoredStop, span))
                    }
                };
                self.charge_literal(list.iter().map(String::len).sum(), span)?;
                self.add(
                    NodeKind::ScanUpTo {
                        stops: list.to_vec(),
                        include: *include,
                    },
                    span,
                )
            }
            StepKind::WholeWord { item, word } => {
                let word = match word {
                    Some(set) => self.ranges(set, span)?,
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
                match (self.ranges_of(item)?, self.ranges_of(except)?) {
                    (Some(a), Some(b)) => self.set_node(sets::difference(&a, &b), span),
                    _ => Err(unsupported_by_vm(Unsupported::Except, span)),
                }
            }
            StepKind::SameName(_) => Err(unsupported_by_vm(Unsupported::SameChoice, span)),
            StepKind::SameText(_) => Err(unsupported_by_vm(Unsupported::SameText, span)),
            StepKind::SameCount { .. } => Err(unsupported_by_vm(Unsupported::SameCount, span)),
            StepKind::RunSame(_) => Err(unsupported_by_vm(Unsupported::RunSame, span)),
            StepKind::Nested {
                open,
                close,
                depth,
                inner,
            } => self.nested((open, close), *depth, inner, span),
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

/// Is there a capture anywhere in `step`?
fn holds_capture(step: &Step) -> bool {
    every_step(std::slice::from_ref(step))
        .iter()
        .any(|s| matches!(s.kind, StepKind::Capture { .. }))
}

/// The one character of `text`, if it is exactly one. Nothing else in this
/// file takes a character out of a string, so nothing can be cut short.
fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

/// Is every member of `set` one character (or a named set)?
fn holds_only_characters(set: &SetExpr) -> bool {
    std::iter::once(&set.first)
        .chain(set.rest.iter().map(|(_, a)| a))
        .all(|a| match &a.kind {
            AtomKind::Named(_) => true,
            AtomKind::Char(c, case) => *case == Case::Exact && single(c).is_some(),
            AtomKind::OneOf(list) => list.iter().all(|c| single(c).is_some()),
            AtomKind::Range(from, to) => single(from).is_some() && single(to).is_some(),
        })
}

/// Why a set expression has no ranges.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SetFault {
    /// A member is a word or empty. It is refused, never cut to its start.
    NotACharacter,
    /// Too much arithmetic.
    Work,
}

fn atom_ranges(atom: &SetAtom) -> std::result::Result<Ranges, SetFault> {
    let one = |s: &str| single(s).map(u32::from).ok_or(SetFault::NotACharacter);
    Ok(match &atom.kind {
        AtomKind::Named(n) => sets::named(*n),
        AtomKind::Char(c, Case::Exact) => vec![(one(c)?, one(c)?)],
        AtomKind::Char(..) => return Err(SetFault::NotACharacter),
        AtomKind::OneOf(list) => {
            let mut found = Vec::with_capacity(list.len());
            for c in list {
                found.push((one(c)?, one(c)?));
            }
            sets::normalize(found)
        }
        AtomKind::Range(from, to) => {
            let (a, b) = (one(from)?, one(to)?);
            // A range may straddle the surrogates; cut them out.
            if a <= b {
                sets::difference(&[(a, b)], &[(0xD800, 0xDFFF)])
            } else {
                Vec::new()
            }
        }
    })
}

/// The ranges of a set expression, read left to right.
///
/// `work` counts the ranges handled, over every call that shares it. A named
/// set already in the current union (or already taken away in the current run
/// of `except`) is skipped, so `letter or letter or …` costs one `letter`.
pub(crate) fn set_ranges(
    set: &SetExpr,
    work: &mut usize,
    allowed: usize,
) -> std::result::Result<Ranges, SetFault> {
    let mut charge = |amount: usize| {
        *work = work.saturating_add(amount.max(1));
        if *work > allowed {
            Err(SetFault::Work)
        } else {
            Ok(())
        }
    };
    let mut out = atom_ranges(&set.first)?;
    charge(out.len())?;
    // Unions gather and are sorted once, so a chain of a thousand `or`s costs
    // n log n, not n².
    let mut pending: Ranges = Vec::new();
    let mut added: Vec<NamedSet> = Vec::new();
    let mut removed: Vec<NamedSet> = Vec::new();
    for (op, atom) in &set.rest {
        let seen = match op {
            SetOp::Or => {
                removed.clear();
                &mut added
            }
            SetOp::Except => {
                added.clear();
                &mut removed
            }
        };
        if let AtomKind::Named(n) = atom.kind {
            if seen.contains(&n) {
                charge(1)?;
                continue;
            }
            seen.push(n);
        }
        let ranges = atom_ranges(atom)?;
        charge(ranges.len())?;
        match op {
            SetOp::Or => pending.extend(ranges),
            SetOp::Except => {
                if !pending.is_empty() {
                    out.append(&mut pending);
                    charge(out.len())?;
                    out = sets::normalize(out);
                }
                charge(out.len())?;
                out = sets::difference(&out, &ranges);
            }
        }
    }
    out.append(&mut pending);
    charge(out.len())?;
    Ok(sets::normalize(out))
}
