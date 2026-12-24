//! # The parsed pattern
//!
//! The parser resolves everything dialect-specific (which characters a `.` or
//! `\w` covers, what `^` tests under the current flags), so this tree has one
//! meaning. Like the engine's IR it is an arena: nodes refer to each other by
//! index, a child is always made before its parent, and nothing that walks or
//! drops it recurses.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

/// Ranges that are either one of the built-in tables or built from the source.
pub(crate) type Set = Cow<'static, [(u32, u32)]>;

/// A zero-width test.
#[derive(Clone, Debug)]
pub(crate) enum Assertion {
    TextStart,
    TextEnd,
    /// Start of a line where CR LF, LF and CR break lines.
    LineStartCrlf,
    /// The end of such a line.
    LineEndCrlf,
    /// Start of the text, or after a character of `terminators`.
    LineStart {
        others: Set,
    },
    /// End of the text, or before such a character.
    LineEnd {
        others: Set,
    },
    /// `\b` or `\B` over the ASCII word set.
    AsciiWord {
        negated: bool,
    },
    /// `\b` or `\B` over another word set.
    Word {
        negated: bool,
        word: Set,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    /// One literal scalar.
    Char(char),
    /// One scalar from a non-empty canonical set.
    Class(Set),
    /// Items one after another; none is the empty string.
    Concat(Vec<usize>),
    /// Branches, in priority order.
    Alt(Vec<usize>),
    /// Group number `group` (from 1, in source order).
    Capture {
        group: usize,
        child: usize,
    },
    /// Greedy repetition (a lazy one is refused, unless it cannot differ).
    Repeat {
        child: usize,
        min: u32,
        max: Option<u32>,
    },
    Assert(Assertion),
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub(crate) kind: Kind,
    /// Bytes of the pattern.
    pub(crate) span: Range<usize>,
    /// Can it match the empty string?
    pub(crate) nullable: bool,
    /// Is there a capture inside?
    pub(crate) has_capture: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Ast {
    pub(crate) nodes: Vec<Node>,
    pub(crate) root: usize,
    /// Bodies of refused groups, which are not in the tree under `root`.
    pub(crate) refused: Vec<usize>,
    /// One entry per capture group, in group-number order.
    pub(crate) group_names: Vec<Option<String>>,
    /// Nodes (characters and classes) that another engine may read as more
    /// than the dialect does: node to set, in `widened`. Only the backtracking
    /// analysis looks here (see [`crate::readings`]); matching never does.
    pub(crate) analysed_as: BTreeMap<usize, usize>,
    /// The distinct widened sets, so that repeats share one.
    pub(crate) widened: Vec<Set>,
    /// A widened set did not fit its budget: silence about this tree means
    /// nothing.
    pub(crate) widening_incomplete: bool,
}

impl Ast {
    /// The set the backtracking analysis reads at `node`, if wider.
    pub(crate) fn analysis_set(&self, node: usize) -> Option<&[(u32, u32)]> {
        let &index = self.analysed_as.get(&node)?;
        self.widened.get(index).map(|set| &**set)
    }
}

/// The children of a node, in order.
pub(crate) fn children(kind: &Kind) -> &[usize] {
    match kind {
        Kind::Concat(c) | Kind::Alt(c) => c,
        Kind::Capture { child, .. } | Kind::Repeat { child, .. } => std::slice::from_ref(child),
        Kind::Char(_) | Kind::Class(_) | Kind::Assert(_) => &[],
    }
}
