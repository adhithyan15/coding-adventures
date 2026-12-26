//! # `explain` for a foreign regex (SAFEX20 §8)
//!
//! Nothing here runs the regex on its own engine, or any host engine. The
//! report is built from the parsed structure and from SafeX programs built
//! from that structure:
//!
//! 1. what was refused, and why;
//! 2. whether a **backtracking** engine could blow up on it
//!    ([`crate::backtracking`]);
//! 3. whether its parts overlap: the SAFEX20 §7 ambiguity check, run over the
//!    same structure as SafeX would run it;
//! 4. a text on which SafeX's leftmost-longest rule finds a different match,
//!    if one of the generated inputs shows it;
//! 5. a SafeX source rendering, where there is one.
//!
//! For the Rust dialect the backtracking verdict is about the pattern moved to
//! another engine, so item 2 reads `\w`, `\d`, `\s`, `\v` and POSIX classes
//! as **the union of what Rust, PCRE2 (with and without UCP) and Perl** take
//! them to mean (see `crate::readings`). That can only add warnings. Matching,
//! and every other item, use the dialect's exact sets.
//!
//! **No verdict of safety** is ever given for the regex on its own engine.

use crate::ast::{Assertion, Ast, Kind};
use crate::backtracking::{self, Exposure};
use crate::diag::{Code, Rejection};
use crate::lower::{self, Translation};
use crate::options::{ApiMode, CaptureMode, Dialect, Options};
use crate::{parser, source};
use safex_vm::generate::{GenerationLimits, Generator, Rng};
use safex_vm::ir::{AmbiguityPolicy, MatchPolicy, NodeKind};
use safex_vm::{CheckedPattern, DiagnosticId, Limits, Pattern};
use std::fmt;
use std::ops::Range;

/// Findings beyond this are dropped (and said to be). Refusals never are.
const MAX_FINDINGS: usize = 64;
/// Larger patterns are not searched for a policy difference.
const MAX_WITNESS_NODES: usize = 512;

/// What kind of thing was noticed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingKind {
    /// `SFX-RX-EXPONENTIAL`.
    Exponential,
    /// `SFX-RX-POLYNOMIAL`.
    Polynomial,
    /// `SFX-RX-RESCAN`.
    Rescan,
    /// `SFX-RX-OVERLAP`: the SafeX ambiguity check found two readings.
    Overlap,
    /// `SFX-RX-UNANCHORED`: a search that validates nothing outside the match.
    Unanchored,
    /// `SFX-RX-PARTIAL-ANCHOR`: an anchor that binds only one branch.
    PartialAnchor,
    /// `SFX-RX-POSSIBLE`: a blow-up that shows only in a modelled count.
    Possible,
    /// `SFX-RX-UNICODE-VERSION`: the classes are those of Unicode 16.0.
    UnicodeVersion,
    /// `SFX-RX-SHORTHAND`: `\d`, `\w`, `\s`, `\b` differ by dialect.
    Shorthand,
    /// `SFX-RX-END-ANCHOR`: `$` differs by dialect.
    EndAnchor,
    /// `SFX-RX-POLICY`: leftmost-longest finds something else.
    Policy,
}

impl FindingKind {
    /// The stable string form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exponential => "SFX-RX-EXPONENTIAL",
            Self::Polynomial => "SFX-RX-POLYNOMIAL",
            Self::Rescan => "SFX-RX-RESCAN",
            Self::Overlap => "SFX-RX-OVERLAP",
            Self::Unanchored => "SFX-RX-UNANCHORED",
            Self::PartialAnchor => "SFX-RX-PARTIAL-ANCHOR",
            Self::Possible => "SFX-RX-POSSIBLE",
            Self::UnicodeVersion => "SFX-RX-UNICODE-VERSION",
            Self::Shorthand => "SFX-RX-SHORTHAND",
            Self::EndAnchor => "SFX-RX-END-ANCHOR",
            Self::Policy => "SFX-RX-POLICY",
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Exponential => {
                "two ways to repeat the same text: a backtracking engine can take exponential \
                 time on a failing input"
            }
            Self::Polynomial => {
                "repetitions in a row can share text: a backtracking engine can take \
                 polynomial time on a failing input"
            }
            Self::Rescan => {
                "an unanchored search retries this repetition from every start: a \
                 backtracking engine can take quadratic time"
            }
            Self::Overlap => {
                "one text can be read two ways, so which part matched what depends on the \
                 engine's preference"
            }
            Self::Unanchored => {
                "matches anywhere in the text: used to validate input, it accepts text with \
                 anything around a match"
            }
            Self::PartialAnchor => "an anchor binds one branch only, not the whole alternation",
            Self::Possible => {
                "the counts are too large or too costly to analyse, and with loops in their \
                 place the pattern blows up; the regex itself may or may not"
            }
            Self::UnicodeVersion => {
                "Unicode classes and case folding here are those of Unicode 16.0; \
                 the host engine may use another version"
            }
            Self::Shorthand => "\\d, \\w, \\s and \\b mean different sets in different dialects",
            Self::EndAnchor => "in some dialects $ also matches before a final line break",
            Self::Policy => "leftmost-longest (SafeX) finds a different match on the shown text",
        }
    }
}

