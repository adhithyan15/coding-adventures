//! # The language's rules (SAFEX20 §4 and §7.3)
//!
//! Syntax is the grammar's job. These are the rules a grammar cannot state:
//! a scope must be there, capture names are unique, a capture cannot sit in a
//! repetition, `text up to X` must be followed by `X`, and the restrictions on
//! comparing text with an earlier capture.
//!
//! Every problem found is reported, not only the first. The walk recurses over
//! the tree, whose depth [`crate::front::MAX_NESTING`] bounds.

use crate::ast::*;
use crate::diag::{quoted, Code, Diagnostic, Severity};
use crate::lexsafe;
use crate::link::{hidden, shown};
use std::collections::{BTreeMap, BTreeSet};

/// The longest text a compared capture may hold (SAFEX20 §7.3).
pub const DEFAULT_MAX_SAME_TEXT_LENGTH: u32 = 256;

/// Where the walk is.
#[derive(Clone, Copy)]
struct At<'a> {
    /// Inside something that can match more than once.
    repeated: bool,
    /// This step is the whole of a `, except Y`, where a lone `one of` list
    /// may hold words. Cleared on the way into anything.
    excepted: bool,
    /// Inside `before`, `after`, `all of` or `except`.
    windowed: bool,
    /// The step that comes after this one, if it is the only thing that can.
    follow: Option<&'a Step>,
}

/// What is known about a capture.
struct Seen {
    trimmed: bool,
    max_chars: Option<u64>,
}

struct Checker<'a> {
    /// Stop lists already compared.
    stop_lists: BTreeSet<&'a [String]>,
    /// Ordered pairs of stops compared: the work of the pairwise test, for a
    /// test to count without a clock.
    stop_comparisons: u64,
    scope: Option<Scope>,
    parameters: BTreeSet<&'a str>,
    /// Every capture name met, reserved before its body is walked.
    names: BTreeSet<String>,
    captures: BTreeMap<String, Seen>,
    /// Captures certainly present where the walk is.
    present: BTreeSet<String>,
    /// The names put into `present`, oldest first. Leaving an optional part or
    /// a branch takes back what it added, so no copy of the set is ever made:
    /// copying it at each one is quadratic.
    added: Vec<String>,
    max_same_text_length: u32,
    /// Every error. There is no cap: what was not recorded would be
    /// accepted. Their number is bounded by the source's tokens.
    errors: Vec<Diagnostic>,
    warnings: Vec<Diagnostic>,
}

/// The most **warnings** one pattern reports. Errors are never dropped.
const MAX_WARNINGS: usize = 64;

/// Check one pattern.
pub(crate) fn check(
    pattern: &PatternDecl,
    parameters: &[Name],
    max_same_text_length: u32,
) -> Vec<Diagnostic> {
    check_counted(pattern, parameters, max_same_text_length).0
}

