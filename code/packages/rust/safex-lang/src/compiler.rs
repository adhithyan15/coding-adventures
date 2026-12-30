//! # From source to a checked pattern
//!
//! ```text
//! parse ─▶ check (language rules) ─▶ lower ─▶ safex-vm compile ─▶ lists ─▶ probes
//!                                             (validators,        (each     (the -W
//!                                              ambiguity check)    splits    warnings)
//!                                                                  one way)
//! ```
//!
//! An error at any stage stops there with [`Diagnostics`]. A
//! [`CompiledPattern`] therefore means every stage accepted the pattern. It
//! does **not** mean the pattern is proved safe: SAFEX21 §12 records the
//! evidence status of each claim, and each is `not-live` or modelled.

use crate::ast::*;
use crate::check::{self, DEFAULT_MAX_SAME_TEXT_LENGTH};
use crate::diag::{quoted, Code, Diagnostic, Diagnostics, Severity};
use crate::front::SourceLimits;
use crate::link::{strip_hidden, Library};
use crate::loader::{ModuleLimits, Modules};
use crate::lower::{Budget, Lowered, Lowerer};
use crate::{shape, split};
use safex_vm::{
    CheckedPattern, CompileError, DiagnosticId, Limits, Match, MatchError, MatchResource,
    TemplatePart,
};
use std::collections::BTreeMap;

/// Every limit of one compilation.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Limits on the source text.
    pub source: SourceLimits,
    /// The VM's budgets, for compiling and for every later call.
    pub vm: Limits,
    /// SAFEX20 §7.3.
    pub max_same_text_length: u32,
    /// Host-supplied parameter entries, checked before iteration.
    pub max_parameters: usize,
    /// UTF-8 bytes in one supplied key, checked before lookup or formatting.
    pub max_parameter_name_bytes: usize,
    /// The longest parameter value, in bytes.
    pub max_parameter_bytes: usize,
    /// SAFEX20 §9: cumulative branches made by expansion.
    pub max_choice_expansion: u32,
    /// Look for the `-W` warnings. Costs one more ambiguity check.
    pub warnings: bool,
    /// The whole-file budgets of [`crate::explain()`].
    pub explain: ExplainLimits,
    /// SAFEX23 §9.
    pub modules: ModuleLimits,
}

/// What one [`crate::explain()`] call may spend on a whole file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExplainLimits {
    /// Patterns compiled. The rest are listed as not analysed.
    pub max_patterns: usize,
    /// Ambiguity-check steps, shared by those patterns and by both passes.
    pub max_ambiguity_check_steps: u64,
    /// Diagnostics written out. The rest are counted.
    pub max_diagnostics: usize,
    /// Bytes of report for one file. What does not fit is said to be **not
    /// shown**; a snippet can name far more than its source holds.
    pub max_report_bytes: usize,
}

impl Default for ExplainLimits {
    fn default() -> Self {
        ExplainLimits {
            max_patterns: 64,
            max_ambiguity_check_steps: 32_000_000,
            max_diagnostics: 256,
            max_report_bytes: 256 * 1024,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            source: SourceLimits::default(),
            vm: Limits::default(),
            max_same_text_length: DEFAULT_MAX_SAME_TEXT_LENGTH,
            max_parameters: 256,
            max_parameter_name_bytes: 64 * 1024,
            max_parameter_bytes: 4096,
            max_choice_expansion: 1024,
            warnings: true,
            explain: ExplainLimits::default(),
            modules: ModuleLimits::default(),
        }
    }
}

/// Parameter values, by name.
pub type Parameters = BTreeMap<String, String>;

/// A pattern that passed every check, ready to run.
#[derive(Debug)]
pub struct CompiledPattern {
    /// The pattern's name.
    pub name: String,
    /// The VM's checked program.
    pub checked: CheckedPattern,
    /// Warnings; none of them blocks use.
    pub warnings: Vec<Diagnostic>,
    /// The syntax it came from.
    pub syntax: PatternDecl,
}

/// Why a call on a compiled pattern failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperationError {
    /// `SFX-OP-001`, or a replacement template this pattern cannot fill.
    Refused(Diagnostic),
    /// A runtime budget ran out. Never reported as "no match".
    Match(MatchError),
}

