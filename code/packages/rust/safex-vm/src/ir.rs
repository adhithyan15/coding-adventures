//! # The pattern IR (SAFEX21 §3)
//!
//! A front end does not hand the engine instructions. It hands it a **tree**,
//! and the engine lowers the tree itself. This module is that tree.
//!
//! ## Why the tree lives in an arena
//!
//! The obvious representation is `Box<Node>` children. It has a trap: Rust's
//! derived `Drop`, `Clone` and `Debug` walk such a tree **recursively**, so a
//! pattern nested a million levels deep overflows the stack when it is merely
//! thrown away. Instead, all nodes live in one `Vec` and refer to each other by
//! index ([`NodeId`]):
//!
//! ```text
//! index 0: Literal "a"
//! index 1: Set [0-9]
//! index 2: Choice [0, 1]        <- children always have a SMALLER index
//! index 3: Repeat {2, child 2}  <- root
//! ```
//!
//! Dropping a `Vec` is a flat loop, and "child index < parent index" means one
//! left-to-right pass visits every child before its parent. No code in this
//! crate recurses over pattern depth.
//!
//! ## The IR is untrusted
//!
//! Every field is public and any value can be written into it. Nothing here
//! is trusted until [`crate::CheckedPattern::compile`] has validated it: the
//! indices must form exactly one tree, ranges must be canonical, names must
//! be well formed, and so on.

/// The only IR version this crate understands.
pub const IR_VERSION: u32 = 1;

/// An opaque position in the front end's source, used only in diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// First byte of the construct.
    pub start: usize,
    /// One past its last byte.
    pub end: usize,
}

/// The index of a node in [`Pattern::nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeId(pub usize);

/// A capture name: a path of segments such as `["start", "hour"]`
/// (SAFEX23 §4). Each segment matches `[a-z][a-z0-9_]*`, so a dot can never
/// hide inside one.
pub type CapturePath = Vec<String>;

/// The closed set of line-break conventions (SAFEX21 §5.1). M1 runs only
/// [`LineFamily::Safex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineFamily {
    /// CR LF, LF, CR. The point between CR and LF is not a line boundary.
    Safex,
    /// `safex` plus U+0085, U+2028 and U+2029. Not in M1.
    SafexUnicode,
    /// LF only. Not in M1.
    Lf,
    /// LF, CR, U+2028, U+2029, each on its own. Not in M1.
    Ecmascript,
}

/// Where a pattern applies (SAFEX20 §4.2). It is lowered **into** the program,
/// never applied to a finished match afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    /// The match must cover the entire input.
    WholeText,
    /// The match begins at offset 0 and may end anywhere.
    AtStart,
    /// The leftmost match anywhere; the longest among those.
    Search,
    /// Each line is matched as a whole, on its own.
    EachLine(LineFamily),
}

/// Which of several possible matches is reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchPolicy {
    /// Earliest start, then greatest end. The only policy in M1.
    LeftmostLongest,
    /// Regex-dialect priority order. Not in M1.
    LeftmostFirst,
}

/// What the front end asks of the ambiguity check (SAFEX20 §7).
///
/// The check runs under both policies; they differ in what its answer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbiguityPolicy {
    /// Ambiguous patterns are errors (SafeX).
    Reject,
    /// Ambiguity is only reported (regex dialects).
    Report,
}

/// Whether the front end's source states the scope itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopePolicy {
    /// The source must state it (SafeX).
    Required,
    /// The host's API call chooses it (regex dialects).
    Api,
}

/// What a capture inside a repetition means. M1 supports only `Forbid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturesInRepetition {
    /// Such a capture is an error.
    Forbid,
    /// Keep the last iteration's value. Not in M1.
    LastIteration,
    /// Clear on each iteration. Not in M1.
    ResetPerIteration,
}

/// Whether lazy repetition exists. M1 supports only `Forbid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LazyRepetition {
    /// No lazy repetition.
    Forbid,
    /// Lazy repetition allowed. Not in M1.
    Allow,
}

