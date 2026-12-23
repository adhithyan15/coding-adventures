//! # The typed syntax tree
//!
//! What a `.safex` file says, with the grammar's punctuation gone and every
//! literal decoded. Each [`Step`] keeps the byte [`Span`] it came from.
//!
//! **Equality ignores spans.** Two trees are equal when they *say* the same
//! thing. That is what lets a test state `parse(print(tree)) == tree`: printing
//! moves every construct, and only the meaning should survive.
//!
//! The tree is shallow by construction: source nesting is bounded before
//! parsing ([`crate::front::MAX_NESTING`]), so the recursive walks over it (and
//! its recursive `Drop`) are bounded too. A list, however long (a set of a
//! thousand characters, ten thousand steps), is a `Vec`, not a chain.

pub use crate::diag::Span;

/// A whole file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// The `safex N` line, if there is one (SAFEX23 §7.1).
    pub version: Option<u32>,
    /// `use …` lines, in order.
    pub imports: Vec<Import>,
    /// Snippets, in order.
    pub snippets: Vec<SnippetDecl>,
    /// Declared parameters, in order.
    pub parameters: Vec<Name>,
    /// The patterns, in order.
    pub patterns: Vec<PatternDecl>,
}

/// A name and where it was written. Equality ignores the span.
#[derive(Clone, Debug)]
pub struct Name {
    /// `[a-z][a-z0-9_]*`, never a keyword.
    pub text: String,
    /// Where it is.
    pub span: Span,
}

impl Name {
    /// A name with no source position, for built trees.
    pub fn new(text: &str) -> Self {
        Name {
            text: text.to_owned(),
            span: Span::default(),
        }
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}
impl Eq for Name {}

/// One `use` line. Equality ignores the span.
#[derive(Clone, Debug)]
pub struct Import {
    /// Where it was written.
    pub span: Span,
    /// The module name as written; validated by the linker.
    pub module: String,
    /// `use a, b as c from …`: each name and its alias.
    pub names: Vec<(Name, Option<Name>)>,
    /// `use … as p`.
    pub prefix: Option<Name>,
}

impl PartialEq for Import {
    fn eq(&self, other: &Self) -> bool {
        (&self.module, &self.names, &self.prefix) == (&other.module, &other.names, &other.prefix)
    }
}
impl Eq for Import {}

/// `snippet NAME(formals):` and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetDecl {
    /// The snippet's name.
    pub name: Name,
    /// Usable only in its own file.
    pub private: bool,
    /// Its parameters.
    pub formals: Vec<Name>,
    /// One after another.
    pub steps: Vec<Step>,
}

/// `pattern NAME:` and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternDecl {
    /// The pattern's name.
    pub name: Name,
    /// The scope line. `None` is `SFX-SCOPE-001`.
    pub scope: Option<Scope>,
    /// One after another.
    pub steps: Vec<Step>,
}

/// Where a pattern applies (SAFEX20 §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// `whole text`
    WholeText,
    /// `anywhere in the text`
    Anywhere,
    /// `at the start of the text`
    AtStart,
    /// `each line`
    EachLine,
    /// `each line (Unicode line breaks)`
    EachLineUnicode,
}

/// One step. Equality ignores the span.
#[derive(Clone, Debug)]
pub struct Step {
    /// Where it was written.
    pub span: Span,
    /// What it is.
    pub kind: StepKind,
}

impl PartialEq for Step {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}
impl Eq for Step {}

impl From<StepKind> for Step {
    fn from(kind: StepKind) -> Self {
        Step {
            span: Span::default(),
            kind,
        }
    }
}

/// How letters of a literal compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// As written.
    Exact,
    /// `ignoring case`: ASCII letters in either case.
    IgnoreAscii,
    /// `ignoring case (Unicode)`
    IgnoreUnicode,
}

