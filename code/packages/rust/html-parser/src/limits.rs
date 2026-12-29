//! # Resource limits
//!
//! HTML from the network is hostile until shown otherwise, so the parser bounds
//! what a page can make it spend. The HTML standard allows this: user agents
//! may impose implementation-specific limits on otherwise unconstrained inputs,
//! to prevent denial of service, running out of memory, or exceeding platform
//! limitations.
//!
//! | limit | default | what happens past it |
//! |---|---|---|
//! | [`HtmlParserLimits::max_input_bytes`] | 64 MiB | [`crate::ParseError::InputTooLarge`], before anything is read |
//! | [`HtmlParserLimits::max_tree_depth`] | 512 | the document ends there: see `depth.rs` |
//! | [`HtmlParserLimits::max_diagnostics`] | 4,096 | further diagnostics are counted, not stored, except `tree-depth-limit` |
//! | [`HtmlParserLimits::max_copy_bytes`] | 8 MiB | the parser stops copying elements, with one diagnostic |
//!
//! The browser projections repeat what elements refer to (labels, referenced
//! text, a form's attributes) and the text below each element into their
//! records. They keep budgets of their own: see `projection.rs`. A projection
//! takes a parsed `Document`, not the options it was parsed with, so it always
//! uses [`DEFAULT_MAX_COPY_BYTES`]; a tighter
//! [`HtmlParserLimits::max_copy_bytes`] does not reach it.
//!
//! `max_input_bytes` counts **decoded** UTF-8 bytes, the `source.len()` the
//! parser is handed. The limit on the raw response body belongs to whoever
//! fetched it. The two differ: `String::from_utf8_lossy` turns each invalid
//! byte into the three bytes of U+FFFD, so a body under the fetch limit can
//! decode to up to three times its size and be refused here.

/// The deepest element tree the parser builds, counting `html` as depth 1.
///
/// Blink uses the same number (`kMaximumHTMLParserDOMTreeDepth`, in
/// `html_construction_site.cc`), as does `html-tree-builder`. Code that walks
/// the result, here and downstream, may rely on it to recurse safely.
pub const MAX_TREE_DEPTH: usize = 512;

/// The default for [`HtmlParserLimits::max_input_bytes`].
pub const DEFAULT_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

/// The default for [`HtmlParserLimits::max_diagnostics`].
pub const DEFAULT_MAX_DIAGNOSTICS: usize = 4096;

/// The default for [`HtmlParserLimits::max_copy_bytes`].
///
/// A page that leaves a `<font>` open across twenty thousand paragraphs spends
/// about 5 MiB of it, so honest tag soup stays inside.
pub const DEFAULT_MAX_COPY_BYTES: usize = 8 * 1024 * 1024;

/// The smallest tree depth that still holds a document: `html`, `body`, a
/// table's implied sections and a cell.
const MIN_TREE_DEPTH: usize = 8;

/// Bounds on what one parse may consume. See the [module docs](self).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HtmlParserLimits {
    /// Most bytes of decoded source a string entry point accepts.
    pub max_input_bytes: usize,
    /// Deepest element tree built. Values outside `8..=`[`MAX_TREE_DEPTH`]
    /// are clamped into that range: a caller may tighten the bound, but cannot
    /// lift it past what the walks over the result are safe for.
    pub max_tree_depth: usize,
    /// Most diagnostics stored, separately for the lexer's and the parser's.
    /// The parser's `tree-depth-limit` is stored on top of these, so a cut
    /// document is always reported.
    pub max_diagnostics: usize,
    /// Most bytes one parse spends copying what the page wrote once: formatting
    /// elements (their names, attributes and nodes) for reconstruction, the
    /// adoption agency and table foster parenting, and a selected `<option>`
    /// into each `<selectedcontent>`. The page's own nodes are not counted.
    pub max_copy_bytes: usize,
}

impl Default for HtmlParserLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_tree_depth: MAX_TREE_DEPTH,
            max_diagnostics: DEFAULT_MAX_DIAGNOSTICS,
            max_copy_bytes: DEFAULT_MAX_COPY_BYTES,
        }
    }
}

impl HtmlParserLimits {
    /// `max_tree_depth` clamped to the range the parser supports.
    pub(crate) fn tree_depth(&self) -> usize {
        self.max_tree_depth.clamp(MIN_TREE_DEPTH, MAX_TREE_DEPTH)
    }
}