/// The five policies of SAFEX21 §4.2. The default is SafeX's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policies {
    /// Which match wins.
    pub match_policy: MatchPolicy,
    /// What the ambiguity check does.
    pub ambiguity: AmbiguityPolicy,
    /// Who states the scope.
    pub scope: ScopePolicy,
    /// Captures under repetition.
    pub captures_in_repetition: CapturesInRepetition,
    /// Lazy repetition.
    pub lazy_repetition: LazyRepetition,
}

impl Default for Policies {
    fn default() -> Self {
        Self {
            match_policy: MatchPolicy::LeftmostLongest,
            ambiguity: AmbiguityPolicy::Reject,
            scope: ScopePolicy::Required,
            captures_in_repetition: CapturesInRepetition::Forbid,
            lazy_repetition: LazyRepetition::Forbid,
        }
    }
}

/// How literal text compares. M1 supports only `Exact`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseMode {
    /// Scalar for scalar.
    Exact,
    /// ASCII letters in either case. Not in M1.
    AsciiFold,
    /// Unicode simple case folding. Not in M1.
    UnicodeSimpleFold,
}

/// What a capture does to the value it returns. M1 supports only `Raw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueModifier {
    /// The matched text, unchanged.
    Raw,
    /// Surrounding whitespace removed. Not in M1.
    Trimmed,
}

/// A zero-width position test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionKind {
    /// Offset 0 of the whole input.
    StartOfText,
    /// The end of the whole input.
    EndOfText,
    /// Offset 0, or just after a line break.
    StartOfLine(LineFamily),
    /// The end of the input, or just before a line break.
    EndOfLine(LineFamily),
    /// Exactly one of the characters around the position is a **word
    /// character**: an ASCII letter, an ASCII digit or `_`
    /// (`0-9 A-Z _ a-z`, and nothing else, so `é` is not one). The ends of
    /// the text count as not being one.
    WordBoundary,
    /// Not a [`PositionKind::WordBoundary`].
    NotWordBoundary,
    /// Not in M1.
    EndBeforeFinalNewline(LineFamily),
}

/// The SAFEX21 §3.3 node kinds that M1 does not implement. They exist so that
/// a front end which emits one gets a typed rejection, never silent
/// acceptance.
///
/// A kind leaves this list once its payload is fixed, and becomes a
/// [`NodeKind`] variant of its own, which may still be refused while its
/// implementation is written ([`NodeKind::Intersect`] and
/// [`NodeKind::Except`] are).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotInM1 {
    /// The `Empty` node. (An empty [`NodeKind::Seq`] also matches the empty
    /// string, and is supported.)
    Empty,
    /// `SameChoice`.
    SameChoice,
    /// `SameCount`.
    SameCount,
    /// `RunSame` (lowers to `SamePrev`).
    RunSame,
    /// `Param`.
    Param,
}