/// The closed library of named sets (SAFEX20 §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum NamedSet {
    Digit,
    AsciiLetter,
    UppercaseAsciiLetter,
    LowercaseAsciiLetter,
    Letter,
    UppercaseLetter,
    LowercaseLetter,
    Space,
    Tab,
    Whitespace,
    UnicodeWhitespace,
    HexDigit,
    AnyCharacter,
    AnyExceptLineBreak,
}

impl NamedSet {
    /// Every named set.
    pub const ALL: [NamedSet; 14] = [
        NamedSet::Digit,
        NamedSet::AsciiLetter,
        NamedSet::UppercaseAsciiLetter,
        NamedSet::LowercaseAsciiLetter,
        NamedSet::Letter,
        NamedSet::UppercaseLetter,
        NamedSet::LowercaseLetter,
        NamedSet::Space,
        NamedSet::Tab,
        NamedSet::Whitespace,
        NamedSet::UnicodeWhitespace,
        NamedSet::HexDigit,
        NamedSet::AnyCharacter,
        NamedSet::AnyExceptLineBreak,
    ];

    /// The words that write it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Digit => "digit",
            Self::AsciiLetter => "ascii letter",
            Self::UppercaseAsciiLetter => "uppercase ascii letter",
            Self::LowercaseAsciiLetter => "lowercase ascii letter",
            Self::Letter => "letter",
            Self::UppercaseLetter => "uppercase letter",
            Self::LowercaseLetter => "lowercase letter",
            Self::Space => "space",
            Self::Tab => "tab",
            Self::Whitespace => "whitespace",
            Self::UnicodeWhitespace => "unicode whitespace",
            Self::HexDigit => "hex digit",
            Self::AnyCharacter => "any character",
            Self::AnyExceptLineBreak => "any character except a line break",
        }
    }
}

/// A plural convenience (SAFEX20 §4.5): `at least 1 of` its set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Plural {
    Digits,
    Letters,
    AsciiLetters,
    Spaces,
    WhitespaceRun,
}

impl Plural {
    /// Every plural.
    pub const ALL: [Plural; 5] = [
        Plural::Digits,
        Plural::Letters,
        Plural::AsciiLetters,
        Plural::Spaces,
        Plural::WhitespaceRun,
    ];

    /// The words that write it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Digits => "digits",
            Self::Letters => "letters",
            Self::AsciiLetters => "ascii letters",
            Self::Spaces => "spaces",
            Self::WhitespaceRun => "whitespace run",
        }
    }

    /// The set it repeats.
    pub const fn set(self) -> NamedSet {
        match self {
            Self::Digits => NamedSet::Digit,
            Self::Letters => NamedSet::Letter,
            Self::AsciiLetters => NamedSet::AsciiLetter,
            Self::Spaces => NamedSet::Space,
            Self::WhitespaceRun => NamedSet::Whitespace,
        }
    }
}

/// One operand of a set. Equality ignores the span.
#[derive(Clone, Debug)]
pub struct SetAtom {
    /// Where it was written.
    pub span: Span,
    /// What it is.
    pub kind: AtomKind,
}

impl PartialEq for SetAtom {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}
impl Eq for SetAtom {}

impl From<AtomKind> for SetAtom {
    fn from(kind: AtomKind) -> Self {
        SetAtom {
            span: Span::default(),
            kind,
        }
    }
}

/// What a set operand is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtomKind {
    /// A named set.
    Named(NamedSet),
    /// A quoted character (only as an operand of `or` / `except`).
    Char(String, Case),
    /// `one of "a", "b"`
    OneOf(Vec<String>),
    /// `from "a" to "z"`
    Range(String, String),
}

/// `or` or `except`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOp {
    /// Union.
    Or,
    /// Difference.
    Except,
}

/// A set, read left to right: `a or b except c` is `(a ∪ b) − c`. It is a flat
/// list, so a set of any length nests nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetExpr {
    /// The first operand.
    pub first: SetAtom,
    /// The rest.
    pub rest: Vec<(SetOp, SetAtom)>,
}