impl std::fmt::Display for OperationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(d) => d.fmt(f),
            Self::Match(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for OperationError {}

impl CompiledPattern {
    fn failed(&self, e: MatchError) -> OperationError {
        match e {
            MatchError::OperationNotAllowed { operation } => OperationError::Refused(
                Diagnostic::new(
                    Code::OperationNotAllowed,
                    self.syntax.name.span,
                    format!(
                        "{operation:?} is not allowed: pattern {} is tied to the start of \
                         the text",
                        quoted(&self.name)
                    ),
                )
                .with_help("use `find`, or the scope `anywhere in the text` or `each line`"),
            ),
            other => OperationError::Match(other),
        }
    }

    /// Does the text match?
    ///
    /// # Errors
    ///
    /// A runtime budget.
    pub fn is_match(&self, text: &str) -> Result<bool, OperationError> {
        self.checked.is_match(text).map_err(|e| self.failed(e))
    }

    /// The first match.
    ///
    /// # Errors
    ///
    /// A runtime budget.
    pub fn find(&self, text: &str) -> Result<Option<Match>, OperationError> {
        self.checked.find(text).map_err(|e| self.failed(e))
    }

    /// Every match, left to right.
    ///
    /// # Errors
    ///
    /// `SFX-OP-001` for a scope tied to the start, or a runtime budget.
    pub fn find_all(&self, text: &str) -> Result<Vec<Match>, OperationError> {
        self.checked.find_all(text).map_err(|e| self.failed(e))
    }

    /// The pieces between matches.
    ///
    /// # Errors
    ///
    /// As [`Self::find_all`].
    pub fn split<'t>(&self, text: &'t str) -> Result<Vec<&'t str>, OperationError> {
        self.checked.split(text).map_err(|e| self.failed(e))
    }

    /// Replace every match. In `template`, `{name}` inserts a capture and `{{`
    /// is a brace (SAFEX20 §11).
    ///
    /// # Errors
    ///
    /// A bad template, `SFX-OP-001`, or a runtime budget.
    pub fn replace(&self, text: &str, template: &str) -> Result<String, OperationError> {
        // Template source is input too. Admit it before scanning escaped
        // braces or copying literals, even if no match would use those parts.
        let limit = self.checked.limits().max_input_bytes;
        if template.len() > limit {
            return Err(OperationError::Match(MatchError::LimitExceeded {
                resource: MatchResource::InputBytes,
                limit: limit as u64,
            }));
        }
        let parts = self.template(template).map_err(OperationError::Refused)?;
        self.checked
            .replace(text, &parts)
            .map_err(|e| self.failed(e))
    }

    /// Parse a replacement template in one forward pass.
    fn template(&self, template: &str) -> Result<Vec<TemplatePart>, Diagnostic> {
        let at = |code, start: usize, message: String| {
            Diagnostic::new(
                code,
                Span {
                    start,
                    end: template.len(),
                },
                message,
            )
        };
        let max = self.checked.limits().max_template_parts;
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            literal.push_str(&rest[..open]);
            let offset = template.len() - rest.len() + open;
            rest = &rest[open + 1..];
            if let Some(after) = rest.strip_prefix('{') {
                literal.push('{');
                rest = after;
                continue;
            }
            let Some(close) = rest.find('}') else {
                return Err(at(Code::Syntax, offset, "`{` without `}`".into()));
            };
            let name = &rest[..close];
            if !self
                .checked
                .capture_names()
                .iter()
                .any(|n| n.join(".") == name)
            {
                return Err(at(
                    Code::UnknownName,
                    offset,
                    format!("the pattern has no capture {}", quoted(name)),
                ));
            }
            if !literal.is_empty() {
                parts.push(TemplatePart::Literal(std::mem::take(&mut literal)));
            }
            parts.push(TemplatePart::Capture(
                name.split('.').map(str::to_owned).collect(),
            ));
            rest = &rest[close + 1..];
            if parts.len() > max {
                return Err(at(
                    Code::CompileLimit,
                    offset,
                    format!("the template has more than {max} parts"),
                ));
            }
        }
        literal.push_str(rest);
        if !literal.is_empty() {
            parts.push(TemplatePart::Literal(literal));
        }
        Ok(parts)
    }
}

/// Is there one repetition both nodes are inside? `Some(true)` if one of
/// them is a separated repetition.
fn shared_repetition(lowered: &Lowered, nodes: [usize; 2]) -> Option<bool> {
    lowered
        .repetitions
        .iter()
        .filter(|&&(a, b, _)| nodes.iter().all(|&n| a <= n && n <= b))
        .map(|&(_, _, separated)| separated)
        .max()
}

/// The VM's diagnostic for a pattern, in this front end's codes and spans.
fn from_vm(e: &CompileError, fallback: Span, lowered: &Lowered) -> Diagnostic {
    use DiagnosticId as Id;
    let span_of = |s: safex_vm::ir::Span| Span {
        start: s.start,
        end: s.end,
    };
    let code = match e.id {
        Id::ParseLimit => Code::TooComplex,
        Id::RepeatLimit => Code::RepeatLimit,
        Id::CompileLimit => Code::CompileLimit,
        Id::WorkspaceLimit => Code::WorkspaceLimit,
        Id::AmbiguityCheckLimit => Code::AmbiguityCheckLimit,
        Id::AmbiguousSteps => Code::AmbiguousSteps,
        Id::AmbiguousChoice => Code::AmbiguousChoice,
        Id::AmbiguousRepetition => Code::AmbiguousRepetition,
        Id::OverlappingStops => Code::OverlappingStops,
        Id::Placement => Code::Placement,
        Id::CaptureInRepetition => Code::CaptureInRepetition,
        Id::NotSupportedInM1 => Code::NotYetSupported,
        // `the same text as`. This front end still refuses it before lowering
        // (`SFX-NYI-001`), so the VM should not report these; if it does, they
        // carry the codes SAFEX20 gives them.
        Id::SameTextInSearch => Code::SameTextInSearch,
        Id::SameTextTooLong => Code::SameTextUnbounded,
        Id::AmbiguousBeforeCapture => Code::SameTextPrefixSplit,
        Id::CaptureNotPresent => Code::SameTextAbsent,
        // This front end builds the IR, so a bad tree is its own fault.
        Id::BadReference
        | Id::MalformedIr
        | Id::UnknownVersion
        | Id::InconsistentPolicies
        | Id::CompilerInvariant => Code::Internal,
    };
    let mut d = Diagnostic::new(code, e.span.map_or(fallback, span_of), e.explanation);
    if let Some(a) = &e.ambiguity {
        let nodes = [a.steps[0].node.0, a.steps[1].node.0];
        // One reading takes some text as a separator, the other as part of
        // another step. (Splits wholly inside one repetition cannot change a
        // result, since no capture can sit there.)
        let separator = nodes
            .iter()
            .any(|&n| lowered.separators.iter().any(|&(a, b)| a <= n && n <= b));
        if code != Code::AmbiguousChoice && separator {
            d.code = Code::AmbiguousSeparator;
            d.message = "a separator can also occur inside an item or another step".into();
        }
        d.span = span_of(a.steps[0].span);
        d.related.push((
            span_of(a.steps[1].span),
            "the other reading uses this".into(),
        ));
        let reading = |captures: &[Option<std::ops::Range<usize>>]| {
            // Capture names are in arena order, as the VM numbers them.
            let names = lowered.pattern.nodes.iter().filter_map(|n| match &n.kind {
                safex_vm::ir::NodeKind::Capture { name, .. } => Some(name.join(".")),
                _ => None,
            });
            let values: Vec<String> = names
                .zip(captures)
                .map(|(name, range)| match range {
                    Some(r) => format!("{name} = {}", quoted(&a.witness[r.clone()])),
                    None => format!("{name} is absent"),
                })
                .collect();
            if values.is_empty() {
                "no capture".to_owned()
            } else {
                values.join(", ")
            }
        };
        d.help = Some(if a.readings[0] == a.readings[1] {
            format!(
                "the text {} can be read two ways, by different branches",
                quoted(&a.witness)
            )
        } else {
            format!(
                "the text {} can be read two ways: {} or {}",
                quoted(&a.witness),
                reading(&a.readings[0]),
                reading(&a.readings[1])
            )
        });
    }
    d
}