/// What a node is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A non-empty run of scalars.
    Literal {
        /// The scalars to match.
        text: String,
        /// How to compare them.
        case: CaseMode,
    },
    /// One scalar from a set: sorted, disjoint, non-touching inclusive ranges
    /// of code points. They are `u32` rather than `char` because this is what
    /// an untrusted interchange form carries; the validator refuses
    /// surrogates and values above U+10FFFF.
    Set {
        /// `(low, high)` pairs, both inclusive.
        ranges: Vec<(u32, u32)>,
    },
    /// The children, one after another. No children means the empty string.
    Seq(Vec<NodeId>),
    /// Any one of the children. At least one is required.
    Choice(Vec<NodeId>),
    /// The child, between `min` and `max` times (`None` is unbounded).
    Repeat {
        /// What is repeated.
        child: NodeId,
        /// Fewest times.
        min: u32,
        /// Most times, or no limit.
        max: Option<u32>,
        /// Prefer fewer iterations. Never valid in M1.
        lazy: bool,
    },
    /// Record the text the child matched under a name.
    Capture {
        /// The name path.
        name: CapturePath,
        /// What is captured.
        child: NodeId,
        /// What happens to the value.
        modifier: ValueModifier,
    },
    /// A zero-width test.
    Position(PositionKind),
    /// `text up to` (SAFEX20 §4.7): consume characters up to the **first**
    /// position at which one of the stops begins. If none begins anywhere
    /// after, the step does not match.
    ///
    /// The stops are literals, non-empty, and none may be a prefix of or
    /// occur inside another (`SFX-PRIM-004`). Anchored stops (`a line
    /// starting with`) are not implemented.
    ScanUpTo {
        /// The stops.
        stops: Vec<String>,
        /// Consume the stop too (`text up to and including`).
        include: bool,
    },
    /// `after` / `not after` / `before` / `not before` (SAFEX20 §4.7, §9): a
    /// zero-width test of the text next to the position. It holds when some
    /// text ending here (`behind`) or starting here matches `child`, or, when
    /// `negated`, when none does.
    ///
    /// `child` is literals, sets, sequences, choices, greedy repetition and
    /// positions, of at most `max_context_chars` characters. Under `each line`
    /// it never looks across a line break.
    Context {
        /// Look before the position (`after`), not after it (`before`).
        behind: bool,
        /// Hold when `child` does **not** match there.
        negated: bool,
        /// What is looked for.
        child: NodeId,
    },
    /// `the same text as NAME` (SAFEX20 §7.3): match exactly, scalar for
    /// scalar, the text the capture `name` recorded.
    ///
    /// Equality is not a regular construction, so it is restricted:
    ///
    /// - the capture is earlier in the arena and on every path that reaches
    ///   this node, outside any repetition (`SFX-IR-005`, `SFX-PRIM-008`);
    /// - its longest text is known and at most `max_same_text_length`
    ///   characters (`SFX-PRIM-005`);
    /// - everything up to and including the capture reads any text one way
    ///   only (`SFX-PRIM-006`);
    /// - the extent has one candidate start: not `search` (`SFX-PRIM-003`),
    ///   and only `is_match` and `find` may be called;
    /// - leftmost-first is refused (`SFX-IR-007`).
    SameText {
        /// The capture's name path.
        name: CapturePath,
    },
    /// `nested OPEN and CLOSE, at most D deep, containing X`: `open`, any
    /// number of content characters or nested groups, `close`, with at most
    /// `depth` groups open at once (the outermost counts).
    ///
    /// In this milestone `open` and `close` are one character each and
    /// different, and `content` is a set (or a one-character literal). A
    /// delimiter is **never** content, whatever the set holds, so the text
    /// decides every step: there is one reading, and the depth bound is exact.
    Nested {
        /// The opening delimiter.
        open: String,
        /// The closing delimiter.
        close: String,
        /// How many groups may be open at once; at least 1.
        depth: u32,
        /// The characters allowed inside a group besides nested groups.
        content: NodeId,
    },
    /// `all of:` (SAFEX20 §4.9): a span that **every** child matches, with the
    /// same start and the same end.
    ///
    /// Not implemented: compiling it is `SFX-M1-001`.
    Intersect(Vec<NodeId>),
    /// `X, except Y` (SAFEX20 §4.9): a span that `child` matches and
    /// `excluded` does not match as a whole.
    ///
    /// Not implemented: compiling it is `SFX-M1-001`.
    Except {
        /// `X`.
        child: NodeId,
        /// `Y`, the texts taken away.
        excluded: NodeId,
    },
    /// A node kind M1 rejects.
    NotInM1(NotInM1),
}

/// One node: what it is, and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The front end's source span.
    pub span: Span,
    /// The node itself.
    pub kind: NodeKind,
}

/// A whole pattern: header plus node arena.
///
/// ```
/// use safex_vm::{CheckedPattern, Extent, Ir, Limits};
///
/// // whole text: "a", then one or more of "b"
/// let mut ir = Ir::new();
/// let a = ir.literal("a");
/// let b = ir.literal("b");
/// let bs = ir.repeat(b, 1, None);
/// let root = ir.seq(&[a, bs]);
/// let pattern = ir.finish(root, Extent::WholeText);
///
/// let checked = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
/// assert_eq!(checked.is_match("abbb"), Ok(true));
/// assert_eq!(checked.is_match("abbbc"), Ok(false));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    /// Must equal [`IR_VERSION`].
    pub ir_version: u32,
    /// Where the pattern applies.
    pub extent: Extent,
    /// How it is interpreted.
    pub policies: Policies,
    /// The arena. A child's index is smaller than its parent's.
    pub nodes: Vec<Node>,
    /// The root of the tree.
    pub root: NodeId,
}