/// How often.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// `exactly N of`
    Exactly(u32),
    /// `between M and N of`, both inclusive.
    Between(u32, u32),
    /// `at least N of`
    AtLeast(u32),
    /// `at most N of`
    AtMost(u32),
    /// `any number of`
    Any,
}

impl Count {
    /// `(min, max)`, `None` for no upper bound.
    pub fn bounds(self) -> (u32, Option<u32>) {
        match self {
            Self::Exactly(n) => (n, Some(n)),
            Self::Between(m, n) => (m, Some(n)),
            Self::AtLeast(n) => (n, None),
            Self::AtMost(n) => (0, Some(n)),
            Self::Any => (0, None),
        }
    }
}

/// The text a step refers to with `text up to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stops {
    /// `"x"`
    One(String),
    /// `one of "a", "b"`
    OneOf(Vec<String>),
    /// `a line starting with "x"`
    LineStartingWith(String),
}

/// The explicit positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Anchor {
    StartOfLine,
    EndOfLine,
    StartOfText,
    EndOfText,
}

impl Step {
    /// The steps written directly inside this one, in source order.
    ///
    /// Every question of the form "is there an X anywhere in here" walks the
    /// tree through this one function, so a new construct cannot be forgotten
    /// by one of the questions and not another. The match names every variant.
    #[must_use]
    pub fn children(&self) -> Vec<&Step> {
        crate::work::tick(1);
        match &self.kind {
            StepKind::Text(..)
            | StepKind::Param(_)
            | StepKind::Set(_)
            | StepKind::Plural(_)
            | StepKind::RestOfLine
            | StepKind::RestOfText
            | StepKind::LineBreak { .. }
            | StepKind::Position(_)
            | StepKind::UpTo { .. }
            | StepKind::SameName(_)
            | StepKind::SameText(_)
            | StepKind::RunSame(_) => Vec::new(),
            StepKind::Use { args, .. } => args.iter().collect(),
            StepKind::Optional(x)
            | StepKind::Context { child: x, .. }
            | StepKind::Capture { body: x, .. }
            | StepKind::Nested { inner: x, .. }
            | StepKind::SameCount { counted: x, .. }
            | StepKind::Wrapped { item: x, .. }
            | StepKind::WholeWord { item: x, .. } => vec![x],
            StepKind::Repeat {
                item, separator, ..
            } => std::iter::once(&**item)
                .chain(separator.as_deref())
                .collect(),
            StepKind::Separated {
                item,
                separator: other,
            }
            | StepKind::Except {
                item,
                except: other,
            } => vec![item, other],
            StepKind::InlineEither(b) | StepKind::Group(b) | StepKind::AllOf(b) => {
                b.iter().collect()
            }
            StepKind::BlockEither(b) => b.iter().flatten().collect(),
        }
    }
}

impl Step {
    /// [`Step::children`], to change.
    pub(crate) fn children_mut(&mut self) -> Vec<&mut Step> {
        crate::work::tick(1);
        match &mut self.kind {
            StepKind::Text(..)
            | StepKind::Param(_)
            | StepKind::Set(_)
            | StepKind::Plural(_)
            | StepKind::RestOfLine
            | StepKind::RestOfText
            | StepKind::LineBreak { .. }
            | StepKind::Position(_)
            | StepKind::UpTo { .. }
            | StepKind::SameName(_)
            | StepKind::SameText(_)
            | StepKind::RunSame(_) => Vec::new(),
            StepKind::Use { args, .. } => args.iter_mut().collect(),
            StepKind::Optional(x)
            | StepKind::Context { child: x, .. }
            | StepKind::Capture { body: x, .. }
            | StepKind::Nested { inner: x, .. }
            | StepKind::SameCount { counted: x, .. }
            | StepKind::Wrapped { item: x, .. }
            | StepKind::WholeWord { item: x, .. } => vec![x],
            StepKind::Repeat {
                item, separator, ..
            } => std::iter::once(&mut **item)
                .chain(separator.as_deref_mut())
                .collect(),
            StepKind::Separated {
                item,
                separator: other,
            }
            | StepKind::Except {
                item,
                except: other,
            } => vec![item, other],
            StepKind::InlineEither(b) | StepKind::Group(b) | StepKind::AllOf(b) => {
                b.iter_mut().collect()
            }
            StepKind::BlockEither(b) => b.iter_mut().flatten().collect(),
        }
    }
}