pub(crate) fn budget(options: &Options) -> Budget {
    Budget {
        max_nodes: options.vm.max_ast_nodes,
        max_class_ranges: options.vm.max_class_ranges,
        max_literal_bytes: options.vm.max_program_bytes,
        max_choice_expansion: options.max_choice_expansion,
    }
}

/// The most probes of repetitions taken alone.
pub(crate) const MAX_ROUND_PROBES: usize = 16;
/// Up to this many rounds after the first are probed as written; more are
/// probed as `any number of`, which finds no less.
const MAX_EXACT_ROUNDS: u32 = 8;

/// Has this exactly one way to match any text it matches?
fn fixed(step: &Step) -> bool {
    match &step.kind {
        // In `nested` the next character decides every step.
        StepKind::Text(..)
        | StepKind::Param(_)
        | StepKind::Set(_)
        | StepKind::LineBreak { .. }
        | StepKind::Nested { .. } => true,
        StepKind::Group(steps) => steps.iter().all(fixed),
        StepKind::Repeat {
            count,
            item,
            separator: None,
        } => count.bounds().1 == Some(count.bounds().0) && fixed(item),
        _ => false,
    }
}

/// Something to probe by itself, borrowed from the tree. It is built only
/// when it is probed, one at a time.
pub(crate) struct Round<'a> {
    /// The separator, if there is one, then the item.
    parts: [Option<&'a Step>; 2],
    /// `None`: one round. `Some`: several rounds one after another, at most
    /// that many or, if `None` inside, any number.
    several: Option<Option<u32>>,
    span: Span,
}

impl Round<'_> {
    /// The steps to probe.
    fn steps(&self) -> Vec<Step> {
        let mut round = Vec::new();
        for part in self.parts.into_iter().flatten() {
            match &part.kind {
                StepKind::Group(inner) => round.extend(inner.iter().cloned()),
                _ => round.push(part.clone()),
            }
        }
        let Some(most) = self.several else {
            return round;
        };
        vec![Step {
            span: self.span,
            kind: StepKind::Repeat {
                count: most.map_or(Count::Any, Count::AtMost),
                item: Box::new(Step {
                    span: self.span,
                    kind: StepKind::Group(round),
                }),
                separator: None,
            },
        }]
    }
}

/// What to probe for each repetition that runs more than once and can split
/// its text more than one way:
///
/// ```text
///   item (sep item) (sep item) …
///        └───1───┘                 one round: a split inside it
///        └───────2──────────┘      several: a split **between** rounds
/// ```
///
/// The second is only needed with a separator: `a`, then rounds of
/// `a+ a`, reads `aaaaa` as `a|aa a|a` or `a|aaa a`, and no single round
/// shows it.
pub(crate) fn rounds_to_probe(steps: &[Step]) -> Vec<Round<'_>> {
    let mut found = Vec::new();
    for step in every_step(steps) {
        // The most rounds after the first item, where there is a separator.
        let (parts, after) = match &step.kind {
            StepKind::Repeat {
                count,
                item,
                separator,
            } if count.bounds().1.is_none_or(|max| max > 1) => (
                [separator.as_deref(), Some(&**item)],
                separator
                    .is_some()
                    .then(|| count.bounds().1.map(|max| max - 1)),
            ),
            StepKind::Separated { item, separator } => {
                ([Some(&**separator), Some(&**item)], Some(None))
            }
            _ => continue,
        };
        if parts.iter().flatten().all(|p| fixed(p)) {
            continue;
        }
        found.push(Round {
            parts,
            several: None,
            span: step.span,
        });
        // With one round after the first item there is nothing between.
        if let Some(most) = after.filter(|most| *most != Some(1)) {
            found.push(Round {
                parts,
                several: Some(most.filter(|&m| m <= MAX_EXACT_ROUNDS)),
                span: step.span,
            });
        }
    }
    found
}

/// Does a step look around: `after`, `before` or `as a whole word`?
fn looks_around(steps: &[Step]) -> bool {
    every_step(steps).iter().any(|s| {
        matches!(
            s.kind,
            StepKind::Context { .. } | StepKind::WholeWord { .. }
        )
    })
}

/// `steps` with every look-around taken away, so that they can be probed.
///
/// A look-around only ever **removes** readings, so if this has one reading
/// per text, so does the original: a clean probe of it is a clean answer. A
/// split found in it may be one the look-arounds rule out, and is reported
/// as one that *may* be there.
///
/// Without this the check could not run at all: the VM's search takes every
/// window to pass, and cannot confirm what it then finds.
///
/// Recursion follows the tree, whose depth [`crate::front::MAX_NESTING`]
/// bounds.
fn without_look_arounds(steps: &[Step]) -> Vec<Step> {
    let mut steps = steps.to_vec();
    steps.iter_mut().for_each(drop_look_arounds);
    steps
}

fn drop_look_arounds(step: &mut Step) {
    match &step.kind {
        StepKind::Context { .. } => step.kind = StepKind::Group(Vec::new()),
        StepKind::WholeWord { item, .. } => {
            *step = (**item).clone();
            drop_look_arounds(step);
        }
        _ => step.children_mut().into_iter().for_each(drop_look_arounds),
    }
}

/// Does a step test where it is: an anchor, `rest of`, or a look-around? A
/// round probed alone is at the start and the end of its own text, so such a
/// test may hold there and in no round of the whole pattern.
fn tests_position(steps: &[Step]) -> bool {
    looks_around(steps)
        || every_step(steps).iter().any(|s| {
            matches!(
                s.kind,
                StepKind::Position(_) | StepKind::RestOfLine | StepKind::RestOfText
            )
        })
}

/// How a split found in a round with a position test is worded.
const MAY_HERE: &str =
    "may be split in more than one way (it was checked apart from the text around it)";

/// How a split that may be ruled out by a look-around is worded.
const MAY: &str = "may be split in more than one way (look-arounds were set aside to check it)";