/// One thing noticed about the pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// What.
    pub kind: FindingKind,
    /// Bytes of the pattern.
    pub span: Range<usize>,
    /// One fixed sentence.
    pub message: &'static str,
}

/// What the SafeX ambiguity check says about the regex's structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlap {
    /// Every text has one reading.
    NoneFound,
    /// A shortest text with two readings, and the two steps that part.
    /// The text comes from the pattern's characters: escape it when showing it.
    Ambiguous {
        /// The witness.
        witness: String,
        /// Bytes of the pattern, one step per reading.
        steps: [Range<usize>; 2],
    },
    /// The check ran out of budget. Not the same as "no overlap".
    NotAnalysed,
    /// The pattern was not translated, so there was nothing to check.
    NotChecked,
}

/// A text on which the two match policies disagree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyDifference {
    /// The text; escape it when showing it.
    pub text: String,
    /// What the regex finds.
    pub leftmost_first: Option<Range<usize>>,
    /// What SafeX source would find.
    pub leftmost_longest: Option<Range<usize>>,
}

/// The report on one foreign regex.
#[derive(Clone, Debug)]
pub struct Explanation {
    /// The dialect the pattern was read as.
    pub dialect: Dialect,
    /// The host call the backtracking verdict is about.
    pub api: ApiMode,
    /// `None` if the front end compiles the pattern.
    pub rejection: Option<Rejection>,
    /// What a backtracking engine could suffer.
    pub backtracking: Exposure,
    /// What the SafeX ambiguity check found.
    pub overlap: Overlap,
    /// Where leftmost-longest differs. `None` means none was **found**.
    pub policy_difference: Option<PolicyDifference>,
    /// `P`, the engine program's weighted size; a search over `n` characters
    /// takes a modelled `P x (n + 1)` steps.
    pub weighted_size: Option<u64>,
    /// SafeX source for the same structure, if there is one.
    pub safex_source: Option<String>,
    /// Everything noticed, at most 64.
    pub findings: Vec<Finding>,
    /// Findings were dropped.
    pub findings_truncated: bool,
}

impl Explanation {
    fn find(&mut self, kind: FindingKind, span: Range<usize>) {
        if self.findings.len() >= MAX_FINDINGS {
            self.findings_truncated = true;
            return;
        }
        self.findings.push(Finding {
            kind,
            span,
            message: kind.message(),
        });
    }
}

