//! # Diagnostics
//!
//! A refusal is a list of [`Diagnostic`]s, each with a stable [`Code`], the
//! byte range of the pattern it is about, one fixed sentence saying what was
//! refused and why, and often a second saying what to write instead.
//!
//! **Nothing here ever echoes the pattern.** A foreign regex is untrusted
//! input, and a diagnostic is often logged, so both sentences are constants.
//! A caller that wants to underline the text has the span.

use safex_vm::DiagnosticId;
use std::fmt;
use std::ops::Range;

/// The stable identity of a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Code {
    /// `SFX-DIA-001`: not on the allowlist.
    NotAllowed,
    /// `SFX-DIA-002`: ECMAScript without the `u` flag.
    UnicodeFlagRequired,
    /// `SFX-DIA-003`: the pattern is malformed.
    Syntax,
    /// `SFX-DIA-004`: a backreference.
    Backreference,
    /// `SFX-DIA-005`: lookahead.
    Lookahead,
    /// `SFX-DIA-006`: lookbehind.
    Lookbehind,
    /// `SFX-DIA-007`: an atomic group.
    AtomicGroup,
    /// `SFX-DIA-008`: a possessive quantifier.
    Possessive,
    /// `SFX-DIA-009`: an unsupported or stateful flag.
    Flag,
    /// `SFX-DIA-010`: recursion or a subroutine call.
    Recursion,
    /// `SFX-DIA-011`: a conditional.
    Conditional,
    /// `SFX-DIA-012`: a lazy quantifier.
    Lazy,
    /// `SFX-DIA-013`: a capture inside a repetition.
    CaptureInRepetition,
    /// `SFX-DIA-014`: an ECMAScript repetition over a possibly empty item.
    EmptyIteration,
    /// `SFX-DIA-015`: a word boundary form with no exact equivalent.
    WordBoundaryKind,
    /// `SFX-DIA-016`: case-insensitive matching beyond the supported folding.
    CaseFolding,
    /// `SFX-DIA-017`: a class set operation or nested class.
    ClassOperation,
    /// `SFX-DIA-018`: a Unicode property that is not on the allowlist.
    UnicodeProperty,
    /// `SFX-DIA-019`: a quantifier applied to a quantifier.
    StackedQuantifier,
    /// `SFX-DIA-020`: a quantified assertion.
    RepeatedAssertion,
    /// `SFX-DIA-021`: a match that need not be whole Unicode scalars.
    NotScalar,
    /// `SFX-DIA-022`: a class that matches nothing.
    EmptyClass,
    /// `SFX-DIA-023`: a control verb or callout.
    ControlVerb,
    /// `SFX-DIA-024`: the pattern bytes are not UTF-8.
    InvalidUtf8,
    /// `SFX-LIM-001`: the pattern is too long.
    SourceLimit,
    /// `SFX-LIM-002`: too deep, or too many nodes, groups or class ranges.
    ParseLimit,
    /// `SFX-LIM-003`: a repetition count is too large.
    RepeatLimit,
    /// A diagnostic of the core, under the core's own identifier.
    Core(DiagnosticId),
}

impl Code {
    /// Every code of this crate's own (all but [`Code::Core`]).
    pub const ALL: [Code; 27] = [
        Code::NotAllowed,
        Code::UnicodeFlagRequired,
        Code::Syntax,
        Code::Backreference,
        Code::Lookahead,
        Code::Lookbehind,
        Code::AtomicGroup,
        Code::Possessive,
        Code::Flag,
        Code::Recursion,
        Code::Conditional,
        Code::Lazy,
        Code::CaptureInRepetition,
        Code::EmptyIteration,
        Code::WordBoundaryKind,
        Code::CaseFolding,
        Code::ClassOperation,
        Code::UnicodeProperty,
        Code::StackedQuantifier,
        Code::RepeatedAssertion,
        Code::NotScalar,
        Code::EmptyClass,
        Code::ControlVerb,
        Code::InvalidUtf8,
        Code::SourceLimit,
        Code::ParseLimit,
        Code::RepeatLimit,
    ];