fn not_analysed(span: Span) -> Diagnostic {
    Diagnostic::new(
        Code::WarningsNotAnalysed,
        span,
        "the check for harmless splits could not be completed; warnings may be missing",
    )
}

/// Probe each repetition alone. A split found there is a split of the whole
/// pattern, and a harmless one, since the pattern compiled.
fn round_warnings(
    pattern: &PatternDecl,
    parameters: &Parameters,
    options: &Options,
) -> Option<Diagnostic> {
    let mut unfinished = None;
    for (index, probed) in rounds_to_probe(&pattern.steps).into_iter().enumerate() {
        if index >= MAX_ROUND_PROBES {
            unfinished = Some(not_analysed(pattern.name.span));
            break;
        }
        let span = probed.span;
        let mut round = probed.steps();
        let tested = tests_position(&round);
        let looked = looks_around(&round);
        if looked {
            round = without_look_arounds(&round);
        }
        match probe(Scope::WholeText, &round, span, parameters, options) {
            Probe::Clean => {}
            Probe::Refused(refused) if refused.0.ambiguity.is_some() => {
                let mut d = from_vm(&refused.0, span, &refused.1);
                d.code = Code::AmbiguousRepetitionW;
                d.span = span;
                d.related.clear();
                let (what, example) = match probed.several {
                    None => ("one round of this repetition", "a round matching"),
                    Some(_) => ("the rounds of this repetition", "rounds matching"),
                };
                let how = if looked {
                    MAY
                } else if tested {
                    MAY_HERE
                } else {
                    "can be split in more than one way"
                };
                d.message = format!("{what} {how}; every split gives the same result");
                d.help = refused
                    .0
                    .ambiguity
                    .as_ref()
                    .map(|a| format!("for example {example} {}", quoted(&a.witness)));
                return Some(d);
            }
            Probe::Refused(_) | Probe::Unbuilt(_) => {
                unfinished = Some(not_analysed(pattern.name.span));
            }
        }
    }
    unfinished
}

/// Why `SFX-PRIM-006` could not be checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unchecked {
    /// A budget ran out, so a larger one may settle it.
    Budget,
    /// The prefix has a shape the check does not cover.
    Shape,
}

/// Why a probe says nothing, or what it found.
enum Probe {
    /// The pattern has one derivation only.
    Clean,
    /// The probe could not be lowered.
    Unbuilt(Diagnostic),
    /// The VM refused it: an ambiguity, or a budget.
    Refused(Box<(CompileError, Lowered)>),
}

/// Run the VM's ambiguity check on a probe of `steps`: the same pattern with a
/// capture around every step that can carry one. An ambiguity there that the
/// real pattern does not have is a split that no result shows.
fn probe(
    scope: Scope,
    steps: &[Step],
    span: Span,
    parameters: &Parameters,
    options: &Options,
) -> Probe {
    let lowered = match Lowerer::new(budget(options), parameters, true).pattern(scope, steps, span)
    {
        Ok(lowered) => lowered,
        Err(d) => return Probe::Unbuilt(d),
    };
    match CheckedPattern::compile(&lowered.pattern, options.vm) {
        Ok(_) => Probe::Clean,
        Err(e) => Probe::Refused(Box::new((e, lowered))),
    }
}

fn warnings_of(
    scope: Scope,
    pattern: &PatternDecl,
    parameters: &Parameters,
    options: &Options,
) -> Option<Diagnostic> {
    let span = pattern.name.span;
    let settled = |probe: &Probe| match probe {
        Probe::Clean => true,
        Probe::Unbuilt(_) => false,
        Probe::Refused(refused) => refused.0.ambiguity.is_some(),
    };
    let mut found = probe(scope, &pattern.steps, span, parameters, options);
    let mut looked = false;
    if !settled(&found) && looks_around(&pattern.steps) {
        looked = true;
        let plain = without_look_arounds(&pattern.steps);
        found = probe(scope, &plain, span, parameters, options);
    }
    let (error, lowered) = match found {
        Probe::Clean => return round_warnings(pattern, parameters, options),
        Probe::Unbuilt(_) => return Some(not_analysed(span)),
        Probe::Refused(refused) => *refused,
    };
    if error.ambiguity.is_none() {
        return Some(not_analysed(span));
    }
    let mut d = from_vm(&error, span, &lowered);
    let nodes = error
        .ambiguity
        .as_ref()
        .map(|a| [a.steps[0].node.0, a.steps[1].node.0])?;
    d.code = match shared_repetition(&lowered, nodes) {
        Some(true) => Code::AmbiguousSeparatorW,
        Some(false) => Code::AmbiguousRepetitionW,
        None => Code::AmbiguousStepsW,
    };
    let how = if looked {
        MAY
    } else {
        "can be split in more than one way"
    };
    d.message = format!("this text {how}; every split gives the same result");
    // The probe's capture names mean nothing to the author.
    d.help = error
        .ambiguity
        .as_ref()
        .map(|a| format!("for example the text {}", quoted(&a.witness)));
    Some(d)
}

/// Can a step match the empty text? Answered "yes" when in doubt.
fn solid(step: &Step) -> bool {
    match &step.kind {
        StepKind::Text(t, _) => !t.is_empty(),
        StepKind::Set(_)
        | StepKind::Plural(_)
        | StepKind::Wrapped { .. }
        | StepKind::Nested { .. } => true,
        StepKind::LineBreak { .. } => true,
        StepKind::Group(steps) => steps.iter().any(solid),
        StepKind::Capture {
            body, count: false, ..
        } => solid(body),
        StepKind::WholeWord { item, .. } | StepKind::Except { item, .. } => solid(item),
        _ => false,
    }
}

