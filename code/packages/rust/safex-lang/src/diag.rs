//! # Diagnostics
//!
//! Every problem SafeX source can have is a [`Diagnostic`]: a stable code, a
//! severity, a sentence, and the **byte span** in the source it is about.
//!
//! ## Echoing text safely
//!
//! A diagnostic is often printed to a terminal or a log. SAFEX20 §3 requires
//! that every rendering escapes control, bidirectional and invisible
//! characters wherever it echoes source text or a witness. So every piece of
//! untrusted text that enters a message goes through [`escape`] first, and
//! [`Diagnostic::render`] escapes the source excerpt.
//!
//! ```text
//! source:   "a<U+202E>b"           (reads right-to-left in a terminal)
//! rendered: "a\u{202e}b"           (reads as what it is)
//! ```

use crate::lexsafe;
use std::fmt;

/// A half-open byte range in the source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl Span {
    /// The smallest span covering both.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The pattern is refused.
    Error,
    /// The pattern compiles; a reader may still be surprised.
    Warning,
}

/// Stable diagnostic codes. `-W` codes are warnings.
///
/// Keep these declarations literal so the capability analyzer can inspect
/// their attributes and paths without expanding a diagnostic-code macro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Code {
    /// A character no token starts with, an unterminated string, or bytes that
    /// are not UTF-8.
    LexCharacter,
    /// A raw bidirectional control, default-ignorable or format character.
    LexInvisible,
    /// A backslash sequence that is not one of the five escapes.
    LexEscape,
    /// A byte-order mark at the start.
    LexByteOrderMark,
    /// A tab in indentation, or an indentation that matches no outer level.
    LexIndentation,
    /// A control character or a line separator other than LF and CR LF.
    LexControl,
    /// A literal that mixes scripts or holds a look-alike character.
    LexConfusable,
    /// The source does not match the grammar.
    Syntax,
    /// A keyword used as a pattern, parameter or capture name.
    ReservedName,
    /// Two patterns or two parameters with one name.
    DuplicateName,
    /// A pattern or parameter that was never declared.
    UnknownName,
    /// A set operand or range that is not single characters, or an empty set
    /// or literal.
    SetOperand,
    /// Bounds that cannot be met, such as `between 3 and 2`.
    Bound,
    /// A pattern with no scope line.
    ScopeMissing,
    /// Two captures with one name.
    CaptureDuplicate,
    /// A capture inside a repetition.
    CaptureInRepetition,
    /// A `rest of line` capture may hold U+0085, U+2028 or U+2029.
    LineSeparatorInRest,
    /// Neighbouring steps divide the same text two ways.
    AmbiguousSteps,
    /// Two branches of a choice match the same text.
    AmbiguousChoice,
    /// A repeated step splits its own text two ways.
    AmbiguousRepetition,
    /// A separator can also occur inside an item.
    AmbiguousSeparator,
    /// `SFX-AMBIG-001` where every reading gives the same result. (There is
    /// no `002-W`: SAFEX20 §7.2 makes overlapping branches always an error.)
    AmbiguousStepsW,
    /// `SFX-AMBIG-003`, harmless.
    AmbiguousRepetitionW,
    /// `SFX-AMBIG-004`, harmless.
    AmbiguousSeparatorW,
    /// The warning probes ran out of budget: warnings may be missing.
    WarningsNotAnalysed,
    /// A cycle in the snippet-name graph.
    SnippetCycle,
    /// The wrong number of snippet arguments, or one never used.
    SnippetArguments,
    /// Written out, the pattern is over its size budget.
    ExpansionLimit,
    /// A keyword used as a snippet, argument or alias name.
    ReservedSnippetName,
    /// An argument applied to arguments.
    FormalApplied,
    /// An invalid or reserved module name.
    ModuleName,
    /// An import cycle.
    ImportCycle,
    /// Two things named alike.
    NameCollision,
    /// A lock mismatch, an unlisted module or a version mismatch.
    LockMismatch,
    /// Too many modules, or imports too deep.
    ModuleLimit,
    /// The loader gave no module.
    Loader,
    /// A language version this core does not support.
    LanguageVersion,
    /// `the same text as` in a search scope.
    SameTextInSearch,
    /// One stop of `text up to` is a prefix of, or occurs inside, another.
    OverlappingStops,
    /// The compared capture has no bound, or too large a one.
    SameTextUnbounded,
    /// The steps up to a compared capture can match in two ways.
    SameTextPrefixSplit,
    /// An equality refers to a `trimmed` capture.
    SameTextTrimmed,
    /// An equality refers to a capture that is not present on every path.
    SameTextAbsent,
    /// `text up to X` not followed by `X`.
    UpToNotFollowed,
    /// A parameter with no value at instantiation.
    ParameterMissing,
    /// A parameter value longer than `max_parameter_bytes`.
    ParameterTooLong,
    /// A value for a parameter the source does not declare.
    ParameterUnknown,
    /// More externally supplied values than `max_parameters`.
    ParameterCount,
    /// A supplied key longer than `max_parameter_name_bytes`.
    ParameterNameTooLong,
    /// A construct the VM build in this tree cannot run yet.
    NotYetSupported,
    /// An operation the pattern's scope does not allow.
    OperationNotAllowed,
    /// The source is larger than `max_source_bytes`.
    SourceTooLarge,
    /// Too many tokens or too deep a nesting.
    TooComplex,
    /// A repetition bound or window that is too large.
    RepeatLimit,
    /// The expanded pattern would pass a compile budget.
    CompileLimit,
    /// No call could run the program within the workspace budget.
    WorkspaceLimit,
    /// The ambiguity check ran out of budget: not analysed, so refused.
    AmbiguityCheckLimit,
    /// A node where the IR does not allow it (for example a capture in
    /// `after`).
    Placement,
    /// The front end or VM produced something invalid. A bug, never the
    /// user's mistake.
    Internal,
}