    /// The stable string form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Code::NotAllowed => "SFX-DIA-001",
            Code::UnicodeFlagRequired => "SFX-DIA-002",
            Code::Syntax => "SFX-DIA-003",
            Code::Backreference => "SFX-DIA-004",
            Code::Lookahead => "SFX-DIA-005",
            Code::Lookbehind => "SFX-DIA-006",
            Code::AtomicGroup => "SFX-DIA-007",
            Code::Possessive => "SFX-DIA-008",
            Code::Flag => "SFX-DIA-009",
            Code::Recursion => "SFX-DIA-010",
            Code::Conditional => "SFX-DIA-011",
            Code::Lazy => "SFX-DIA-012",
            Code::CaptureInRepetition => "SFX-DIA-013",
            Code::EmptyIteration => "SFX-DIA-014",
            Code::WordBoundaryKind => "SFX-DIA-015",
            Code::CaseFolding => "SFX-DIA-016",
            Code::ClassOperation => "SFX-DIA-017",
            Code::UnicodeProperty => "SFX-DIA-018",
            Code::StackedQuantifier => "SFX-DIA-019",
            Code::RepeatedAssertion => "SFX-DIA-020",
            Code::NotScalar => "SFX-DIA-021",
            Code::EmptyClass => "SFX-DIA-022",
            Code::ControlVerb => "SFX-DIA-023",
            Code::InvalidUtf8 => "SFX-DIA-024",
            Code::SourceLimit => "SFX-LIM-001",
            Code::ParseLimit => "SFX-LIM-002",
            Code::RepeatLimit => "SFX-LIM-003",
            Code::Core(id) => id.as_str(),
        }
    }

    /// What was refused, and why.
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Code::NotAllowed => "this construct is not on the dialect's allowlist",
            Code::UnicodeFlagRequired => {
                "without the u flag a JavaScript regex matches UTF-16 code units, which the \
                 scalar engine cannot represent"
            }
            Code::Syntax => "the pattern is malformed here",
            Code::Backreference => "a backreference cannot be matched in linear time in general",
            Code::Lookahead => "lookahead is not on the allowlist",
            Code::Lookbehind => "lookbehind is not on the allowlist",
            Code::AtomicGroup => {
                "an atomic group changes the meaning of a backtracking search, which this \
                 engine does not do"
            }
            Code::Possessive => {
                "a possessive quantifier changes the meaning of a backtracking search, which \
                 this engine does not do"
            }
            Code::Flag => "this flag is not supported",
            Code::Recursion => "recursion describes a grammar, not a pattern",
            Code::Conditional => "conditional groups are not supported",
            Code::Lazy => "the engine has no lazy repetition, and greedy would match other text",
            Code::CaptureInRepetition => {
                "a capture inside a repetition keeps only one of the rounds, which the engine \
                 does not record"
            }
            Code::EmptyIteration => {
                "JavaScript discards a round of a repetition that matches nothing and \
                 backtracks, which the engine does not reproduce"
            }
            Code::WordBoundaryKind => "this word boundary form has no exact equivalent",
            Code::CaseFolding => {
                "case-insensitive matching is supported for ASCII letters only, not for this \
                 character or property"
            }
            Code::ClassOperation => "nested classes and class set operations are not supported",
            Code::UnicodeProperty => "this Unicode property is not on the allowlist",
            Code::StackedQuantifier => {
                "a quantifier on a quantifier means different things in different dialects"
            }
            Code::RepeatedAssertion => "a position cannot be repeated",
            Code::NotScalar => {
                "this could match part of a character, or a surrogate, which no Unicode string \
                 holds"
            }
            Code::EmptyClass => "this class matches no character",
            Code::ControlVerb => "control verbs and callouts are not supported",
            Code::InvalidUtf8 => "the pattern is not valid UTF-8 here",
            Code::SourceLimit => "the pattern is longer than the source limit",
            Code::ParseLimit => "the pattern is too deep or too large to translate",
            Code::RepeatLimit => "the repetition count is above the limit",
            Code::Core(_) => "the engine refused the translated pattern",
        }
    }

    /// What to write instead, where there is something to say.
    pub(crate) const fn help(self) -> Option<&'static str> {
        match self {
            Code::UnicodeFlagRequired => Some("add the u flag"),
            Code::Backreference => Some(
                "in SafeX source, capture the text and write `the same text as NAME`, or \
                 `the same NAME` for a choice from a fixed list",
            ),
            Code::Lookahead => Some(
                "in SafeX source, write `before X` or `not before X` for a bounded test, \
                 `all of:` for stacked conditions, or `X, except Y`",
            ),
            Code::Lookbehind => {
                Some("in SafeX source, write `after X` or `not after X` with a bounded X")
            }
            Code::AtomicGroup | Code::Possessive => Some(
                "drop it: the engine never backtracks, so no protection against \
                 backtracking is needed",
            ),
            Code::Recursion => Some(
                "in SafeX source, write `nested OPEN and CLOSE, at most D deep, containing X`, \
                 or use a parser",
            ),
            Code::Conditional => Some(
                "in SafeX source, write `optionally wrapped in OPEN and CLOSE: X`, or two \
                 branches",
            ),
            Code::Lazy => Some(
                "in SafeX source, write `text up to X`; in a regex, write a greedy class \
                 that excludes the delimiter",
            ),
            Code::CaptureInRepetition => Some(
                "use a non-capturing group, ask for captures to be discarded, or match one \
                 item and call find_all",
            ),
            Code::EmptyIteration => Some("make the repeated item always match something"),
            Code::CaseFolding => Some("list the variants in a class"),
            Code::StackedQuantifier => Some("group the inner repetition: (?:x*)+"),
            Code::Flag => Some("remove the flag, or express what it does in the pattern"),
            _ => None,
        }
    }
}

/// One refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Which refusal.
    pub code: Code,
    /// The bytes of the pattern it is about.
    pub span: Range<usize>,
    /// What was refused and why. Never echoes the pattern.
    pub message: &'static str,
    /// What to write instead.
    pub help: Option<&'static str>,
}

impl Diagnostic {
    pub(crate) fn new(code: Code, span: Range<usize>) -> Self {
        Self {
            code,
            span,
            message: code.message(),
            help: code.help(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}..{}: {}",
            self.code.as_str(),
            self.span.start,
            self.span.end,
            self.message
        )?;
        if let Some(help) = self.help {
            write!(f, " ({help})")?;
        }
        Ok(())
    }
}

/// Why a pattern was refused: at least one diagnostic, in source order of
/// discovery. They are never capped; the source limit bounds their number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// Every refusal found.
    pub diagnostics: Vec<Diagnostic>,
}

impl Rejection {
    pub(crate) fn one(code: Code, span: Range<usize>) -> Self {
        Self {
            diagnostics: vec![Diagnostic::new(code, span)],
        }
    }
}

/// Diagnostics a [`Rejection`] prints.
const MAX_PRINTED: usize = 20;

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Every problem is in the list; a hostile pattern has tens of
        // thousands, so only the first few are printed.
        for (i, d) in self.diagnostics.iter().take(MAX_PRINTED).enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            d.fmt(f)?;
        }
        let rest = self.diagnostics.len().saturating_sub(MAX_PRINTED);
        if rest > 0 {
            write!(f, "\n... and {rest} more")?;
        }
        Ok(())
    }
}

impl std::error::Error for Rejection {}