/// Would two derivations of this step show up in a probe? The probe puts
/// captures around the steps of a sequence and after the first round of an
/// outermost repetition; splits it cannot reach must be ruled out by shape.
fn probe_sees(step: &Step) -> bool {
    let all = || step.children().into_iter().all(probe_sees);
    match &step.kind {
        StepKind::Text(..)
        | StepKind::Param(_)
        | StepKind::Set(_)
        | StepKind::Plural(_)
        | StepKind::RestOfLine
        | StepKind::RestOfText
        | StepKind::LineBreak { .. }
        | StepKind::Position(_)
        | StepKind::UpTo { .. }
        // A balanced group is one derivation: each character opens, closes
        // or fills.
        | StepKind::Nested { .. } => true,
        StepKind::Optional(x) => solid(x) && all(),
        StepKind::Repeat {
            count,
            item,
            separator: None,
        } => {
            if count.bounds().1.is_some_and(|max| max <= 1) {
                solid(item) && all()
            } else {
                matches!(item.kind, StepKind::Set(_))
                    || matches!(&item.kind, StepKind::Text(t, _) if !t.is_empty())
            }
        }
        StepKind::InlineEither(_)
        | StepKind::BlockEither(_)
        | StepKind::Group(_)
        | StepKind::Capture { .. }
        | StepKind::Context { .. }
        | StepKind::WholeWord { .. }
        | StepKind::Except { .. }
        | StepKind::Wrapped { .. } => all(),
        _ => false,
    }
}

/// The steps up to and including the capture `name`, however deep it is:
/// groups and branches are cut just after it. `None` if it is not there.
///
/// Recursion follows the tree, whose depth [`crate::front::MAX_NESTING`]
/// bounds.
fn up_to_capture(steps: &[Step], name: &str) -> Option<Vec<Step>> {
    let holds = |s: &Step| {
        every_step(std::slice::from_ref(s))
            .iter()
            .any(|s| matches!(&s.kind, StepKind::Capture { name: n, .. } if n.text == name))
    };
    let at = steps.iter().position(holds)?;
    let mut prefix = steps[..at].to_vec();
    let found = &steps[at];
    let kind = match &found.kind {
        StepKind::Group(inner) => StepKind::Group(up_to_capture(inner, name)?),
        StepKind::BlockEither(branches) => StepKind::BlockEither(
            branches
                .iter()
                .map(|b| up_to_capture(b, name).unwrap_or_else(|| b.clone()))
                .collect(),
        ),
        other => other.clone(),
    };
    prefix.push(Step {
        span: found.span,
        kind,
    });
    Some(prefix)
}

/// The most compared captures one pattern may have. Each needs its own run of
/// the ambiguity check.
pub(crate) const MAX_COMPARED: usize = 8;

/// The captures `the same text as` refers to, each once, with the first step
/// that does.
pub(crate) fn compared(steps: &[Step]) -> Vec<(&Name, Span)> {
    let mut seen = std::collections::BTreeSet::new();
    every_step(steps)
        .into_iter()
        .filter_map(|s| match &s.kind {
            StepKind::SameText(name) if seen.insert(&name.text) => Some((name, s.span)),
            _ => None,
        })
        .collect()
}

/// SAFEX20 §7.3 item 2 (`SFX-PRIM-006`): everything up to a compared capture
/// must have only one derivation, not only one result.
///
/// Every comparison is checked, at any depth, and **anything that could not be
/// checked is refused**.
fn prefix_splits(
    pattern: &PatternDecl,
    parameters: &Parameters,
    options: &Options,
) -> Option<(Diagnostic, Option<Unchecked>)> {
    for (index, (name, span)) in compared(&pattern.steps).into_iter().enumerate() {
        // The flag says the check did not finish.
        let refuse = |why: &str, unchecked: Option<Unchecked>| {
            let d = Diagnostic::new(
                Code::SameTextPrefixSplit,
                span,
                format!(
                    "the steps up to the capture {} {why}, so it cannot be compared",
                    quoted(&name.text)
                ),
            );
            Some((d, unchecked))
        };
        if index >= MAX_COMPARED {
            return refuse(
                "are one comparison too many to check",
                Some(Unchecked::Shape),
            );
        }
        let Some(prefix) = up_to_capture(&pattern.steps, &name.text) else {
            return refuse("could not be found", Some(Unchecked::Shape));
        };
        if !prefix.iter().all(probe_sees) {
            return refuse(
                "repeat something that can itself be split, which is not checked",
                Some(Unchecked::Shape),
            );
        }
        // Whole text, so that every split must account for the same span.
        match probe(Scope::WholeText, &prefix, span, parameters, options) {
            Probe::Clean => {}
            Probe::Unbuilt(d) => return Some((d, Some(Unchecked::Shape))),
            Probe::Refused(refused) => {
                return if refused.0.ambiguity.is_some() {
                    refuse("can match the same text in two ways", None)
                } else {
                    refuse(
                        "could not be checked within the budget",
                        Some(Unchecked::Budget),
                    )
                };
            }
        }
    }
    None
}

/// An item, a separator and the bounds on the count.
type ListParts<'a> = (&'a Step, &'a Step, (u32, Option<u32>));

/// The parts of a step that is a separated list.
fn as_list(step: &Step) -> Option<ListParts<'_>> {
    match &step.kind {
        StepKind::Repeat {
            count,
            item,
            separator: Some(separator),
        } => Some((item, separator, count.bounds())),
        StepKind::Separated { item, separator } => Some((item, separator, (1, None))),
        _ => None,
    }
}

/// Might the pattern hold a list: one written with `separated by`, or one
/// written out by hand, which needs a repetition?
pub(crate) fn has_list(steps: &[Step]) -> bool {
    every_step(steps).into_iter().any(|s| {
        matches!(
            s.kind,
            StepKind::Optional(_) | StepKind::Repeat { .. } | StepKind::Separated { .. }
        )
    })
}

/// One list to judge, however it was written.
struct Candidate {
    item: safex_vm::ir::Pattern,
    separator: safex_vm::ir::Pattern,
    bounds: (u32, Option<u32>),
    span: Span,
    item_span: Span,
    separator_span: Span,
    /// Set if this is another reading than the list's: its item and
    /// separator.
    named: Option<(Span, Span)>,
}