impl Code {
    /// Every code, for coverage tests.
    pub const ALL: &'static [Code] = &[
        Code::LexCharacter,
        Code::LexInvisible,
        Code::LexEscape,
        Code::LexByteOrderMark,
        Code::LexIndentation,
        Code::LexControl,
        Code::LexConfusable,
        Code::Syntax,
        Code::ReservedName,
        Code::DuplicateName,
        Code::UnknownName,
        Code::SetOperand,
        Code::Bound,
        Code::ScopeMissing,
        Code::CaptureDuplicate,
        Code::CaptureInRepetition,
        Code::LineSeparatorInRest,
        Code::AmbiguousSteps,
        Code::AmbiguousChoice,
        Code::AmbiguousRepetition,
        Code::AmbiguousSeparator,
        Code::AmbiguousStepsW,
        Code::AmbiguousRepetitionW,
        Code::AmbiguousSeparatorW,
        Code::WarningsNotAnalysed,
        Code::SnippetCycle,
        Code::SnippetArguments,
        Code::ExpansionLimit,
        Code::ReservedSnippetName,
        Code::FormalApplied,
        Code::ModuleName,
        Code::ImportCycle,
        Code::NameCollision,
        Code::LockMismatch,
        Code::ModuleLimit,
        Code::Loader,
        Code::LanguageVersion,
        Code::SameTextInSearch,
        Code::OverlappingStops,
        Code::SameTextUnbounded,
        Code::SameTextPrefixSplit,
        Code::SameTextTrimmed,
        Code::SameTextAbsent,
        Code::UpToNotFollowed,
        Code::ParameterMissing,
        Code::ParameterTooLong,
        Code::ParameterUnknown,
        Code::ParameterCount,
        Code::ParameterNameTooLong,
        Code::NotYetSupported,
        Code::OperationNotAllowed,
        Code::SourceTooLarge,
        Code::TooComplex,
        Code::RepeatLimit,
        Code::CompileLimit,
        Code::WorkspaceLimit,
        Code::AmbiguityCheckLimit,
        Code::Placement,
        Code::Internal,
    ];

    /// The stable string form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Code::LexCharacter => "SFX-LEX-001",
            Code::LexInvisible => "SFX-LEX-002",
            Code::LexEscape => "SFX-LEX-003",
            Code::LexByteOrderMark => "SFX-LEX-004",
            Code::LexIndentation => "SFX-LEX-005",
            Code::LexControl => "SFX-LEX-006",
            Code::LexConfusable => "SFX-LEX-007-W",
            Code::Syntax => "SFX-SYN-001",
            Code::ReservedName => "SFX-NAME-001",
            Code::DuplicateName => "SFX-NAME-002",
            Code::UnknownName => "SFX-NAME-003",
            Code::SetOperand => "SFX-SET-001",
            Code::Bound => "SFX-BOUND-001",
            Code::ScopeMissing => "SFX-SCOPE-001",
            Code::CaptureDuplicate => "SFX-CAP-001",
            Code::CaptureInRepetition => "SFX-CAP-002",
            Code::LineSeparatorInRest => "SFX-CAP-003-W",
            Code::AmbiguousSteps => "SFX-AMBIG-001",
            Code::AmbiguousChoice => "SFX-AMBIG-002",
            Code::AmbiguousRepetition => "SFX-AMBIG-003",
            Code::AmbiguousSeparator => "SFX-AMBIG-004",
            Code::AmbiguousStepsW => "SFX-AMBIG-001-W",
            Code::AmbiguousRepetitionW => "SFX-AMBIG-003-W",
            Code::AmbiguousSeparatorW => "SFX-AMBIG-004-W",
            Code::WarningsNotAnalysed => "SFX-LIM-007-W",
            Code::SnippetCycle => "SFX-COMP-001",
            Code::SnippetArguments => "SFX-COMP-003",
            Code::ExpansionLimit => "SFX-COMP-004",
            Code::ReservedSnippetName => "SFX-COMP-005",
            Code::FormalApplied => "SFX-COMP-006",
            Code::ModuleName => "SFX-MOD-001",
            Code::ImportCycle => "SFX-MOD-002",
            Code::NameCollision => "SFX-MOD-003",
            Code::LockMismatch => "SFX-MOD-004",
            Code::ModuleLimit => "SFX-MOD-005",
            Code::Loader => "SFX-MOD-006",
            Code::LanguageVersion => "SFX-MOD-007",
            Code::SameTextInSearch => "SFX-PRIM-003",
            Code::OverlappingStops => "SFX-PRIM-004",
            Code::SameTextUnbounded => "SFX-PRIM-005",
            Code::SameTextPrefixSplit => "SFX-PRIM-006",
            Code::SameTextTrimmed => "SFX-PRIM-007",
            Code::SameTextAbsent => "SFX-PRIM-008",
            Code::UpToNotFollowed => "SFX-PRIM-009",
            Code::ParameterMissing => "SFX-PARAM-001",
            Code::ParameterTooLong => "SFX-PARAM-002",
            Code::ParameterUnknown => "SFX-PARAM-003",
            Code::ParameterCount => "SFX-PARAM-004",
            Code::ParameterNameTooLong => "SFX-PARAM-005",
            Code::NotYetSupported => "SFX-NYI-001",
            Code::OperationNotAllowed => "SFX-OP-001",
            Code::SourceTooLarge => "SFX-LIM-001",
            Code::TooComplex => "SFX-LIM-002",
            Code::RepeatLimit => "SFX-LIM-003",
            Code::CompileLimit => "SFX-LIM-004",
            Code::WorkspaceLimit => "SFX-LIM-006",
            Code::AmbiguityCheckLimit => "SFX-LIM-007",
            Code::Placement => "SFX-IR-003",
            Code::Internal => "SFX-INT-001",
        }
    }
}

