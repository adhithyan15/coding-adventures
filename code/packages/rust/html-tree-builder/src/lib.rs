//! # html-tree-builder
//!
//! HTML tree construction written the way the WHATWG HTML specification
//! describes it (§13.2.4 to §13.2.6), one named type per specification
//! concept. This is BR03 (BR02 phase P2): it grows beside `html-parser`,
//! measured against the same corpus, until it is at least as correct and
//! `html-parser` delegates tree construction to it.
//!
//! ```text
//!   source text ──▶ html-lexer (tokenizer) ──tokens──▶ TreeBuilder ──▶ Arena ──▶ dom_core::Document
//!                          ▲                               │
//!                          └──── tokenizer state switch ───┘
//!                              (RCDATA after <title>, …)
//! ```
//!
//! | specification | here |
//! |---|---|
//! | §13.2.4.1 insertion mode | [`InsertionMode`] |
//! | §13.2.4.2 stack of open elements | [`open_elements::OpenElements`] |
//! | §13.2.4.3 list of active formatting elements | [`active_formatting::ActiveFormatting`] |
//! | §13.2.6 tree construction | [`tree_builder::TreeBuilder`], one method per mode |
//! | §13.2.6.4.7 adoption agency algorithm | `TreeBuilder::adoption_agency` |
//!
//! **Not written yet** (BR03 §5): parse errors by specification code.
//! [`parse_fragment`] is §13.4, what `innerHTML` does. The corpus cases that need them are
//! listed in `tests/fixtures/expected-failures.txt`.
//!
//! ```
//! use coding_adventures_html_tree_builder::{parse_document, html5lib, TreeBuilderOptions};
//!
//! let output = parse_document("<p>One<p>Two", TreeBuilderOptions::default()).unwrap();
//! assert_eq!(
//!     html5lib::document_lines(&output.document),
//!     ["| <html>", "|   <head>", "|   <body>", "|     <p>", "|       \"One\"", "|     <p>", "|       \"Two\""]
//! );
//! ```

#![forbid(unsafe_code)]

pub mod active_formatting;
pub mod arena;
pub mod elements;
pub mod html5lib;
pub mod insertion_mode;
pub mod open_elements;
pub mod tree_builder;

pub use insertion_mode::InsertionMode;
pub use tree_builder::TreeDiagnostic;

use coding_adventures_html_lexer::{
    apply_html_lex_context, create_html_lexer_with_context, Diagnostic, HtmlLexContext, HtmlLexer,
    HtmlScriptingMode, Token, TokenizerError, TokenizerLimits,
};
use dom_core::Document;
use elements::DocumentMode;
use tree_builder::TreeBuilder;

/// The default for [`TreeBuilderLimits::max_input_bytes`].
pub const DEFAULT_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

/// The default for [`TreeBuilderLimits::max_diagnostics`].
pub const DEFAULT_MAX_DIAGNOSTICS: usize = 4096;

/// The default for [`TreeBuilderLimits::max_copy_bytes`].
pub const DEFAULT_MAX_COPY_BYTES: usize = 8 * 1024 * 1024;

/// Bounds on what one parse may consume (BR03 §7). Tree depth is bounded by
/// [`arena::MAX_TREE_DEPTH`], which is not an option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeBuilderLimits {
    /// Most bytes of **decoded** source accepted: `source.len()`. A lossy
    /// decode of a raw body can be up to three times the body's size.
    pub max_input_bytes: usize,
    /// Most diagnostics stored, separately for the lexer's and the tree
    /// builder's. The rest are counted.
    pub max_diagnostics: usize,
    /// Most bytes spent making further copies of formatting elements
    /// (attributes included) for reconstruction and the adoption agency. Past
    /// it formatting is no longer reopened, and a copy the tree surgery needs
    /// is made without attributes. Without this a page pays `attributes +
    /// blocks` bytes and the tree holds `attributes × blocks` (CWE-776).
    pub max_copy_bytes: usize,
}

impl Default for TreeBuilderLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_diagnostics: DEFAULT_MAX_DIAGNOSTICS,
            max_copy_bytes: DEFAULT_MAX_COPY_BYTES,
        }
    }
}

/// Options for one parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeBuilderOptions {
    /// The scripting flag (§13.2.4.5). Venture runs no scripts yet, so the
    /// default is `Disabled`, matching `html-parser` (BR02 P1).
    pub scripting: HtmlScriptingMode,
    /// Bounds on input size and stored diagnostics.
    pub limits: TreeBuilderLimits,
}