/// SAFEX20 §7.5: every separated list splits one way only, written with
/// `separated by` or written out (see [`crate::shape`]). **Anything that
/// could not be checked is refused.** All the lists of a pattern share one
/// budget.
fn split_lists(
    scope: Scope,
    pattern: &PatternDecl,
    lowered: &Lowered,
    parameters: &Parameters,
    options: &Options,
) -> Option<Diagnostic> {
    if !has_list(&pattern.steps) {
        return None;
    }
    let mut left = split::Budget {
        steps: options.vm.max_ambiguity_check_steps,
        bytes: options.vm.max_ambiguity_check_bytes,
    };
    // The list search reads no `nested`. One inside an item or separator ends
    // the search like a budget does, and the message must say so.
    let unreadable = every_step(&pattern.steps)
        .iter()
        .any(|s| matches!(s.kind, StepKind::Nested { .. }));
    let why = if !unreadable {
        "within the budget"
    } else {
        "(it ran out of budget, or an item or separator holds `nested`, \
         which it cannot read)"
    };
    let unfinished = |span: Span| {
        Diagnostic::new(
            Code::AmbiguityCheckLimit,
            span,
            format!(
                "the check that this separated list splits one way only could not be \
                 completed {why}, so the pattern was not analysed"
            ),
        )
    };
    let Ok(hand) = shape::hand_written(&lowered.pattern, &lowered.lists, &mut left) else {
        return Some(unfinished(pattern.name.span));
    };
    let span_of = |s: safex_vm::ir::Span| Span {
        start: s.start,
        end: s.end,
    };
    let written = every_step(&pattern.steps)
        .into_iter()
        .filter_map(|step| Some((step.span, as_list(step)?)))
        .map(|(span, (item, separator, bounds))| {
            let alone = |part: &Step| {
                Lowerer::new(budget(options), parameters, false)
                    .pattern(Scope::WholeText, std::slice::from_ref(part), part.span)
                    .map(|l| l.pattern)
            };
            Ok(Candidate {
                item: alone(item)?,
                separator: alone(separator)?,
                bounds,
                span,
                item_span: item.span,
                separator_span: separator.span,
                named: None,
            })
        });
    let found = hand.into_iter().map(|found| {
        Ok(Candidate {
            item: found.item,
            separator: found.separator,
            bounds: found.bounds,
            span: span_of(found.span),
            item_span: span_of(found.item_span),
            separator_span: span_of(found.separator_span),
            named: found
                .named
                .map(|(item, separator)| (span_of(item), span_of(separator))),
        })
    });
    for candidate in written.chain(found) {
        let candidate: Candidate = match candidate {
            Ok(c) => c,
            Err(d) => return Some(d),
        };
        let list = split::List {
            item: &candidate.item,
            separator: &candidate.separator,
            bounds: candidate.bounds,
            one_line: matches!(scope, Scope::EachLine | Scope::EachLineUnicode),
        };
        match split::check(&list, &mut left) {
            split::Outcome::OneWay => {}
            split::Outcome::NotAnalysed => {
                return Some(unfinished(candidate.span));
            }
            split::Outcome::TwoWays(witness) => return Some(two_ways(&candidate, &witness)),
        }
    }
    None
}

/// The refusal of a list that splits two ways, or whose repetition can be
/// read as a list that does.
fn two_ways(candidate: &Candidate, witness: &split::Witness) -> Diagnostic {
    let message = match (candidate.named, witness.cut) {
        (None, true) => {
            "this separated list can be split in more than one way: a text that \
             matches the separator can reach into an item; keep it out of the item"
        }
        (None, false) => {
            "this separated list can be split in more than one way: one text has \
             two readings; make the item and the separator match something"
        }
        (Some(_), _) => {
            "this separated list is refused: written out like this it can also be \
             read as a list of other parts, and read that way it can be split in \
             more than one way; write it with `separated by`"
        }
    };
    let mut d = Diagnostic::new(Code::AmbiguousSeparator, candidate.span, message)
        .with_help(split_help(witness));
    let (item, separator) = candidate
        .named
        .unwrap_or((candidate.item_span, candidate.separator_span));
    d.related.push((item, "the item".into()));
    d.related.push((separator, "the separator".into()));
    if candidate.named.is_some() {
        d.related
            .push((candidate.item_span, "read the other way, an item".into()));
        d.related.push((
            candidate.separator_span,
            "read the other way, a separator".into(),
        ));
    }
    d
}

/// The text and its two splits, one to a line.
fn split_help(witness: &split::Witness) -> String {
    /// The most characters of a witness shown.
    const SHOWN: usize = 200;
    // `literal` escapes anything invisible (SAFEX20 §3).
    let show = |text: &str| match text.char_indices().nth(SHOWN) {
        None => crate::print::literal(text),
        Some((at, _)) => format!("{}…", crate::print::literal(&text[..at])),
    };
    let pieces = |list: &[String]| {
        if list.is_empty() {
            return "no item".to_owned();
        }
        let shown: Vec<String> = list.iter().take(16).map(|p| show(p)).collect();
        let more = if list.len() > shown.len() {
            " | …"
        } else {
            ""
        };
        format!("{}{more}", shown.join(" | "))
    };
    let around: Vec<String> = [(&witness.around.0, "before"), (&witness.around.1, "after")]
        .into_iter()
        .filter(|(text, _)| !text.is_empty())
        .map(|(text, side)| format!("{} {side} it", show(text)))
        .collect();
    let around = if around.is_empty() {
        String::new()
    } else {
        format!(" (with {})", around.join(" and "))
    };
    format!(
        "the text {}{around} splits two ways:\n      as the list reads it: {}\n      {}: {}",
        show(&witness.text),
        pieces(&witness.listed),
        if witness.cut {
            "cut at the separator"
        } else {
            "read the other way"
        },
        pieces(&witness.other),
    )
}

/// Check and compile one pattern of an already parsed file.
///
/// # Errors
///
/// Every language rule broken, or the first failure of lowering or of the VM.
pub fn compile_pattern(
    pattern: &PatternDecl,
    declared: &[Name],
    parameters: &Parameters,
    options: &Options,
) -> Result<CompiledPattern, Diagnostics> {
    analyse(pattern, declared, parameters, options).0
}