impl Code {
    /// Whether this code is a warning.
    pub fn severity(self) -> Severity {
        if self.as_str().ends_with("-W") {
            Severity::Warning
        } else {
            Severity::Error
        }
    }
}

/// One problem, or one warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// The stable code.
    pub code: Code,
    /// One sentence, already escaped.
    pub message: String,
    /// The source bytes it is about.
    pub span: Span,
    /// A suggested fix, already escaped.
    pub help: Option<String>,
    /// Other places involved, such as the second of two ambiguous steps.
    pub related: Vec<(Span, String)>,
    /// Set for a finding reached through snippets or in a module. When it has
    /// a module, `span` is into that module's source.
    pub origin: Option<Box<Origin>>,
}

/// Where a finding in linked source is (SAFEX23 §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The module, or `None` for the file being compiled.
    pub module: Option<String>,
    /// The pattern, then the captures and snippets that lead here.
    pub path: Vec<String>,
    /// Line, column and escaped excerpt, for a module.
    pub place: Option<(usize, usize, String)>,
    /// The related places, already written out.
    pub notes: Vec<String>,
}

/// The list returned when source is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostics(pub Vec<Diagnostic>);

impl Diagnostics {
    /// The codes, in order.
    pub fn codes(&self) -> Vec<Code> {
        self.0.iter().map(|d| d.code).collect()
    }