impl fmt::Display for Explanation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.rejection {
            None => writeln!(
                f,
                "accepted: runs on the SafeX engine, which does not backtrack (leftmost-first)"
            )?,
            Some(rejection) => writeln!(f, "refused:\n{rejection}")?,
        }
        if let Some(p) = self.weighted_size {
            writeln!(
                f,
                "cost: modelled at most {p} x (length + 1) steps per search"
            )?;
        }
        match &self.backtracking {
            Exposure::NoneFound => writeln!(
                f,
                "backtracking engines: no blow-up found in the structure (not a safety verdict)"
            )?,
            Exposure::NotAnalysed => writeln!(f, "backtracking engines: not analysed")?,
            Exposure::Exponential { .. } => {
                writeln!(f, "backtracking engines: exponential time possible")?;
            }
            Exposure::Polynomial {
                degree, at_least, ..
            } => {
                let how = if *at_least { "at least" } else { "about" };
                writeln!(f, "backtracking engines: time {how} n^{degree} possible")?;
            }
            Exposure::Rescan { .. } => {
                writeln!(f, "backtracking engines: quadratic time possible")?;
            }
            Exposure::Possible { .. } => writeln!(
                f,
                "backtracking engines: a blow-up is possible; it depends on large counts \
                 that were only modelled"
            )?,
        }
        if self.dialect == Dialect::RustRegex {
            writeln!(
                f,
                "  Rust's own `regex` crate is linear: this is about the pattern moved to a \
                 backtracking engine such as PCRE2 or Perl, with each class as wide as any of \
                 them reads it"
            )?;
        }
        if self.api == ApiMode::Search {
            writeln!(
                f,
                "  this is the verdict of one search, not of repeating it over a text \
                 (find_all, matchAll, the g flag), which can be quadratic even so"
            )?;
        }
        match &self.overlap {
            Overlap::NoneFound => writeln!(f, "overlap: none; every text has one reading")?,
            Overlap::Ambiguous { witness, .. } => writeln!(
                f,
                "overlap: the text \"{}\" can be read two ways",
                witness.escape_default()
            )?,
            Overlap::NotAnalysed => writeln!(f, "overlap: not analysed")?,
            Overlap::NotChecked => writeln!(f, "overlap: not checked")?,
        }
        if let Some(d) = &self.policy_difference {
            writeln!(
                f,
                "on \"{}\": the regex matches {:?}, leftmost-longest matches {:?}",
                d.text.escape_default(),
                d.leftmost_first,
                d.leftmost_longest
            )?;
        }
        for finding in &self.findings {
            writeln!(
                f,
                "{} at {}..{}: {}",
                finding.kind.as_str(),
                finding.span.start,
                finding.span.end,
                finding.message
            )?;
        }
        if self.findings_truncated {
            writeln!(f, "(more findings were dropped)")?;
        }
        if let Some(source) = &self.safex_source {
            write!(f, "as SafeX source:\n{source}")?;
        }
        Ok(())
    }
}

/// The check's budgets are kept small: `explain` is a report, not a build.
fn check_limits(limits: Limits) -> Limits {
    Limits {
        max_ambiguity_check_steps: limits.max_ambiguity_check_steps.min(500_000),
        max_ambiguity_check_bytes: limits.max_ambiguity_check_bytes.min(8 << 20),
        max_vm_workspace_bytes: limits.max_vm_workspace_bytes.min(8 << 20),
        max_match_steps: limits.max_match_steps.min(1_000_000),
        ..limits
    }
}

/// The same tree as SafeX would read it: leftmost-longest.
fn longest(translation: &Translation, ambiguity: AmbiguityPolicy) -> Pattern {
    let mut pattern = translation.pattern.clone();
    pattern.policies.match_policy = MatchPolicy::LeftmostLongest;
    pattern.policies.ambiguity = ambiguity;
    pattern
}

fn overlap(translation: &Translation, limits: Limits) -> Overlap {
    let pattern = longest(translation, AmbiguityPolicy::Reject);
    match CheckedPattern::compile(&pattern, check_limits(limits)) {
        Ok(_) => Overlap::NoneFound,
        Err(e) => match e.ambiguity {
            Some(found) => Overlap::Ambiguous {
                steps: [0, 1].map(|i| found.steps[i].span.start..found.steps[i].span.end),
                witness: found.witness,
            },
            None if e.id == DiagnosticId::AmbiguityCheckLimit => Overlap::NotAnalysed,
            None => Overlap::NotChecked,
        },
    }
}

/// A fixed sequence: the report does not depend on ambient randomness.
struct Fixed(u64);

impl Rng for Fixed {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(0x5851_F42D_4C95_7F2D)
            .wrapping_add(0x1405_7B7E_F767_814F);
        (self.0 >> 33) % n.max(1)
    }
}