/// A small helper for building a [`Pattern`] by hand. Because a child must be
/// created before its parent, the arena ordering rule holds by construction.
///
/// It checks nothing: validation happens at compile time, for every pattern
/// however it was built.
#[derive(Debug, Default)]
pub struct Ir {
    nodes: Vec<Node>,
}

impl Ir {
    /// An empty arena.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append any node.
    pub fn add(&mut self, kind: NodeKind) -> NodeId {
        self.nodes.push(Node {
            span: Span::default(),
            kind,
        });
        NodeId(self.nodes.len() - 1)
    }

    /// Exact literal text.
    pub fn literal(&mut self, text: &str) -> NodeId {
        self.add(NodeKind::Literal {
            text: text.to_owned(),
            case: CaseMode::Exact,
        })
    }

    /// A set given as inclusive scalar ranges.
    pub fn set(&mut self, ranges: &[(char, char)]) -> NodeId {
        let ranges = ranges.iter().map(|&(a, b)| (a as u32, b as u32)).collect();
        self.add(NodeKind::Set { ranges })
    }

    /// Concatenation.
    pub fn seq(&mut self, children: &[NodeId]) -> NodeId {
        self.add(NodeKind::Seq(children.to_vec()))
    }

    /// Alternation.
    pub fn choice(&mut self, children: &[NodeId]) -> NodeId {
        self.add(NodeKind::Choice(children.to_vec()))
    }

    /// Greedy repetition.
    pub fn repeat(&mut self, child: NodeId, min: u32, max: Option<u32>) -> NodeId {
        self.add(NodeKind::Repeat {
            child,
            min,
            max,
            lazy: false,
        })
    }

    /// A capture with a one-segment name.
    pub fn capture(&mut self, name: &str, child: NodeId) -> NodeId {
        self.add(NodeKind::Capture {
            name: vec![name.to_owned()],
            child,
            modifier: ValueModifier::Raw,
        })
    }

    /// `text up to` one of `stops`, with or without consuming the stop.
    pub fn scan_up_to(&mut self, stops: &[&str], include: bool) -> NodeId {
        self.add(NodeKind::ScanUpTo {
            stops: stops.iter().map(|&s| s.to_owned()).collect(),
            include,
        })
    }

    /// A lookaround window; see [`NodeKind::Context`].
    pub fn context(&mut self, behind: bool, negated: bool, child: NodeId) -> NodeId {
        self.add(NodeKind::Context {
            behind,
            negated,
            child,
        })
    }

    /// `the same text as` the capture with this one-segment name; see
    /// [`NodeKind::SameText`].
    pub fn same_text(&mut self, name: &str) -> NodeId {
        self.add(NodeKind::SameText {
            name: vec![name.to_owned()],
        })
    }

    /// Balanced delimiters to a bounded depth; see [`NodeKind::Nested`].
    pub fn nested(&mut self, open: char, close: char, depth: u32, content: NodeId) -> NodeId {
        self.add(NodeKind::Nested {
            open: open.to_string(),
            close: close.to_string(),
            depth,
            content,
        })
    }

    /// Intersection; see [`NodeKind::Intersect`].
    pub fn intersect(&mut self, children: &[NodeId]) -> NodeId {
        self.add(NodeKind::Intersect(children.to_vec()))
    }

    /// Difference; see [`NodeKind::Except`].
    pub fn except(&mut self, child: NodeId, excluded: NodeId) -> NodeId {
        self.add(NodeKind::Except { child, excluded })
    }

    /// A position test.
    pub fn position(&mut self, kind: PositionKind) -> NodeId {
        self.add(NodeKind::Position(kind))
    }

    /// Finish with SafeX's default policies.
    pub fn finish(self, root: NodeId, extent: Extent) -> Pattern {
        Pattern {
            ir_version: IR_VERSION,
            extent,
            policies: Policies::default(),
            nodes: self.nodes,
            root,
        }
    }
}