/// [`check`], and how many ordered pairs of stops it compared.
pub(crate) fn check_counted(
    pattern: &PatternDecl,
    parameters: &[Name],
    max_same_text_length: u32,
) -> (Vec<Diagnostic>, u64) {
    let mut checker = Checker {
        stop_lists: BTreeSet::new(),
        stop_comparisons: 0,
        scope: pattern.scope,
        parameters: parameters.iter().map(|p| p.text.as_str()).collect(),
        names: BTreeSet::new(),
        captures: BTreeMap::new(),
        present: BTreeSet::new(),
        added: Vec::new(),
        max_same_text_length,
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    if pattern.scope.is_none() {
        checker.report(
            Diagnostic::new(
                Code::ScopeMissing,
                pattern.name.span,
                format!(
                    "pattern {} does not say where it applies",
                    quoted(&pattern.name.text)
                ),
            )
            .with_help(
                "start the body with `whole text`, `anywhere in the text`, \
                 `at the start of the text` or `each line`",
            ),
        );
    }
    let at = At {
        repeated: false,
        excepted: false,
        windowed: false,
        follow: None,
    };
    checker.sequence(&pattern.steps, at);
    checker.errors.append(&mut checker.warnings);
    (checker.errors, checker.stop_comparisons)
}

/// The most characters a step can match, or `None` if there is no bound.
/// Captures named by it are not followed.
pub(crate) fn max_chars(step: &Step) -> Option<u64> {
    crate::work::tick(1);
    let times = |step: &Step, n: Option<u32>| Some(max_chars(step)?.saturating_mul(n?.into()));
    match &step.kind {
        StepKind::Text(t, _) => Some(t.chars().count() as u64),
        StepKind::Set(_) => Some(1),
        StepKind::Optional(x) => max_chars(x),
        StepKind::Repeat {
            count,
            item,
            separator,
        } => {
            let n = count.bounds().1;
            let items = times(item, n)?;
            match separator {
                Some(s) => Some(items.saturating_add(times(s, n.map(|n| n.saturating_sub(1)))?)),
                None => Some(items),
            }
        }
        StepKind::InlineEither(b) => b.iter().try_fold(0, |m, s| Some(m.max(max_chars(s)?))),
        StepKind::BlockEither(b) => b.iter().try_fold(0, |m, s| Some(m.max(max_all(s)?))),
        StepKind::Group(s) => max_all(s),
        StepKind::Capture {
            body, count: false, ..
        } => max_chars(body),
        StepKind::Wrapped { open, close, item } => Some(
            max_chars(item)?.saturating_add((open.chars().count() + close.chars().count()) as u64),
        ),
        StepKind::WholeWord { item, .. } | StepKind::Except { item, .. } => max_chars(item),
        StepKind::LineBreak { .. } => Some(2),
        StepKind::Position(_) | StepKind::Context { .. } => Some(0),
        _ => None,
    }
}

fn max_all(steps: &[Step]) -> Option<u64> {
    steps
        .iter()
        .try_fold(0_u64, |sum, s| Some(sum.saturating_add(max_chars(s)?)))
}

impl<'a> Checker<'a> {
    fn report(&mut self, d: Diagnostic) {
        if d.code.severity() != Severity::Warning {
            self.errors.push(d);
        } else if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(d);
        }
    }

    fn now_present(&mut self, name: String) {
        if self.present.insert(name.clone()) {
            self.added.push(name);
        }
    }

    /// Forget what was added since `added` had `mark` names, and return it.
    fn take_back(&mut self, mark: usize) -> Vec<String> {
        let taken = self.added.split_off(mark);
        for name in &taken {
            self.present.remove(name);
        }
        taken
    }

    fn sequence(&mut self, steps: &'a [Step], at: At<'a>) {
        crate::work::tick(steps.len());
        for (i, step) in steps.iter().enumerate() {
            let follow = steps.get(i + 1).or(at.follow);
            self.step(step, At { follow, ..at });
        }
    }

    fn literal(&mut self, text: &str, span: Span) {
        if text.is_empty() {
            self.report(Diagnostic::new(
                Code::SetOperand,
                span,
                "a literal cannot be empty",
            ));
        }
        if let Some(why) = lexsafe::confusable(text) {
            self.report(
                Diagnostic::new(
                    Code::LexConfusable,
                    span,
                    format!("the literal {} {why}", quoted(text)),
                )
                .with_help("check that these are the characters meant"),
            );
        }
    }

    fn one_char(&mut self, text: &str, span: Span) {
        if text.chars().count() != 1 {
            self.report(Diagnostic::new(
                Code::SetOperand,
                span,
                format!(
                    "{} is not a single character, so it cannot be part of a set",
                    quoted(text)
                ),
            ));
        }
        if let Some(why) = lexsafe::confusable(text) {
            self.report(Diagnostic::new(
                Code::LexConfusable,
                span,
                format!("the character {} {why}", quoted(text)),
            ));
        }
    }

    fn atom(&mut self, atom: &SetAtom, excepted: bool) {
        match &atom.kind {
            AtomKind::Named(_) => {}
            AtomKind::Char(c, case) => {
                self.one_char(c, atom.span);
                if *case != Case::Exact {
                    self.report(Diagnostic::new(
                        Code::SetOperand,
                        atom.span,
                        "`ignoring case` cannot be used inside `or` or `except`; list both cases",
                    ));
                }
            }
            AtomKind::OneOf(list) => {
                for c in list {
                    // `X, except one of "if", "for"` is a list of words.
                    if excepted && c.chars().count() > 1 {
                        continue;
                    }
                    self.one_char(c, atom.span);
                }
            }
            AtomKind::Range(from, to) => {
                self.one_char(from, atom.span);
                self.one_char(to, atom.span);
                if from.chars().next() > to.chars().next() {
                    self.report(Diagnostic::new(
                        Code::SetOperand,
                        atom.span,
                        format!(
                            "the range from {} to {} is backwards",
                            quoted(from),
                            quoted(to)
                        ),
                    ));
                }
            }
        }
    }

    fn set(&mut self, set: &SetExpr, excepted: bool) {
        // Inside `or` / `except` a list is a set of characters, never words.
        self.atom(&set.first, excepted && set.rest.is_empty());
        for (_, atom) in &set.rest {
            self.atom(atom, false);
        }
    }

    fn count(&mut self, count: Count, span: Span) {
        if let Count::Between(m, n) = count {
            if m > n {
                self.report(Diagnostic::new(
                    Code::Bound,
                    span,
                    format!("between {m} and {n}: the first number is larger"),
                ));
            }
        }
    }

    fn stops(&mut self, stops: &'a Stops, span: Span) {
        let list: &[String] = match stops {
            Stops::One(s) | Stops::LineStartingWith(s) => std::slice::from_ref(s),
            Stops::OneOf(l) => l,
        };
        for s in list {
            self.literal(s, span);
        }
        if list.iter().any(|s| s.is_empty()) {
            return;
        }
        // Sorted, a prefix sits just before what it prefixes; the infix test
        // is pairwise, so the list is capped first.
        if list.len() > 256 {
            self.report(Diagnostic::new(
                Code::CompileLimit,
                span,
                "`text up to` accepts at most 256 stops",
            ));
            return;
        }
        // The pairwise test is work for the step that was written, not for
        // each place a snippet puts it (LOW-4): a list already looked at has
        // had its finding.
        if !self.stop_lists.insert(list) {
            return;
        }
        for (i, a) in list.iter().enumerate() {
            for (j, b) in list.iter().enumerate() {
                if i == j {
                    continue;
                }
                self.stop_comparisons += 1;
                if b.contains(a.as_str()) && (a != b || i < j) {
                    self.report(Diagnostic::new(
                        Code::OverlappingStops,
                        span,
                        format!(
                            "the stop {} occurs inside the stop {}",
                            quoted(a),
                            quoted(b)
                        ),
                    ));
                    return;
                }
            }
        }
    }

    /// An equality may only refer to a raw capture that is surely there.
    fn reference(&mut self, name: &Name) -> Option<Option<u64>> {
        let Some(seen) = self.captures.get(&name.text) else {
            self.report(Diagnostic::new(
                Code::SameTextAbsent,
                name.span,
                format!(
                    "no capture named {} comes before this",
                    quoted(shown(&name.text))
                ),
            ));
            return None;
        };
        let (trimmed, max) = (seen.trimmed, seen.max_chars);
        if !self.present.contains(&name.text) {
            self.report(Diagnostic::new(
                Code::SameTextAbsent,
                name.span,
                format!(
                    "the capture {} is not present on every path",
                    quoted(shown(&name.text))
                ),
            ));
        }
        if trimmed {
            self.report(Diagnostic::new(
                Code::SameTextTrimmed,
                name.span,
                format!(
                    "{} is `trimmed`; an equality needs the raw text",
                    quoted(shown(&name.text))
                ),
            ));
        }
        Some(max)
    }

    /// `text up to X` must be followed by `X` (SAFEX20 §4.7).
    fn followed(&mut self, stops: &Stops, follow: Option<&Step>, span: Span) {
        let wanted: Vec<&str> = match stops {
            Stops::One(s) | Stops::LineStartingWith(s) => vec![s],
            Stops::OneOf(l) => l.iter().map(String::as_str).collect(),
        };
        if follow.is_some_and(|f| matches_stops(f, &wanted)) {
            return;
        }
        self.report(
            Diagnostic::new(
                Code::UpToNotFollowed,
                span,
                "`text up to` stops before its text, so the next step must be that text",
            )
            .with_help("add the text as the next step, or use `text up to and including`"),
        );
    }

    fn step(&mut self, step: &'a Step, at: At<'a>) {
        crate::work::tick(1);
        let span = step.span;
        let excepted = at.excepted;
        let at = At {
            excepted: false,
            ..at
        };
        let inside = At { follow: None, ..at };
        let repeated = At {
            repeated: true,
            follow: None,
            ..at
        };
        match &step.kind {
            StepKind::Text(t, _) => self.literal(t, span),
            StepKind::Param(name) => {
                if !self.parameters.contains(name.text.as_str()) {
                    self.report(Diagnostic::new(
                        Code::UnknownName,
                        name.span,
                        format!("no `parameter {}` is declared", name.text),
                    ));
                }
            }
            StepKind::Set(set) => self.set(set, excepted),
            StepKind::Plural(_)
            | StepKind::RestOfLine
            | StepKind::RestOfText
            | StepKind::LineBreak { .. }
            | StepKind::Position(_)
            | StepKind::RunSame(_) => {}
            StepKind::Optional(x) => {
                let mark = self.added.len();
                self.step(x, inside);
                self.take_back(mark);
            }
            StepKind::Repeat {
                count,
                item,
                separator,
            } => {
                self.count(*count, span);
                let (min, max) = count.bounds();
                if separator.is_some() && max.is_some_and(|m| m <= 1) {
                    self.report(
                        Diagnostic::new(
                            Code::Bound,
                            span,
                            "there is at most one item, so the separator is never used",
                        )
                        .with_help("remove `separated by`, or allow two or more"),
                    );
                }
                let inner = if max.is_none_or(|m| m > 1) {
                    repeated
                } else {
                    inside
                };
                let mark = self.added.len();
                self.step(item, inner);
                if let Some(s) = separator {
                    self.step(s, inner);
                }
                if min == 0 {
                    self.take_back(mark);
                }
            }
            StepKind::Separated { item, separator } => {
                self.step(item, repeated);
                self.step(separator, repeated);
            }
            StepKind::InlineEither(branches) => {
                self.branches(branches.iter().map(std::slice::from_ref), at);
            }
            StepKind::BlockEither(branches) => {
                self.branches(branches.iter().map(Vec::as_slice), at);
            }
            StepKind::AllOf(branches) => {
                for b in branches {
                    self.step(
                        b,
                        At {
                            windowed: true,
                            ..inside
                        },
                    );
                }
            }
            StepKind::Use { target, .. } => self.report(Diagnostic::new(
                Code::UnknownName,
                target.span,
                format!(
                    "the snippet {} is not linked: compile the file, not one pattern",
                    quoted(&target.text)
                ),
            )),
            StepKind::Group(steps) => self.sequence(steps, at),
            StepKind::Capture {
                name,
                count,
                body,
                trimmed,
            } => {
                if !self.names.insert(name.text.clone()) {
                    self.report(Diagnostic::new(
                        Code::CaptureDuplicate,
                        name.span,
                        format!("the capture {} is named twice", quoted(shown(&name.text))),
                    ));
                }
                // The VM refuses a capture there; a hidden one is removed
                // before the VM sees it, so it is refused here.
                if at.windowed && hidden(&name.text) {
                    self.report(Diagnostic::new(
                        Code::Placement,
                        name.span,
                        "a snippet with a capture cannot be used inside this",
                    ));
                }
                if at.repeated {
                    self.report(
                        Diagnostic::new(
                            Code::CaptureInRepetition,
                            name.span,
                            format!(
                                "the capture {} cannot sit inside something that matches \
                                 more than once",
                                quoted(shown(&name.text))
                            ),
                        )
                        .with_help("describe one item as its own pattern and use `find all`"),
                    );
                }
                // A count capture repeats its body.
                self.step(body, if *count { repeated } else { at });
                self.captures.insert(
                    name.text.clone(),
                    Seen {
                        trimmed: *trimmed,
                        max_chars: if *count { None } else { max_chars(body) },
                    },
                );
                self.now_present(name.text.clone());
            }
            StepKind::Context { child, .. } => self.step(
                child,
                At {
                    windowed: true,
                    ..inside
                },
            ),
            StepKind::UpTo { include, stops } => {
                self.stops(stops, span);
                if !include {
                    self.followed(stops, at.follow, span);
                }
            }
            StepKind::WholeWord { item, word } => {
                self.step(item, at);
                if let Some(word) = word {
                    self.set(word, false);
                }
            }
            StepKind::Except { item, except } => {
                // Either side of `except` is refused a capture by the VM; a
                // hidden one must be refused here (SAFEX23 §4.4).
                self.step(
                    item,
                    At {
                        windowed: true,
                        ..inside
                    },
                );
                self.step(
                    except,
                    At {
                        excepted: true,
                        windowed: true,
                        ..inside
                    },
                );
            }
            StepKind::SameName(name) => {
                self.reference(name);
            }
            StepKind::SameText(name) => {
                if self.scope == Some(Scope::Anywhere) {
                    self.report(Diagnostic::new(
                        Code::SameTextInSearch,
                        span,
                        "`the same text as` cannot be used with `anywhere in the text`",
                    ));
                }
                if let Some(max) = self.reference(name) {
                    if max.is_none_or(|m| m > u64::from(self.max_same_text_length)) {
                        self.report(
                            Diagnostic::new(
                                Code::SameTextUnbounded,
                                name.span,
                                format!(
                                    "the capture {} may be longer than {} characters",
                                    quoted(shown(&name.text)),
                                    self.max_same_text_length
                                ),
                            )
                            .with_help("bound it, for example `between 1 and 64 of letter`"),
                        );
                    }
                }
            }
            StepKind::SameCount { counted, name, .. } => {
                self.step(counted, repeated);
                self.reference(name);
            }
            StepKind::Nested {
                open,
                close,
                depth,
                inner,
            } => {
                // The VM would call a depth of 0 a malformed tree. To the
                // author it is a bound that can match nothing.
                if *depth == 0 {
                    self.report(Diagnostic::new(
                        Code::Bound,
                        span,
                        "`nested` needs a depth of at least 1: the outermost group counts",
                    ));
                }
                self.literal(open, span);
                self.literal(close, span);
                self.step(inner, repeated);
            }
            StepKind::Wrapped { open, close, item } => {
                self.literal(open, span);
                self.literal(close, span);
                self.step(
                    item,
                    At {
                        windowed: true,
                        ..inside
                    },
                );
            }
        }
    }

    /// Each branch starts from the same captures; afterwards only those in
    /// every branch are surely present.
    fn branches(&mut self, branches: impl Iterator<Item = &'a [Step]>, at: At<'a>) {
        // Only what the branches add differs between them, so only that is
        // intersected.
        let mut common: Option<BTreeSet<String>> = None;
        for branch in branches {
            let mark = self.added.len();
            self.sequence(branch, at);
            let new: BTreeSet<String> = self.take_back(mark).into_iter().collect();
            match &mut common {
                None => common = Some(new),
                Some(c) => c.retain(|name| new.contains(name)),
            }
        }
        for name in common.unwrap_or_default() {
            self.now_present(name);
        }
    }
}

/// Does `step` begin by matching exactly one of the stops?
fn matches_stops(step: &Step, wanted: &[&str]) -> bool {
    match &step.kind {
        StepKind::Text(t, Case::Exact) => wanted == [t.as_str()],
        StepKind::Set(SetExpr { first, rest }) if rest.is_empty() => match &first.kind {
            AtomKind::OneOf(list) if list.len() == wanted.len() => {
                let mut a: Vec<&str> = list.iter().map(String::as_str).collect();
                let mut b = wanted.to_vec();
                a.sort_unstable();
                b.sort_unstable();
                a == b
            }
            _ => false,
        },
        StepKind::InlineEither(branches) => {
            branches.len() == wanted.len() && {
                let texts: BTreeSet<&str> = branches
                    .iter()
                    .filter_map(|b| match &b.kind {
                        StepKind::Text(t, Case::Exact) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                wanted.iter().all(|w| texts.contains(w))
            }
        }
        StepKind::Group(steps) => steps.first().is_some_and(|s| matches_stops(s, wanted)),
        StepKind::Capture { body, .. } => matches_stops(body, wanted),
        _ => false,
    }
}