/// Generate matching texts, join pairs of them, and see whether the two
/// policies find different matches.
fn policy_difference(translation: &Translation, limits: Limits) -> Option<PolicyDifference> {
    if translation.pattern.nodes.len() > MAX_WITNESS_NODES {
        return None;
    }
    // Spans only: without captures, leftmost-longest may run under `report`.
    let mut plain = translation.pattern.clone();
    for node in &mut plain.nodes {
        if let NodeKind::Capture { child, .. } = node.kind {
            node.kind = NodeKind::Seq(vec![child]);
        }
    }
    let plain = Translation {
        pattern: plain,
        ..translation.clone()
    };
    let limits = check_limits(limits);
    let budget = GenerationLimits {
        max_candidates: 200,
        max_results: 16,
        max_text_bytes: 64,
        max_work: 200_000,
        max_vm_steps: 2_000_000,
        max_states: 1_000,
        max_state_bytes: 1 << 20,
        max_length: 64,
        random_examples: 8,
    };
    let generator = Generator::new(&plain.pattern, limits, budget).ok()?;
    let longest =
        CheckedPattern::compile(&longest(&plain, AmbiguityPolicy::Report), limits).ok()?;
    let examples = generator.examples(&mut Fixed(0x5AFE)).ok()?;
    let texts: Vec<&str> = examples.examples.iter().map(|e| e.text.as_str()).collect();
    let joined = texts
        .iter()
        .flat_map(|a| texts.iter().map(move |b| format!("{a}{b}")));
    for text in texts.iter().map(|&t| t.to_owned()).chain(joined).take(300) {
        let first = generator.checked().find(&text).ok()?.map(|m| m.span);
        let other = longest.find(&text).ok()?.map(|m| m.span);
        if first != other {
            return Some(PolicyDifference {
                text,
                leftmost_first: first,
                leftmost_longest: other,
            });
        }
    }
    None
}

fn starts(ast: &Ast, mut node: usize, at_start: bool) -> bool {
    loop {
        match &ast.nodes[node].kind {
            Kind::Assert(Assertion::TextStart) => return at_start,
            Kind::Assert(Assertion::TextEnd) => return !at_start,
            Kind::Concat(items) => {
                let item = if at_start {
                    items.first()
                } else {
                    items.last()
                };
                match item {
                    Some(&item) => node = item,
                    None => return false,
                }
            }
            Kind::Capture { child, .. } => node = *child,
            _ => return false,
        }
    }
}

fn anchors(ast: &Ast, explanation: &mut Explanation) {
    let span = ast.nodes[ast.root].span.clone();
    if let Kind::Alt(branches) = &ast.nodes[ast.root].kind {
        for at_start in [true, false] {
            let held = branches
                .iter()
                .filter(|&&b| starts(ast, b, at_start))
                .count();
            if held > 0 && held < branches.len() {
                return explanation.find(FindingKind::PartialAnchor, span);
            }
        }
    }
    if !starts(ast, ast.root, true) || !starts(ast, ast.root, false) {
        let all_anchored = matches!(&ast.nodes[ast.root].kind, Kind::Alt(b)
            if b.iter().all(|&b| starts(ast, b, true) && starts(ast, b, false)));
        if !all_anchored {
            explanation.find(FindingKind::Unanchored, span);
        }
    }
}

/// Refused bodies looked into, at most.
const MAX_REFUSED: usize = 8;

/// The backtracking verdict. With `exact` false, something of the regex is
/// not in the tree: a flag still counts, silence does not. The bodies of
/// refused groups are then looked at on their own.
fn exposure(ast: &Ast, search: bool, ecmascript: bool, exact: bool) -> Exposure {
    let found = backtracking::analyse(ast, ast.root, search, ecmascript);
    // A class left narrower than some engine reads it: silence is no answer.
    let exact = exact && !ast.widening_incomplete;
    if exact
        || matches!(
            found,
            Exposure::Exponential { .. } | Exposure::Polynomial { .. }
        )
    {
        return found;
    }
    let inside = ast
        .refused
        .iter()
        .take(MAX_REFUSED)
        .map(|&body| backtracking::analyse(ast, body, false, ecmascript))
        .find(|e| {
            matches!(
                e,
                Exposure::Exponential { .. }
                    | Exposure::Polynomial { .. }
                    | Exposure::Possible { .. }
            )
        });
    match (inside, found) {
        (Some(inside), _) => inside,
        (None, Exposure::NoneFound) => Exposure::NotAnalysed,
        (None, found) => found,
    }
}