/// Every step in `steps` and inside them, in source order. A loop, not
/// recursion.
#[must_use]
pub fn every_step(steps: &[Step]) -> Vec<&Step> {
    let mut found = Vec::new();
    let mut stack: Vec<&Step> = steps.iter().rev().collect();
    while let Some(step) = stack.pop() {
        found.push(step);
        stack.extend(step.children().into_iter().rev());
    }
    found
}

/// Everything a step can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// A literal.
    Text(String, Case),
    /// `the text of NAME`
    Param(Name),
    /// A character set matching one character.
    Set(SetExpr),
    /// `digits`, `spaces`, …
    Plural(Plural),
    /// `optional X`
    Optional(Box<Step>),
    /// `N of X`, maybe `, separated by S`.
    Repeat {
        /// How often.
        count: Count,
        /// What.
        item: Box<Step>,
        /// What goes between.
        separator: Option<Box<Step>>,
    },
    /// `X, repeated, separated by S`: one or more.
    Separated {
        /// What.
        item: Box<Step>,
        /// What goes between.
        separator: Box<Step>,
    },
    /// `either X or Y`
    InlineEither(Vec<Step>),
    /// `either:` / `or:` blocks.
    BlockEither(Vec<Vec<Step>>),
    /// `all of:` block; each line is one branch.
    AllOf(Vec<Step>),
    /// `( X, Y )`
    Group(Vec<Step>),
    /// `capture NAME: X`
    Capture {
        /// The name.
        name: Name,
        /// Whether it is `count of X`.
        count: bool,
        /// What is captured.
        body: Box<Step>,
        /// `, trimmed`
        trimmed: bool,
    },
    /// `after`, `not after`, `before`, `not before`
    Context {
        /// `after` looks behind.
        behind: bool,
        /// `not`
        negated: bool,
        /// What is looked for.
        child: Box<Step>,
    },
    /// `rest of line`
    RestOfLine,
    /// `rest of text`
    RestOfText,
    /// `line break`, or `unicode line break`
    LineBreak {
        /// Includes U+0085, U+2028 and U+2029.
        unicode: bool,
    },
    /// `start of line`, …
    Position(Anchor),
    /// `text up to X`
    UpTo {
        /// `and including`
        include: bool,
        /// X
        stops: Stops,
    },
    /// `X as a whole word`
    WholeWord {
        /// X
        item: Box<Step>,
        /// `where word characters are SET`
        word: Option<SetExpr>,
    },
    /// `X, except Y`
    Except {
        /// X
        item: Box<Step>,
        /// Y
        except: Box<Step>,
    },
    /// `the same NAME`
    SameName(Name),
    /// `the same text as NAME`
    SameText(Name),
    /// `the same count of X as NAME`, or `at least as many X as NAME`
    SameCount {
        /// X
        counted: Box<Step>,
        /// The capture.
        name: Name,
        /// `at least as many`
        at_least: bool,
    },
    /// `a run of the same character, at least N long`
    RunSame(u32),
    /// A snippet used as a step, with its arguments (SAFEX23 §3). The linker
    /// replaces it before any check.
    Use {
        /// `name` or `prefix.name`.
        target: Name,
        /// Compile-time arguments.
        args: Vec<Step>,
    },
    /// `nested OPEN and CLOSE, at most D deep, containing X`
    Nested {
        /// OPEN
        open: String,
        /// CLOSE
        close: String,
        /// D
        depth: u32,
        /// X
        inner: Box<Step>,
    },
    /// `optionally wrapped in OPEN and CLOSE: X`
    Wrapped {
        /// OPEN
        open: String,
        /// CLOSE
        close: String,
        /// X
        item: Box<Step>,
    },
}