    /// Every finding with its place; see [`Diagnostic::render`].
    #[must_use]
    pub fn render(&self, source: &str) -> String {
        let shown: Vec<String> = self.0.iter().map(|d| d.render(source)).collect();
        shown.join("\n")
    }
}

impl From<Diagnostic> for Diagnostics {
    fn from(d: Diagnostic) -> Self {
        Diagnostics(vec![d])
    }
}

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{d}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.code.severity() {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{kind}[{}]: {}", self.code.as_str(), self.message)?;
        if let Some(o) = &self.origin {
            if let Some(module) = &o.module {
                write!(f, " (in module {module})")?;
            }
            if o.path.len() > 1 {
                write!(f, " (via {})", o.path.join(" › "))?;
            }
        }
        Ok(())
    }
}

impl Diagnostic {
    /// A diagnostic with no help and no related places.
    pub fn new(code: Code, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            message: message.into(),
            span,
            help: None,
            related: Vec::new(),
            origin: None,
        }
    }

    /// Add a suggested fix.
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// The 1-based line and column (in characters) of the span's start.
    pub fn line_column(&self, source: &str) -> (usize, usize) {
        let mut at = self.span.start.min(source.len());
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        let before = &source[..at];
        let line = before.matches('\n').count() + 1;
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        (line, before[start..].chars().count() + 1)
    }

    /// The diagnostic with its location and the offending line, escaped.
    ///
    /// The excerpt is at most 120 characters, so a 100 MB line cannot turn
    /// into a 100 MB report.
    pub fn render(&self, source: &str) -> String {
        if let Some((line, column, excerpt)) = self.origin.as_ref().and_then(|o| o.place.as_ref()) {
            let mut out = format!("{self}\n  --> {line}:{column}\n   | {excerpt}");
            self.finish(&mut out);
            return out;
        }
        let (line, column) = self.line_column(source);
        let text = source.split('\n').nth(line - 1).unwrap_or("");
        let skip = column.saturating_sub(40);
        let excerpt: String = text.chars().skip(skip).take(120).collect();
        let mut out = format!(
            "{self}\n  --> {line}:{column}\n   | {}",
            escape(excerpt.trim_end_matches('\r'))
        );
        for (span, label) in &self.related {
            let at = Diagnostic::new(self.code, *span, "").line_column(source);
            out.push_str(&format!("\n   = see {}:{}: {label}", at.0, at.1));
        }
        self.finish(&mut out);
        out
    }

    fn finish(&self, out: &mut String) {
        for note in self.origin.iter().flat_map(|o| &o.notes) {
            out.push_str(&format!("\n   = {note}"));
        }
        if let Some(help) = &self.help {
            out.push_str(&format!("\n   help: {help}"));
        }
    }
}

/// Make `text` safe to print: control, bidirectional, format and
/// default-ignorable characters become `\u{…}`; LF and tab become `\n`, `\t`.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || lexsafe::is_invisible(c) || lexsafe::is_line_separator(c) => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// `text` as the SafeX literal that means it, for a message.
///
/// A long text is cut, and the `…` that says so is **outside** the closing
/// quote, so it cannot be read as part of the text. `explain`'s reading never
/// cuts: it uses [`crate::print::literal`].
pub(crate) fn quoted(text: &str) -> String {
    const SHOWN: usize = 40;
    match text.char_indices().nth(SHOWN) {
        None => crate::print::literal(text),
        Some((at, _)) => format!("{}…", crate::print::literal(&text[..at])),
    }
}