impl Default for TreeBuilderOptions {
    fn default() -> Self {
        Self {
            scripting: HtmlScriptingMode::Disabled,
            limits: TreeBuilderLimits::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOutput {
    pub document: Document,
    pub document_mode: DocumentMode,
    pub lexer_diagnostics: Vec<Diagnostic>,
    pub tree_diagnostics: Vec<TreeDiagnostic>,
    /// Diagnostics raised past [`TreeBuilderLimits::max_diagnostics`].
    pub lexer_diagnostics_dropped: usize,
    pub tree_diagnostics_dropped: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    /// The tokenizer's state machine failed. Malformed HTML never does this;
    /// it would be a defect in the tokenizer definition.
    Lexer(TokenizerError),
    /// The source is longer than [`TreeBuilderLimits::max_input_bytes`]. None
    /// of it was parsed.
    InputTooLarge {
        bytes: usize,
        max_input_bytes: usize,
    },
}

impl From<TokenizerError> for ParseError {
    fn from(error: TokenizerError) -> Self {
        ParseError::Lexer(error)
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Lexer(error) => write!(formatter, "HTML tokenizer failed: {error:?}"),
            ParseError::InputTooLarge {
                bytes,
                max_input_bytes,
            } => write!(
                formatter,
                "HTML source of {bytes} bytes exceeds the limit of {max_input_bytes}"
            ),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parse a complete document (§13.2).
///
/// The source is fed to the tokenizer one character at a time, and the
/// tokens it has produced are handed to the tree builder after each one, so
/// that a tokenizer state switch the tree builder asks for (after `<title>`,
/// `<script>`, `<plaintext>`…) takes effect before the next character is
/// read, as the specification requires.
pub fn parse_document(
    source: &str,
    options: TreeBuilderOptions,
) -> Result<ParseOutput, ParseError> {
    check_input_size(source, options.limits)?;
    let mut lexer = limited_lexer(&HtmlLexContext::data(), options.limits)?;
    let mut builder = TreeBuilder::new(options.scripting);
    builder.set_max_diagnostics(options.limits.max_diagnostics);
    builder.set_max_copy_bytes(options.limits.max_copy_bytes);
    feed(source, &mut lexer, &mut builder)?;

    let lexer_diagnostics = lexer.diagnostics().to_vec();
    let lexer_diagnostics_dropped = lexer.diagnostics_dropped();
    let document_mode = builder.document_mode();
    let tree_diagnostics_dropped = builder.diagnostics_dropped();
    let (arena, mut tree_diagnostics) = builder.finish();
    let (document, flattened) = arena.to_document_capped();
    if flattened {
        tree_diagnostics.push(TreeDiagnostic {
            code: "tree-builder-depth-limit",
            position: lexer.position(),
        });
    }
    Ok(ParseOutput {
        document,
        document_mode,
        lexer_diagnostics,
        tree_diagnostics,
        lexer_diagnostics_dropped,
        tree_diagnostics_dropped,
    })
}

/// The element a fragment is parsed inside (§13.4), e.g. `<td>` for a
/// table cell's `innerHTML`, or SVG `<desc>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentContext {
    pub namespace: arena::Namespace,
    /// The local name, lowercase for HTML.
    pub name: String,
    pub attributes: Vec<dom_core::Attribute>,
}

impl FragmentContext {
    /// An HTML context element with no attributes.
    pub fn html(name: &str) -> Self {
        Self {
            namespace: arena::Namespace::Html,
            name: name.to_ascii_lowercase(),
            attributes: Vec::new(),
        }
    }
}

/// The nodes of a parsed fragment plus its diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentOutput {
    pub nodes: Vec<dom_core::Node>,
    pub lexer_diagnostics: Vec<Diagnostic>,
    pub tree_diagnostics: Vec<TreeDiagnostic>,
    pub lexer_diagnostics_dropped: usize,
    pub tree_diagnostics_dropped: usize,
}

/// Parse `source` as the children of `context` (§13.4, "parsing HTML
/// fragments"): what `innerHTML` and `insertAdjacentHTML` do.
pub fn parse_fragment(
    source: &str,
    context: &FragmentContext,
    options: TreeBuilderOptions,
) -> Result<FragmentOutput, ParseError> {
    check_input_size(source, options.limits)?;
    let mut lexer = limited_lexer(
        &fragment_lex_context(context, options.scripting),
        options.limits,
    )?;
    let mut builder = TreeBuilder::for_fragment(
        options.scripting,
        context.namespace,
        &context.name,
        context.attributes.clone(),
    );
    builder.set_max_diagnostics(options.limits.max_diagnostics);
    builder.set_max_copy_bytes(options.limits.max_copy_bytes);
    feed(source, &mut lexer, &mut builder)?;
    let lexer_diagnostics = lexer.diagnostics().to_vec();
    let lexer_diagnostics_dropped = lexer.diagnostics_dropped();
    let root = builder.fragment_root();
    let tree_diagnostics_dropped = builder.diagnostics_dropped();
    let (arena, tree_diagnostics) = builder.finish();
    Ok(FragmentOutput {
        nodes: root.map(|root| arena.to_nodes(root)).unwrap_or_default(),
        lexer_diagnostics,
        tree_diagnostics,
        lexer_diagnostics_dropped,
        tree_diagnostics_dropped,
    })
}

/// Refuse an over-long source before spending anything on it.
fn check_input_size(source: &str, limits: TreeBuilderLimits) -> Result<(), ParseError> {
    if source.len() > limits.max_input_bytes {
        return Err(ParseError::InputTooLarge {
            bytes: source.len(),
            max_input_bytes: limits.max_input_bytes,
        });
    }
    Ok(())
}

/// A tokenizer in `context` bounded by the parse's limits.
fn limited_lexer(
    context: &HtmlLexContext,
    limits: TreeBuilderLimits,
) -> Result<HtmlLexer, ParseError> {
    Ok(
        create_html_lexer_with_context(context)?.with_limits(TokenizerLimits {
            max_input_bytes: limits.max_input_bytes,
            max_diagnostics: limits.max_diagnostics,
        }),
    )
}

/// The tokenizer state a fragment starts in, by its context (§13.4). There
/// is no "appropriate end tag" in the fragment case: `</textarea>` inside a
/// `textarea` fragment is text, so no last start tag is set.
fn fragment_lex_context(context: &FragmentContext, scripting: HtmlScriptingMode) -> HtmlLexContext {
    use coding_adventures_html_lexer::HtmlTokenizerState as State;
    if context.namespace != arena::Namespace::Html {
        return HtmlLexContext::data();
    }
    let state = match context.name.as_str() {
        "title" | "textarea" => State::Rcdata,
        "style" | "xmp" | "iframe" | "noembed" | "noframes" => State::Rawtext,
        "script" => State::ScriptData,
        "noscript" if scripting == HtmlScriptingMode::Enabled => State::Rawtext,
        "plaintext" => State::Plaintext,
        _ => State::Data,
    };
    HtmlLexContext::new(state)
}

/// Run the tokenizer over `source`, handing each token to the builder, then
/// end of file.
fn feed(source: &str, lexer: &mut HtmlLexer, builder: &mut TreeBuilder) -> Result<(), ParseError> {
    let mut cdata = CdataTally::default();
    let mut buffer = [0; 4];
    for character in source.chars() {
        lexer.push(character.encode_utf8(&mut buffer))?;
        drain(lexer, builder, &mut cdata)?;
    }
    lexer.finish()?;
    builder.input_finished();
    drain(lexer, builder, &mut cdata)?;
    builder.process(Token::Eof, lexer.position());
    Ok(())
}

/// How many `<![CDATA[` comments the builder has been handed as CDATA
/// sections. The lexer counts its own diagnostics, including those past its
/// storage cap, so this needs no scan of them.
#[derive(Default)]
struct CdataTally {
    handed: usize,
}

fn drain(
    lexer: &mut HtmlLexer,
    builder: &mut TreeBuilder,
    cdata: &mut CdataTally,
) -> Result<(), ParseError> {
    for positioned in lexer.drain_positioned_tokens() {
        // The end of input is the driver's to report, once, after `finish`.
        if matches!(positioned.token, Token::Eof) {
            continue;
        }
        // `html-lexer` raises `cdata-in-html-content` on reading `<![CDATA[`
        // and nowhere else, then emits that section as one bogus comment before
        // any other token. So a comment is a CDATA section exactly when more
        // of those diagnostics exist than such comments were handed on.
        if let Token::Comment(data) = &positioned.token {
            if data.starts_with("[CDATA[")
                && lexer.diagnostic_count("cdata-in-html-content") > cdata.handed
            {
                cdata.handed += 1;
                builder.next_comment_is_cdata();
            }
        }
        builder.process(positioned.token, positioned.position);
        if let Some(context) = builder.take_tokenizer_request() {
            apply_html_lex_context(lexer, &context)?;
        }
    }
    Ok(())
}