/// [`compile_pattern`], and whether it was refused because `SFX-PRIM-006`
/// could not be checked (as opposed to being found broken).
pub(crate) fn analyse(
    pattern: &PatternDecl,
    declared: &[Name],
    parameters: &Parameters,
    options: &Options,
) -> (Result<CompiledPattern, Diagnostics>, Option<Unchecked>) {
    let issues = parameter_issues(declared, parameters, options);
    if !issues.is_empty() {
        return (Err(Diagnostics(issues)), None);
    }
    let found = check::check(pattern, declared, options.max_same_text_length);
    let (mut warnings, errors): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|d| d.code.severity() == Severity::Warning);
    let fail = |mut errors: Vec<Diagnostic>, warnings: Vec<Diagnostic>| {
        errors.extend(warnings);
        Err(Diagnostics(errors))
    };
    let Some(scope) = pattern.scope else {
        return (fail(errors, warnings), None);
    };
    if !errors.is_empty() {
        return (fail(errors, warnings), None);
    }
    // Captures of uncaptured snippet uses have done their work in the check.
    let mut stripped = pattern.clone();
    strip_hidden(&mut stripped.steps);
    let pattern = &stripped;
    if let Some((d, unchecked)) = prefix_splits(pattern, parameters, options) {
        return (fail(vec![d], warnings), unchecked);
    }
    let span = pattern.name.span;
    let lowered =
        match Lowerer::new(budget(options), parameters, false).pattern(scope, &pattern.steps, span)
        {
            Ok(l) => l,
            Err(d) => return (fail(vec![d], warnings), None),
        };
    let checked = match CheckedPattern::compile(&lowered.pattern, options.vm) {
        Ok(c) => c,
        Err(e) => return (fail(vec![from_vm(&e, span, &lowered)], warnings), None),
    };
    if let Some(d) = split_lists(scope, pattern, &lowered, parameters, options) {
        return (fail(vec![d], warnings), None);
    }
    if options.warnings {
        warnings.extend(warnings_of(scope, pattern, parameters, options));
    }
    let compiled = CompiledPattern {
        name: pattern.name.text.clone(),
        checked,
        warnings,
        syntax: pattern.clone(),
    };
    (Ok(compiled), None)
}

/// The map is caller-owned. Its length and every key's byte length are
/// constant-time observations: refuse before walking an unadmitted collection,
/// comparing a long key, or materializing diagnostics for its entries.
pub(crate) fn admit_parameters(
    parameters: &Parameters,
    options: &Options,
) -> Result<(), Diagnostics> {
    if parameters.len() > options.max_parameters {
        return Err(Diagnostic::new(
            Code::ParameterCount,
            Span::default(),
            format!(
                "{} parameter values were supplied; the limit is {}",
                parameters.len(),
                options.max_parameters
            ),
        )
        .into());
    }
    for name in parameters.keys() {
        if name.len() > options.max_parameter_name_bytes {
            return Err(Diagnostic::new(
                Code::ParameterNameTooLong,
                Span::default(),
                format!(
                    "parameter name {} is {} bytes; the limit is {}",
                    quoted(name),
                    name.len(),
                    options.max_parameter_name_bytes
                ),
            )
            .into());
        }
    }
    Ok(())
}

/// Values are admitted after parsing so a known parameter retains its source
/// span, but before any value is linked, cloned, lowered or explained. A name
/// in a message is always a bounded quotation, even when it is undeclared.
pub(crate) fn admit_parameter_values(
    declared: &[Name],
    parameters: &Parameters,
    options: &Options,
) -> Result<(), Diagnostics> {
    if let Some((name, value)) = parameters
        .iter()
        .find(|(_, value)| value.len() > options.max_parameter_bytes)
    {
        let span = declared
            .iter()
            .find(|p| &p.text == name)
            .map_or(Span::default(), |p| p.span);
        return Err(Diagnostic::new(
            Code::ParameterTooLong,
            span,
            format!(
                "the value for {} is {} bytes; the limit is {}",
                quoted(name),
                value.len(),
                options.max_parameter_bytes
            ),
        )
        .into());
    }
    Ok(())
}

/// At most one unknown-name diagnostic per admitted entry. Borrow declaration
/// names rather than copying them, and avoid an entry-by-declaration scan.
fn parameter_issues(
    declared: &[Name],
    parameters: &Parameters,
    options: &Options,
) -> Vec<Diagnostic> {
    if let Err(issues) = admit_parameters(parameters, options)
        .and_then(|()| admit_parameter_values(declared, parameters, options))
    {
        return issues.0;
    }
    if parameters.is_empty() {
        return Vec::new();
    }
    let names: std::collections::BTreeSet<_> = declared.iter().map(|p| p.text.as_str()).collect();
    parameters
        .keys()
        .filter(|name| !names.contains(name.as_str()))
        .map(|name| {
            Diagnostic::new(
                Code::ParameterUnknown,
                Span::default(),
                format!(
                    "a value was given for {}, which is not a parameter",
                    quoted(name)
                ),
            )
        })
        .collect()
}

/// Rules about the file as a whole: unique names, and parameter values.
pub(crate) fn file_rules(
    file: &File,
    parameters: &Parameters,
    options: &Options,
) -> Vec<Diagnostic> {
    let mut supplied = parameter_issues(&file.parameters, parameters, options);
    // Input-budget refusals precede semantic diagnostics. Unknown names are
    // already bounded and retain their place after duplicate-name reports.
    if supplied.iter().any(|d| d.code != Code::ParameterUnknown) {
        return supplied;
    }
    let mut found = Vec::new();
    for (what, names) in [
        (
            "pattern",
            file.patterns.iter().map(|p| &p.name).collect::<Vec<_>>(),
        ),
        ("parameter", file.parameters.iter().collect()),
    ] {
        let mut seen = std::collections::BTreeSet::new();
        for name in names {
            if !seen.insert(&name.text) {
                found.push(Diagnostic::new(
                    Code::DuplicateName,
                    name.span,
                    format!("two {what}s are named {}", quoted(&name.text)),
                ));
            }
        }
    }
    found.append(&mut supplied);
    found
}

/// Parse, check and compile the pattern called `name` (or the only one). An
/// import is an error; see [`compile_with`].
///
/// # Errors
///
/// Every diagnostic of SAFEX20 and SAFEX23 that applies.
pub fn compile(
    source: &str,
    name: Option<&str>,
    parameters: &Parameters,
    options: &Options,
) -> Result<CompiledPattern, Diagnostics> {
    compile_with(source, name, parameters, options, &Modules::none())
}