/// Report on a foreign regex without running it.
pub fn explain(pattern: &str, options: &Options<'_>) -> Explanation {
    let mut explanation = Explanation {
        dialect: options.dialect,
        api: options.api,
        rejection: None,
        backtracking: Exposure::NotAnalysed,
        overlap: Overlap::NotChecked,
        policy_difference: None,
        weighted_size: None,
        safex_source: None,
        findings: Vec::new(),
        findings_truncated: false,
    };
    let mut parsed = parser::parse(pattern, options);
    let mut translated = None;
    // Only these refusals leave every part of the regex where it was.
    let exact = parsed.diagnostics.iter().all(|d| {
        matches!(
            d.code,
            Code::CaptureInRepetition | Code::EmptyIteration | Code::Lazy
        )
    });
    if parsed.complete && parsed.diagnostics.is_empty() {
        if lower::ranges_needed(&parsed.ast) > options.limits.max_class_ranges {
            explanation.rejection = Some(Rejection::one(Code::ParseLimit, 0..pattern.len()));
        } else {
            let translation = lower::lower(&parsed.ast, options.api.extent());
            match CheckedPattern::compile(&translation.pattern, options.limits) {
                Ok(checked) => explanation.weighted_size = Some(checked.weighted_size()),
                Err(e) => {
                    let span = e.span.map_or(0..pattern.len(), |s| s.start..s.end);
                    explanation.rejection = Some(Rejection::one(Code::Core(e.id), span));
                }
            }
            translated = Some(translation);
        }
    } else {
        let only_captures = parsed.complete
            && parsed
                .diagnostics
                .iter()
                .all(|d| d.code == Code::CaptureInRepetition);
        explanation.rejection = Some(Rejection {
            diagnostics: std::mem::take(&mut parsed.diagnostics),
        });
        // The structure is still whole if only captures were in the way.
        if only_captures {
            parsed = parser::parse(pattern, &options.captures(CaptureMode::Discard));
            if parsed.diagnostics.is_empty()
                && lower::ranges_needed(&parsed.ast) <= options.limits.max_class_ranges
            {
                translated = Some(lower::lower(&parsed.ast, options.api.extent()));
            }
        }
    }
    // A syntax error leaves no structure worth judging; other refusals leave
    // the parts around the refused construct.
    let whole = parsed.complete
        && !explanation
            .rejection
            .iter()
            .flat_map(|r| &r.diagnostics)
            .any(|d| d.code == Code::Syntax);
    if whole {
        let ast = &parsed.ast;
        let search = options.api == ApiMode::Search;
        let ecmascript = options.dialect == Dialect::EcmaScript;
        explanation.backtracking = exposure(ast, search, ecmascript, exact);
        match explanation.backtracking.clone() {
            Exposure::Exponential { span } => explanation.find(FindingKind::Exponential, span),
            Exposure::Polynomial { span, .. } => explanation.find(FindingKind::Polynomial, span),
            Exposure::Rescan { span } => explanation.find(FindingKind::Rescan, span),
            Exposure::Possible { span } => explanation.find(FindingKind::Possible, span),
            Exposure::NoneFound | Exposure::NotAnalysed => {}
        }
        if options.api == ApiMode::Search {
            anchors(ast, &mut explanation);
        }
    }
    if let Some(span) = parsed.unicode.clone() {
        explanation.find(FindingKind::UnicodeVersion, span);
    }
    if let Some(span) = parsed.shorthand.clone() {
        explanation.find(FindingKind::Shorthand, span);
    }
    if let Some(span) = parsed.dollar.clone() {
        explanation.find(FindingKind::EndAnchor, span);
    }
    if let Some(translation) = translated {
        explanation.overlap = overlap(&translation, options.limits);
        if let Overlap::Ambiguous { steps, .. } = &explanation.overlap {
            let span = steps[0].start.min(steps[1].start)..steps[0].end.max(steps[1].end);
            explanation.find(FindingKind::Overlap, span);
        }
        if options.api != ApiMode::FullMatch {
            explanation.policy_difference = policy_difference(&translation, options.limits);
            if explanation.policy_difference.is_some() {
                explanation.find(FindingKind::Policy, 0..pattern.len());
            }
        }
        if explanation.overlap == Overlap::NoneFound && explanation.rejection.is_none() {
            explanation.safex_source = source::render(&parsed.ast, options.api);
        }
    }
    explanation
}