/// Choose a pattern of the root file.
fn choose<'a>(file: &'a File, name: Option<&str>) -> Result<&'a PatternDecl, Diagnostics> {
    let pattern = match name {
        Some(n) => file.patterns.iter().find(|p| p.name.text == n),
        None if file.patterns.len() == 1 => file.patterns.first(),
        None => None,
    };
    pattern.ok_or_else(|| {
        let what = match name {
            Some(n) => format!("no pattern is named {}", quoted(n)),
            None => format!(
                "the file declares {} patterns; say which one",
                file.patterns.len()
            ),
        };
        Diagnostic::new(Code::UnknownName, Span::default(), what).into()
    })
}

fn finish(
    library: &Library,
    pattern: &PatternDecl,
    parameters: &Parameters,
    options: &Options,
) -> Result<CompiledPattern, Diagnostics> {
    let linked = library.link(pattern)?;
    match compile_pattern(
        &linked.pattern,
        &library.root().parameters,
        parameters,
        options,
    ) {
        Ok(mut compiled) => {
            compiled.warnings = linked.localize(library, compiled.warnings);
            Ok(compiled)
        }
        Err(e) => Err(Diagnostics(linked.localize(library, e.0))),
    }
}

/// [`compile`], with modules to import from (SAFEX23).
///
/// # Errors
///
/// Every diagnostic of SAFEX20 and SAFEX23 that applies.
pub fn compile_with(
    source: &str,
    name: Option<&str>,
    parameters: &Parameters,
    options: &Options,
    modules: &Modules<'_>,
) -> Result<CompiledPattern, Diagnostics> {
    admit_parameters(parameters, options)?;
    let library = Library::load(source, modules, options)?;
    let found = file_rules(library.root(), parameters, options);
    if !found.is_empty() {
        return Err(Diagnostics(found));
    }
    finish(&library, choose(library.root(), name)?, parameters, options)
}

/// Run every check on one snippet as if it were a `whole text` pattern
/// (SAFEX23 §5). A lint for library authors: it never replaces checking the
/// pattern that uses the snippet.
///
/// # Errors
///
/// As [`compile_with`].
pub fn check_snippet(
    source: &str,
    snippet: &str,
    parameters: &Parameters,
    options: &Options,
    modules: &Modules<'_>,
) -> Result<CompiledPattern, Diagnostics> {
    admit_parameters(parameters, options)?;
    let library = Library::load(source, modules, options)?;
    let issues = file_rules(library.root(), parameters, options);
    if !issues.is_empty() {
        return Err(Diagnostics(issues));
    }
    let Some(decl) = library
        .root()
        .snippets
        .iter()
        .find(|s| s.name.text == snippet)
    else {
        return Err(Diagnostic::new(
            Code::UnknownName,
            Span::default(),
            format!("no snippet is named {}", quoted(snippet)),
        )
        .into());
    };
    let alone = PatternDecl {
        name: decl.name.clone(),
        scope: Some(Scope::WholeText),
        // The body itself, so its captures are the lint's captures and a
        // split that changes them is an error here as it would be in use.
        steps: decl.steps.clone(),
    };
    if !decl.formals.is_empty() {
        return Err(Diagnostic::new(
            Code::SnippetArguments,
            decl.name.span,
            "a snippet with arguments is checked where it is used",
        )
        .into());
    }
    finish(&library, &alone, parameters, options)
}

/// The IR one pattern lowers to, after every language rule. It is **not**
/// checked by the VM: use it to compare or interchange, never to run.
///
/// # Errors
///
/// As [`compile_with`], without the VM's diagnostics.
pub fn lower_ir(
    source: &str,
    name: Option<&str>,
    parameters: &Parameters,
    options: &Options,
    modules: &Modules<'_>,
) -> Result<safex_vm::ir::Pattern, Diagnostics> {
    admit_parameters(parameters, options)?;
    let library = Library::load(source, modules, options)?;
    let issues = file_rules(library.root(), parameters, options);
    if !issues.is_empty() {
        return Err(Diagnostics(issues));
    }
    let linked = library.link(choose(library.root(), name)?)?;
    let found = check::check(
        &linked.pattern,
        &library.root().parameters,
        options.max_same_text_length,
    );
    if found.iter().any(|d| d.code.severity() == Severity::Error) {
        return Err(Diagnostics(linked.localize(&library, found)));
    }
    let mut pattern = linked.pattern.clone();
    strip_hidden(&mut pattern.steps);
    let Some(scope) = pattern.scope else {
        return Err(Diagnostics(found));
    };
    Lowerer::new(budget(options), parameters, false)
        .pattern(scope, &pattern.steps, pattern.name.span)
        .map(|l| l.pattern)
        .map_err(|d| Diagnostics(linked.localize(&library, vec![d])))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list check has a budget of its own, spent first on looking for
    /// hand-written lists. Asked directly, so that no other check runs out
    /// before it: however small the budget, a list that splits two ways is
    /// never passed.
    #[test]
    fn a_hand_written_list_is_never_passed_for_want_of_budget() {
        let source = "pattern p:\n    whole text\n    \
            (\"k\", optional \",k\"), any number of (\",\", (\"k\", optional \",k\"))\n";
        let pattern = crate::front::parse(source, &SourceLimits::default())
            .expect("parses")
            .patterns
            .remove(0);
        let parameters = Parameters::new();
        let mut options = Options::default();
        let lowered = Lowerer::new(budget(&options), &parameters, false)
            .pattern(Scope::WholeText, &pattern.steps, pattern.name.span)
            .expect("lowers");
        let judged = (1..100_000).any(|steps| {
            options.vm.max_ambiguity_check_steps = steps;
            let found = split_lists(Scope::WholeText, &pattern, &lowered, &parameters, &options)
                .expect("passed a list that splits two ways");
            assert!(
                matches!(
                    found.code,
                    Code::AmbiguityCheckLimit | Code::AmbiguousSeparator
                ),
                "{found:?}"
            );
            found.code == Code::AmbiguousSeparator
        });
        assert!(judged);
    }
}
