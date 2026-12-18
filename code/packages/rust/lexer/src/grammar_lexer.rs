//! # Grammar-driven lexer — tokenize any language from a grammar specification.
//!
//! The hand-written lexer in [`crate::tokenizer`] knows how to tokenize
//! Python-like code because its rules are baked into Rust source code. But
//! what if you want to tokenize a *different* language — say, SQL, or JSON,
//! or a custom DSL? You would need to write a whole new lexer.
//!
//! The grammar-driven lexer solves this problem. Instead of hard-coding
//! rules, it reads them from a [`TokenGrammar`] — a structured description
//! of all the tokens in a language, parsed from a `.tokens` file by the
//! [`grammar_tools`] crate.
//!
//! # How it works
//!
//! The grammar-driven lexer operates in two phases:
//!
//! ## Phase 1: Compilation (at construction time)
//!
//! When you create a `GrammarLexer`, it compiles each token definition
//! from the grammar into a regex pattern anchored to the start of the
//! string (`^`). Literal patterns are escaped so that special regex
//! characters like `+` and `*` are treated as literal characters.
//!
//! ```text
//! Grammar definition          Compiled regex
//! ------------------          --------------
//! NUMBER = /[0-9]+/     ->    ^[0-9]+
//! PLUS   = "+"          ->    ^\+
//! ```
//!
//! ## Phase 2: Tokenization (the main loop)
//!
//! The lexer walks through the source code. At each position, it tries
//! every compiled pattern in order. The **first pattern that matches wins**
//! (first-match-wins semantics). This is why the order of definitions in
//! the `.tokens` file matters — `==` must come before `=`, or `=` would
//! always match first and `==` would never be recognized.
//!
//! # Extensions for Starlark-like languages
//!
//! This lexer supports several extensions beyond basic grammar-driven tokenization:
//!
//! - **Skip patterns**: Patterns from the `skip:` section consume input without
//!   emitting tokens (e.g. whitespace, comments).
//!
//! - **Type aliases**: When a definition has `-> ALIAS`, the emitted token uses
//!   the alias name instead (e.g. `STRING_DQ -> STRING`).
//!
//! - **Reserved keywords**: Keywords from the `reserved:` section cause a lexer
//!   error if encountered in source code.
//!
//! - **Indentation mode**: When `mode: indentation` is set, the lexer tracks
//!   indentation levels and emits synthetic INDENT/DEDENT/NEWLINE tokens,
//!   following the Python/Starlark whitespace rules.

use crate::lexical::{
    LexicalError, LexicalLimits, LexicalPieceKind, LexicalSnapshot, RangeRecorder, SourcePosition,
};
use regex::{Regex, RegexBuilder};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use grammar_tools::token_grammar::{
    ModeTransition, TokenDefinition, TokenGrammar, TokenGuard, TransitionAction,
    TransitionCondition,
};

use crate::persistent_stack::PersistentStack;
use crate::token::{
    LexerError, Token, TokenType, string_to_token_type, TOKEN_CONTEXT_KEYWORD,
    TOKEN_PRECEDED_BY_NEWLINE, TOKEN_PRECEDED_BY_SPACE,
};

// ===========================================================================
// ContextAction — deferred mutations from the on-token callback
// ===========================================================================

/// An action recorded by a [`LexerContext`] callback.
///
/// The Rust borrow checker prevents the callback from directly mutating
/// the lexer (the callback borrows the token, which borrows the lexer).
/// Instead, the callback records actions in the context. After the
/// callback returns, the lexer's main loop applies them in order.
///
/// This is the classic "collect-then-apply" pattern — it keeps the
/// borrow checker happy while giving callbacks full control over lexer
/// state transitions.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextAction {
    /// Push a named group onto the group stack.
    /// The group becomes active for the next token match.
    Push(String),

    /// Pop the current group from the stack.
    /// No-op if only the default group remains.
    Pop,

    /// Inject a synthetic token after the current one.
    /// Emitted tokens do NOT trigger the callback (prevents infinite loops).
    Emit(Token),

    /// Suppress the current token — omit it from output.
    Suppress,

    /// Toggle skip pattern processing on or off.
    SetSkipEnabled(bool),
}

// ===========================================================================
// LexerContext — the callback's view of the lexer
// ===========================================================================

/// Interface that on-token callbacks use to control the lexer.
///
/// When a callback is registered via [`GrammarLexer::set_on_token()`], it
/// receives a `&mut LexerContext` on every token match. The context
/// provides controlled access to the group stack, token emission, and
/// skip control.
///
/// Methods that modify state (push/pop/emit/suppress) record actions
/// that take effect after the callback returns — they do not interrupt
/// the current match.
///
/// # Example — XML lexer callback
///
/// ```text
/// |token, ctx| {
///     if token.type_name.as_deref() == Some("OPEN_TAG") {
///         ctx.push_group("tag").unwrap();
///     } else if token.type_name.as_deref() == Some("TAG_CLOSE") {
///         ctx.pop_group();
///     }
/// }
/// ```
pub struct LexerContext<'a> {
    /// The names of all defined groups (for validation in push_group).
    group_names: &'a HashSet<String>,

    /// Read-only view of the current group stack.
    group_stack: &'a PersistentStack<String>,

    /// The source code being tokenized (for peek operations).
    source: &'a str,

    /// The byte position immediately after the current token.
    pos_after_token: usize,

    /// Accumulated actions to apply after the callback returns.
    actions: Vec<ContextAction>,

    /// Whether the current token has been suppressed.
    suppressed: bool,

    // -----------------------------------------------------------------------
    // Extension fields: lookbehind, bracket depth, newline detection
    // -----------------------------------------------------------------------

    /// The most recently emitted token (for lookbehind).
    ///
    /// "Emitted" means the token actually made it into the output list --
    /// suppressed tokens are not counted. This provides lookbehind
    /// capability for context-sensitive decisions.
    ///
    /// For example, in JavaScript `/` is a regex literal after `=`, `(`
    /// or `,` but a division operator after `)`, `]`, identifiers, or
    /// numbers. The callback can check `ctx.previous_token()` to decide.
    ///
    /// Borrowed, not cloned: a callback can suppress any number of tokens in
    /// a row (JavaScript's Annex B `-->` comment suppresses two per line), and
    /// each callback call used to copy this token. A huge string followed by
    /// many suppressed tokens made lexing quadratic.
    previous_token: Option<&'a Token>,

    /// Per-type bracket nesting depths: (paren, bracket, brace).
    ///
    /// Exposed to callbacks so they can make context-sensitive decisions
    /// based on bracket nesting (e.g., template literal interpolation in
    /// JavaScript, where `}` at brace-depth 0 closes the interpolation).
    bracket_depths: BracketDepths,

    /// The current token's line number (for newline detection).
    current_token_line: usize,
}

impl<'a> LexerContext<'a> {
    /// Push a pattern group onto the stack.
    ///
    /// The pushed group becomes active for the next token match.
    /// Returns `Err` if the group name is not defined in the grammar.
    pub fn push_group(&mut self, group_name: &str) -> Result<(), String> {
        if !self.group_names.contains(group_name) {
            return Err(format!(
                "Unknown pattern group: {:?}. Available groups: {:?}",
                group_name,
                {
                    let mut names: Vec<&String> = self.group_names.iter().collect();
                    names.sort();
                    names
                }
            ));
        }
        self.actions.push(ContextAction::Push(group_name.to_string()));
        Ok(())
    }

    /// Pop the current group from the stack.
    ///
    /// If only the default group remains, this is a no-op. The default
    /// group is the floor and cannot be popped.
    pub fn pop_group(&mut self) {
        self.actions.push(ContextAction::Pop);
    }

    /// Return the name of the currently active group.
    pub fn active_group(&self) -> &str {
        self.group_stack.last().map(|s| s.as_str()).unwrap_or("default")
    }

    /// Return the depth of the group stack (always >= 1).
    pub fn group_stack_depth(&self) -> usize {
        self.group_stack.len()
    }

    /// Inject a synthetic token after the current one.
    ///
    /// Emitted tokens do NOT trigger the callback (prevents infinite
    /// loops). Multiple `emit()` calls produce tokens in call order.
    pub fn emit(&mut self, token: Token) {
        self.actions.push(ContextAction::Emit(token));
    }

    /// Suppress the current token — do not include it in output.
    pub fn suppress(&mut self) {
        self.suppressed = true;
    }

    /// Peek at a source character past the current token.
    ///
    /// `offset` is 1-based: `peek(1)` returns the character immediately
    /// after the current token. Returns `""` if past EOF.
    pub fn peek(&self, offset: usize) -> &str {
        let idx = self.pos_after_token + offset - 1;
        if idx < self.source.len() {
            // Safe because we check bounds. We return a 1-char slice.
            let ch = &self.source[idx..];
            let end = ch.char_indices().nth(1).map_or(ch.len(), |(i, _)| i);
            &self.source[idx..idx + end]
        } else {
            ""
        }
    }

    /// Peek at the next `length` characters past the current token.
    pub fn peek_str(&self, length: usize) -> &str {
        let start = self.pos_after_token;
        if start >= self.source.len() {
            return "";
        }
        // Find the byte position `length` chars ahead.
        let remaining = &self.source[start..];
        let end_byte = remaining
            .char_indices()
            .nth(length)
            .map_or(remaining.len(), |(i, _)| i);
        &self.source[start..start + end_byte]
    }

    /// Toggle skip pattern processing.
    ///
    /// When disabled, skip patterns (whitespace, comments) are not tried.
    /// Useful for groups where whitespace is significant (e.g., CDATA).
    pub fn set_skip_enabled(&mut self, enabled: bool) {
        self.actions.push(ContextAction::SetSkipEnabled(enabled));
    }

    // -----------------------------------------------------------------------
    // Extension: Token lookbehind
    // -----------------------------------------------------------------------

    /// Return the most recently emitted token, or `None` at the start of input.
    ///
    /// "Emitted" means the token actually made it into the output list --
    /// suppressed tokens are not counted. This provides lookbehind
    /// capability for context-sensitive decisions.
    pub fn previous_token(&self) -> Option<&Token> {
        self.previous_token
    }

    // -----------------------------------------------------------------------
    // Extension: Bracket depth tracking
    // -----------------------------------------------------------------------

    /// Return the current nesting depth for a specific bracket type.
    ///
    /// Depth starts at 0 and increments on each opener (`(`, `[`, `{`),
    /// decrements on each closer (`)`, `]`, `}`). The count never goes
    /// below 0 -- unmatched closers are clamped.
    pub fn bracket_depth(&self, kind: BracketKind) -> usize {
        match kind {
            BracketKind::Paren => self.bracket_depths.paren,
            BracketKind::Bracket => self.bracket_depths.bracket,
            BracketKind::Brace => self.bracket_depths.brace,
        }
    }

    /// Return the total bracket nesting depth across all types.
    pub fn total_bracket_depth(&self) -> usize {
        self.bracket_depths.paren + self.bracket_depths.bracket + self.bracket_depths.brace
    }

    // -----------------------------------------------------------------------
    // Extension: Newline detection
    // -----------------------------------------------------------------------

    /// Return true if a newline appeared between the previous token
    /// and the current token (i.e., they are on different lines).
    ///
    /// Used by languages with automatic semicolon insertion (JavaScript, Go)
    /// to detect line breaks that trigger implicit statement termination.
    ///
    /// Returns false if there is no previous token (start of input).
    pub fn preceded_by_newline(&self) -> bool {
        match &self.previous_token {
            None => false,
            Some(prev) => prev.line < self.current_token_line,
        }
    }
}

// ===========================================================================
// Bracket depth tracking
// ===========================================================================

/// The three kinds of brackets tracked by the lexer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BracketKind {
    /// Parentheses `(` and `)`.
    Paren,
    /// Square brackets `[` and `]`.
    Bracket,
    /// Curly braces `{` and `}`.
    Brace,
}

/// Per-type bracket nesting depth counters.
///
/// Tracks `()`, `[]`, and `{}` independently. Updated after each
/// token match. Exposed to callbacks via [`LexerContext::bracket_depth()`].
#[derive(Debug, Clone, Default)]
pub struct BracketDepths {
    pub paren: usize,
    pub bracket: usize,
    pub brace: usize,
}

impl BracketDepths {
    /// Update depths based on a matched token value.
    ///
    /// Call this after each token emission. Increments on openers,
    /// decrements (clamped to 0) on closers.
    fn update(&mut self, value: &str) {
        match value {
            "(" => self.paren += 1,
            ")" => self.paren = self.paren.saturating_sub(1),
            "[" => self.bracket += 1,
            "]" => self.bracket = self.bracket.saturating_sub(1),
            "{" => self.brace += 1,
            "}" => self.brace = self.brace.saturating_sub(1),
            _ => {}
        }
    }
}

// ===========================================================================
// Compiled pattern — a pre-compiled regex ready for matching
// ===========================================================================

/// A single token pattern, compiled and ready to match against source text.
struct CompiledPattern {
    /// The token name from the grammar (e.g., "NAME", "NUMBER", "PLUS").
    name: String,

    /// The compiled regex, anchored to the start of the string.
    pattern: Regex,

    /// Optional alias — when set, tokens matching this pattern are emitted
    /// with the alias as their type name instead of `name`.
    alias: Option<String>,

    /// LANG84 E1 position guard; the pattern is skipped where it fails.
    guard: TokenGuard,
}

/// Compile a list of token definitions into anchored regex patterns.
fn compile_patterns(definitions: &[TokenDefinition], case_sensitive: bool) -> Vec<CompiledPattern> {
    definitions
        .iter()
        .map(|defn| {
            let regex_str = if defn.is_regex {
                format!("^(?:{})", defn.pattern)
            } else {
                format!("^{}", regex::escape(&defn.pattern))
            };

            let compiled = RegexBuilder::new(&regex_str)
                .case_insensitive(!case_sensitive)
                .build()
                .unwrap_or_else(|e| {
                panic!(
                    "Failed to compile pattern for token {}: {}",
                    defn.name, e
                )
            });

            CompiledPattern {
                name: defn.name.clone(),
                pattern: compiled,
                alias: defn.alias.clone(),
                guard: defn.guard,
            }
        })
        .collect()
}

// ===========================================================================
// F12: the scan cache
// ===========================================================================
//
// A pattern can read far past the text it finally matches. `QS = /"[a-z]*"/`
// on `"aaaa…a!` reads the whole run of `a`s looking for a closing quote,
// fails, and then `Q = /"/` matches one character. `tokenize()` does that
// once per position, so it costs what the source costs. The F12 parser
// does not: each time it re-reads a token in another mode (or undoes a
// re-read) it rewinds the lexer and lexes the tokens after it again, and a
// token source can only charge what it can see -- the characters a token
// consumed, one here -- not what the regex engine read. Re-lexing that `"`
// once per re-read attempt would make the parse quadratic while every
// limit the parser keeps saw almost nothing.
//
// So the incremental path remembers what a scan found. Which pattern
// matches at a position, and how long the match is, depends only on
//
//   - the source text from that position on (fixed once the pre-tokenize
//     hooks have run, which happens before the first incremental call);
//   - the pattern list tried: the group actually used, after the template
//     override and the F12 mode override (the lists themselves never
//     change after construction). A name the grammar does not define
//     scans the default patterns, so it is keyed by that list instead;
//     see `scan_list_id`;
//   - the E1 position facts the guards read, which are a function of the
//     position (`input_start`: offset 0; `line_start`: the char before is
//     `\n`).
//
// So `(byte position, group)` is a complete key, and the cached value is
// "pattern i of that list (own or inherited from `default`), n bytes", or
// "nothing matched". Skip patterns get their own map keyed by position
// alone (an unterminated `/* …` skip pattern scans to the end of the input
// too). Everything that is cheap and stateful -- keyword and reserved-word
// resolution, value processing, flags, transitions -- still runs for every
// token, so a cached scan gives exactly the token a fresh one would.
//
//   position:   0   2   4             100006
//   text:       x   x   "aaaa…aaaa!   x
//   cache:      (0,default) -> X,1    (4,default) -> Q,1   <- scanned once
//
// Each (position, group) is scanned at most once however often the parser
// rewinds, so rewinding never repeats regex work. That is NOT a bound of
// one `tokenize()`'s work per group: the F12 parser peeks a mode at
// positions `tokenize()` would never scan in that mode, and the first scan
// at each one is still charged only for the characters its token consumed.
// A pattern in a re-read mode that reads to the end of the input and then
// fails (`W = /x[x ]*!/` against `x x x …`) therefore costs O(n) per
// attempt and O(n^2) overall, under every limit the parser keeps. That gap
// -- a failed scan is not charged for the bytes it examined -- is shared
// with plain `tokenize()` and is tracked in issue #21944.
//
// Memory is one small entry per position and group lexed -- O(tokens
// x modes) -- and the cache is not part of a snapshot: it is a pure
// function of the source, so it stays valid across `restore`.
// `tokenize()` never consults it.

/// Which pattern matched at a position (F12 scan cache value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PatternHit {
    /// Found among the `default` patterns a flat mode inherits (F10), not
    /// in the group's own list.
    inherited: bool,
    /// Index in that pattern list.
    index: usize,
    /// Length of the match in bytes.
    len: usize,
}

/// Scan-cache id for a group name the grammar does not define (it scans
/// the default patterns). Real groups are numbered from 0, far below.
const UNDEFINED_GROUP: u32 = u32::MAX;
/// The same for an undefined name that is a flat mode (a `set-mode`
/// target), which also runs the inherited pass over the default patterns.
const UNDEFINED_FLAT_GROUP: u32 = u32::MAX - 1;

/// The F12 scan cache: see the block comment above.
struct ScanCache {
    /// Group name -> small id, so a key is two integers. Names the grammar
    /// does not define map to `UNDEFINED_GROUP` / `UNDEFINED_FLAT_GROUP`.
    group_ids: HashMap<String, u32>,
    /// `(byte position, group id)` -> the token pattern that matched.
    tokens: HashMap<(usize, u32), Option<PatternHit>>,
    /// Byte position -> the length of the skip match, if any.
    skips: HashMap<usize, Option<usize>>,
}

// Unit tests count regex searches to prove a rewind does not repeat one.
#[cfg(test)]
thread_local! {
    static REGEX_SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Run one anchored pattern against `text` (counted in unit tests).
fn search<'t>(pattern: &CompiledPattern, text: &'t str) -> Option<regex::Match<'t>> {
    #[cfg(test)]
    REGEX_SEARCHES.with(|n| n.set(n.get() + 1));
    let found = pattern.pattern.find(text);
    // Every pattern is compiled as `^(?:…)`, so a match starts where the
    // search does and its length is where the cursor moves to.
    debug_assert!(found.is_none_or(|m| m.start() == 0));
    found
}

// ===========================================================================
// LANG84 E1/E8: position and adjacency facts
// ===========================================================================

/// Where the cursor is, for E1 definition guards.
#[derive(Clone, Copy)]
struct PositionFacts {
    input_start: bool,
    line_start: bool,
}

impl PositionFacts {
    /// Whether a definition with `guard` may be tried here.
    fn allows(self, guard: TokenGuard) -> bool {
        match guard {
            TokenGuard::None => true,
            TokenGuard::LineStart => self.line_start,
            TokenGuard::InputStart => self.input_start,
        }
    }
}

/// What a transition rule's E8 `if` conditions read about the token just
/// emitted. All three facts are recorded by the caller around the match.
///
/// `space_before` is a fact here rather than read from `token.flags` because
/// the built-in `NEWLINE` token carries no flags (F11 hands its gap on to the
/// *next* token instead), yet `on NEWLINE if space_before` must still see the
/// trivia before the line break (`a ⏎` with a trailing space). Reading the
/// pending gap for NEWLINE leaves every emitted token's flags unchanged.
#[derive(Clone, Copy)]
struct TokenFacts {
    /// Trivia (F11 `TOKEN_PRECEDED_BY_SPACE`) came right before the token.
    space_before: bool,
    /// The token's first character was at a line start (E1).
    line_start: bool,
    /// The character right after the token, or `None` at end of input.
    next_char: Option<char>,
}

impl TokenFacts {
    /// Whether `condition` holds for `token`.
    ///
    /// `space_after` treats end of input as a separator: nothing is adjacent.
    /// Whitespace is the ASCII set Ruby's lexer uses (space, tab, `\n`, `\r`,
    /// vertical tab, form feed).
    fn holds(self, condition: TransitionCondition) -> bool {
        let space_before = self.space_before;
        let space_after = match self.next_char {
            None => true,
            Some(c) => matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{0b}' | '\u{0c}'),
        };
        match condition {
            TransitionCondition::SpaceBefore => space_before,
            TransitionCondition::NoSpaceBefore => !space_before,
            TransitionCondition::SpaceAfter => space_after,
            TransitionCondition::NoSpaceAfter => !space_after,
            TransitionCondition::LineStart => self.line_start,
            TransitionCondition::NotLineStart => !self.line_start,
        }
    }
}

// ===========================================================================
// F12: resumable, one-token-at-a-time lexing — types and messages
// ===========================================================================

/// The `type_name` F12's [`GrammarLexer::next_token_in_mode`] gives text that
/// does not lex: a character no pattern matches, or a whole reserved word.
///
/// It is carried like any other grammar-defined name (`type_` is
/// [`TokenType::Name`], `type_name` is `Some("LEX_ERROR")`). Being a `Name`
/// with a value, it could look like a match to a consumer that compares
/// values alone, so the `parser` crate's `GrammarParser` refuses it
/// explicitly: no token reference (not even one named `LEX_ERROR`) and no
/// `Literal` element ever consumes it. Any other consumer must do the same
/// and treat reaching one as fatal. It exists so that the failure happens
/// only if the parser actually needs the token, and it ends the stream:
/// the lexer returns EOF after it until a `restore`.
pub const LEX_ERROR: &str = "LEX_ERROR";

/// Refusal: the lexer is configured for whole-stream processing (indentation
/// or layout mode, an on-token callback, post-tokenize hooks), which the
/// one-token-at-a-time API cannot reproduce exactly.
pub const INCREMENTAL_UNSUPPORTED_MESSAGE: &str =
    "next_token_in_mode/snapshot/restore support the standard lexer only: indentation and \
     layout modes, on-token callbacks and post-tokenize hooks need tokenize()";

/// Refusal: `tokenize()` (or `tokenize_with_ranges()`) already ran on this lexer.
pub const INCREMENTAL_AFTER_TOKENIZE_MESSAGE: &str =
    "next_token_in_mode/snapshot/restore: this lexer already ran tokenize()";

/// Refusal: `tokenize()` after the one-token-at-a-time API started.
pub const TOKENIZE_AFTER_INCREMENTAL_MESSAGE: &str =
    "tokenize: this lexer is already lexing one token at a time";

/// Refusal: `restore()` was given a snapshot another lexer issued.
pub const FOREIGN_SNAPSHOT_MESSAGE: &str = "restore: the snapshot was not issued by this lexer";

/// Refusal: `next_token_in_mode(Some(m))` with an `m` the grammar does not
/// define. The mode's name follows, quoted.
pub const UNKNOWN_MODE_MESSAGE: &str = "next_token_in_mode: unknown lexer mode";

/// Source of the per-lexer ids stamped into snapshots. Ids start at 1 and
/// are never reused; at one lexer per nanosecond a `u64` lasts 584 years.
static NEXT_LEXER_ID: AtomicU64 = AtomicU64::new(1);

/// What one call of `standard_step` did. The two "nothing matched" cases
/// consume nothing, so each caller applies its own policy at the cursor.
enum StandardStep {
    /// Trivia or a token was consumed (a token, if any, was pushed).
    Advanced,
    /// No pattern of the active group matches here.
    Unmatched,
    /// A `NAME` matched a reserved word: `error` is what `tokenize()` reports,
    /// `matched_chars` the length of the word in `char`s.
    Reserved {
        error: LexerError,
        matched_chars: usize,
    },
}

/// Everything the next token depends on, recorded by
/// [`GrammarLexer::snapshot`] and handed back to [`GrammarLexer::restore`].
///
/// ```text
///   cursor           byte_pos, char_pos, line, column
///   modes            group_stack, skip_enabled
///   lookbehind       last_emitted_token, bracket_depths
///   templates        template_entry_depths   (the `${ … }` override)
///   pending gap      newline_before_next, space_before_next   (F11 flags)
///   stream end       stopped_at_lex_error   (a LEX_ERROR ended the stream)
///   owner            lexer_id
/// ```
///
/// Opaque: the fields are private and only a lexer writes them, so a
/// snapshot cannot be forged. It is still stamped with the id of the lexer
/// that issued it, and any other lexer refuses it: positions are only
/// meaningful against the source (after pre-tokenize hooks) they came from.
///
/// Taking, cloning and restoring one is O(1) in time and memory: the stacks
/// are persistent (every snapshot shares their nodes) and the lookbehind
/// token is reference counted. A parser can keep one per token.
#[derive(Debug, Clone)]
pub struct LexerSnapshot {
    lexer_id: u64,
    byte_pos: usize,
    char_pos: usize,
    line: usize,
    column: usize,
    group_stack: PersistentStack<String>,
    skip_enabled: bool,
    last_emitted_token: Option<Rc<Token>>,
    bracket_depths: BracketDepths,
    template_entry_depths: PersistentStack<usize>,
    newline_before_next: bool,
    space_before_next: bool,
    stopped_at_lex_error: bool,
}

// ===========================================================================
// Callback type alias
// ===========================================================================

/// Type alias for the on-token callback.
///
/// The callback receives a reference to the matched token and a mutable
/// reference to a [`LexerContext`]. It can use the context to push/pop
/// groups, emit synthetic tokens, suppress the current token, or toggle
/// skip processing.
pub type OnTokenCallback = Box<dyn FnMut(&Token, &mut LexerContext)>;

// ===========================================================================
// GrammarLexer
// ===========================================================================

/// A lexer that tokenizes source code according to a [`TokenGrammar`].
///
/// Supports standard mode (simple pattern matching with whitespace skipping)
/// and indentation mode (Python/Starlark-style significant whitespace with
/// synthetic INDENT/DEDENT/NEWLINE tokens).
///
/// # Pattern groups and callbacks
///
/// The lexer supports **pattern groups** — named sets of token patterns
/// that can be activated dynamically via a callback. This enables
/// context-sensitive lexing without modifying the grammar.
///
/// For example, an XML lexer defines a "tag" group with patterns for
/// attribute names, equals signs, and attribute values. A callback
/// pushes the "tag" group when `<` is matched and pops it when `>`
/// is matched. Outside tags, only the default group's patterns are tried.
///
/// The callback is registered via [`set_on_token()`](GrammarLexer::set_on_token)
/// and receives each token plus a [`LexerContext`] that provides controlled
/// access to group stack manipulation, token emission, and skip control.
pub struct GrammarLexer<'a> {
    /// The source code as character vector for indexed access.
    chars: Vec<char>,

    /// Optional source-range recorder; legacy lexing never allocates one.
    range_recorder: Option<RangeRecorder>,
    /// Exact capture requires a fresh lexer, including for empty-source EOF.
    has_tokenized: bool,
    /// F12: this lexer's id once the one-token-at-a-time API has started
    /// (`None` before). It also marks that the pre-tokenize hooks ran.
    incremental_id: Option<u64>,
    /// F12: a LEX_ERROR was returned; `next_token_in_mode` returns EOF
    /// until a `restore` (see the F12 block comment on why).
    stopped_at_lex_error: bool,

    /// The original source string (for regex matching on slices).
    ///
    /// We preserve the original casing so identifiers and string literals
    /// retain their source text even when the grammar matches case-insensitively.
    source: Cow<'a, str>,

    /// Current byte position in the source string.
    byte_pos: usize,

    /// Current character position.
    char_pos: usize,

    /// Current line number (1-based).
    line: usize,

    /// Current column number (1-based).
    column: usize,

    /// Keywords for keyword promotion (NAME -> KEYWORD).
    keyword_set: HashSet<String>,

    /// Reserved keywords that cause errors if encountered.
    reserved_set: HashSet<String>,

    /// Pre-compiled token patterns in priority order (the "default" group).
    patterns: Vec<CompiledPattern>,

    /// Pre-compiled skip patterns (whitespace, comments).
    skip_patterns: Vec<CompiledPattern>,

    /// Whether indentation mode is active.
    indent_mode: bool,
    /// Whether Haskell-style layout mode is active.
    layout_mode: bool,

    /// Escape processing mode. When set to `"none"`, STRING tokens have their
    /// quotes stripped but escape sequences are left as raw text. This is used
    /// by grammars like CSS and TOML where escape processing is deferred to a
    /// semantic layer (e.g., TOML has four string types with different escape
    /// rules). When `None`, the default escape processing (`\n`, `\t`, `\\`,
    /// `\"`) is applied.
    escape_mode: Option<String>,

    // --- Pattern group support ---

    /// Compiled patterns for each named group. The "default" group contains
    /// the top-level definitions. Named groups come from `group NAME:` sections.
    group_patterns: HashMap<String, Vec<CompiledPattern>>,

    /// The set of all valid group names (for validation in LexerContext).
    group_names: HashSet<String>,

    /// The group stack. Bottom is always "default". Top is the active group
    /// whose patterns are tried during token matching.
    group_stack: PersistentStack<String>,

    /// On-token callback — `None` means no callback (zero overhead path).
    ///
    /// The callback fires after each token match, before emission. It
    /// receives the matched token and a `LexerContext` for recording
    /// actions. The callback is NOT invoked for:
    /// - Skip pattern matches (they produce no tokens)
    /// - Tokens emitted via `context.emit()` (prevents infinite loops)
    /// - The EOF token
    on_token: Option<OnTokenCallback>,

    /// Whether skip patterns should be tried. Callbacks can toggle this
    /// via `LexerContext::set_skip_enabled()` for groups where whitespace
    /// is significant (e.g., CDATA, raw strings).
    skip_enabled: bool,

    /// Pre-tokenize hooks: transform source text before lexing.
    /// Each hook is a function `String -> String`. Multiple hooks compose left-to-right.
    pre_tokenize_hooks: Vec<Box<dyn Fn(String) -> String>>,

    /// Post-tokenize hooks: transform token list after lexing.
    /// Each hook is a function `Vec<Token> -> Vec<Token>`. Multiple hooks compose left-to-right.
    #[allow(clippy::type_complexity)] // boxed hook-list type reads clearly with the doc above
    post_tokenize_hooks: Vec<Box<dyn Fn(Vec<Token>) -> Vec<Token>>>,

    /// Whether keyword matching is case-insensitive.
    ///
    /// When `true` (set by `# @case_insensitive true` in the grammar file),
    /// keywords are stored as uppercase strings in `keyword_set` and
    /// `reserved_set`. During NAME token matching, the token value is
    /// uppercased before the lookup, and if a keyword is found, the emitted
    /// token value is normalized to uppercase.
    ///
    /// This means `select`, `SELECT`, and `Select` all produce a KEYWORD
    /// token with value `"SELECT"` when `SELECT` is in the keyword list.
    case_insensitive: bool,

    // -----------------------------------------------------------------------
    // Extension fields: lookbehind, bracket depth, context keywords
    // -----------------------------------------------------------------------

    /// The most recently emitted token, for lookbehind in callbacks.
    ///
    /// Updated after each token push (including callback-emitted tokens).
    /// Reset to `None` on each `tokenize()` call. Exposed to callbacks
    /// via [`LexerContext::previous_token()`].
    last_emitted_token: Option<Rc<Token>>,

    /// Whether a line terminator has been consumed *as trivia* since the last
    /// emitted token. Set in [`GrammarLexer::try_skip`] when the skipped text
    /// contains `\n`/`\r`/U+2028/U+2029; read into the next token's
    /// [`TOKEN_PRECEDED_BY_NEWLINE`] flag and then cleared.
    ///
    /// Detecting it from *trivia* (not token start-line arithmetic) is what
    /// makes it correct across multi-line tokens: a `\n` inside a string or
    /// template literal is consumed by token matching, not `try_skip`, so it
    /// never sets this flag — the token *after* a multi-line template is only
    /// "preceded by a newline" if there is an actual line break between them.
    /// Languages with automatic semicolon insertion (JavaScript) rely on this.
    ///
    /// F11: a built-in `NEWLINE` token also sets it (for the token after the
    /// `NEWLINE`), so the answer is the same whether or not the parser keeps
    /// `NEWLINE` tokens.
    newline_before_next: bool,

    /// Whether *anything* has been consumed without becoming a token since
    /// the last emitted token: a skip match, built-in whitespace, a built-in
    /// `NEWLINE`, a suppressed token (F11). Read into the next token's
    /// [`TOKEN_PRECEDED_BY_SPACE`] flag and then cleared — exactly like
    /// `newline_before_next`, of which it is a superset.
    ///
    /// ```text
    /// f -1    `-` gets SPACE, `1` gets nothing   → Ruby command argument
    /// f - 1   `-` and `1` both get SPACE         → subtraction
    /// f-1     neither gets SPACE                 → subtraction
    /// ```
    space_before_next: bool,

    /// Per-type bracket nesting depth counters.
    ///
    /// Tracks `()`, `[]`, and `{}` independently. Updated after each
    /// token match in both standard and indentation modes. Exposed to
    /// callbacks via [`LexerContext::bracket_depth()`].
    bracket_depths: BracketDepths,

    /// Brace depths at which template literal substitutions (`${...}`) were opened.
    ///
    /// Each `${` in a template literal opens a JS expression context that ends at
    /// the matching `}`. We record the brace depth *at the time TEMPLATE_HEAD or
    /// TEMPLATE_MIDDLE was matched* so we can recognise when a subsequent `}` at
    /// that same depth should be tokenised as TEMPLATE_TAIL / TEMPLATE_MIDDLE
    /// rather than a plain RBRACE.
    ///
    /// This is necessary because F10 flat-mode transitions such as
    /// `on NAME -> set-mode div` fire inside the `${...}` expression and silently
    /// overwrite the active mode to "div" or "default", losing the information
    /// that we are still inside a template substitution.  Without this stack, a
    /// template like `` `${obj.name}` `` causes a LexerError because the closing
    /// `}` is consumed as RBRACE (in "div" mode) instead of TEMPLATE_TAIL.
    ///
    /// Invariant: the stack is empty outside any template literal.  It is pushed
    /// after TEMPLATE_HEAD or TEMPLATE_MIDDLE, and popped after TEMPLATE_TAIL.
    /// TEMPLATE_MIDDLE pops then pushes at the same depth (net no-op on depth).
    /// Nested templates push additional entries, one per open substitution level.
    template_entry_depths: PersistentStack<usize>,

    /// Context-sensitive keywords -- words that are keywords in some
    /// syntactic positions but identifiers in others.
    ///
    /// These are emitted as NAME tokens with the [`TOKEN_CONTEXT_KEYWORD`]
    /// flag set, leaving the final keyword-vs-identifier decision to the
    /// language-specific parser or callback.
    ///
    /// Examples: JavaScript's `async`, `await`, `yield`, `get`, `set`.
    context_keyword_set: HashSet<String>,
    /// Keywords that introduce Haskell-style layout contexts.
    layout_keyword_set: HashSet<String>,
    /// F10: declarative lexer mode transition table, cloned from the grammar.
    /// Empty means no transitions — the lexer never switches modes on its own
    /// (F04 behaviour). Consulted after each token is emitted; see
    /// [`apply_transitions`](GrammarLexer::apply_transitions).
    transitions: Vec<ModeTransition>,
    /// F10: the mode (active group) the lexer starts in and resets to.
    /// Resolved from `grammar.start_mode` (default `"default"`).
    start_mode: String,
    /// F10: groups that are *flat modes* (reached via `set-mode`) rather than
    /// *nested regions* (reached via `push`). A flat mode's own patterns are
    /// tried first, then the default group's patterns are inherited — so a JS
    /// `div` mode can override `SLASH`/`SLASH_EQUALS` ahead of `REGEX` without
    /// duplicating the whole grammar. Nested regions (XML `tag`/`cdata`) stay
    /// exclusive. Derived automatically from the transition table in `new`.
    inheriting_modes: HashSet<String>,
    /// F12: what scans found on the incremental path, built on its first
    /// use (after the pre-tokenize hooks). `None` for `tokenize()`, which
    /// never rewinds. See [`ScanCache`].
    scan_cache: Option<ScanCache>,
}

impl GrammarLexer<'static> {
    /// Like [`new`](GrammarLexer::new), but the lexer owns its source, so it
    /// borrows nothing and can be moved into a long-lived owner such as the
    /// `parser` crate's lazy token source (F12).
    pub fn new_owned(source: String, grammar: &TokenGrammar) -> Self {
        Self::from_cow(Cow::Owned(source), grammar)
    }
}

impl<'a> GrammarLexer<'a> {
    /// Create a new grammar-driven lexer for the given source code.
    ///
    /// Compiles all token definitions (including group definitions) into
    /// anchored regex patterns. The "default" group contains the top-level
    /// definitions; named groups come from `group NAME:` sections.
    pub fn new(source: &'a str, grammar: &TokenGrammar) -> Self {
        Self::from_cow(Cow::Borrowed(source), grammar)
    }

    /// Build the lexer from a [`Cow`] source: [`new`](Self::new) borrows,
    /// [`new_owned`](GrammarLexer::new_owned) owns.
    fn from_cow(source: Cow<'a, str>, grammar: &TokenGrammar) -> Self {
        let case_sensitive = grammar.case_sensitive;
        let case_insensitive = grammar.case_insensitive;

        // When case-insensitive mode is on, store all keywords as uppercase
        // so that lookups can be performed with value.to_uppercase(). This
        // way "select", "SELECT", and "Select" all match the same entry.
        let keyword_set: HashSet<String> = if case_insensitive {
            grammar.keywords.iter().map(|kw| kw.to_uppercase()).collect()
        } else {
            grammar.keywords.iter().cloned().collect()
        };
        let reserved_set: HashSet<String> = if case_insensitive {
            grammar.reserved_keywords.iter().map(|kw| kw.to_uppercase()).collect()
        } else {
            grammar.reserved_keywords.iter().cloned().collect()
        };
        let patterns = compile_patterns(&grammar.definitions, case_sensitive);
        let skip_patterns = compile_patterns(&grammar.skip_definitions, case_sensitive);
        let indent_mode = grammar.mode.as_deref() == Some("indentation");
        let layout_mode = grammar.mode.as_deref() == Some("layout");
        let escape_mode = grammar.escapes.clone();

        // --- Build per-group compiled patterns ---
        // The "default" group uses the top-level definitions. Named groups
        // use their own definitions from the grammar's `groups` map.
        let mut group_patterns: HashMap<String, Vec<CompiledPattern>> = HashMap::new();

        // Clone the default patterns for the "default" group entry.
        let default_compiled: Vec<CompiledPattern> = grammar
            .definitions
            .iter()
            .map(|defn| {
            let regex_str = if defn.is_regex {
                format!("^(?:{})", defn.pattern)
            } else {
                format!("^{}", regex::escape(&defn.pattern))
            };
                CompiledPattern {
                    name: defn.name.clone(),
                    pattern: RegexBuilder::new(&regex_str)
                        .case_insensitive(!case_sensitive)
                        .build()
                        .unwrap(),
                    alias: defn.alias.clone(),
                    guard: defn.guard,
                }
            })
            .collect();
        group_patterns.insert("default".to_string(), default_compiled);

        for (group_name, group) in &grammar.groups {
            let compiled = compile_patterns(&group.definitions, case_sensitive);
            group_patterns.insert(group_name.clone(), compiled);
        }

        // Build the set of valid group names for validation.
        let group_names: HashSet<String> = group_patterns.keys().cloned().collect();

        // Build the context keyword set from the grammar.
        // Context keywords are emitted as NAME tokens with TOKEN_CONTEXT_KEYWORD flag.
        let context_keyword_set: HashSet<String> = grammar
            .context_keywords
            .iter()
            .cloned()
            .collect();
        let layout_keyword_set: HashSet<String> = grammar
            .layout_keywords
            .iter()
            .cloned()
            .collect();

        // F10: the mode the lexer starts in. Defaults to "default" (the base
        // group). Validated upstream by `validate_token_grammar`; if a grammar
        // names a non-existent start mode we still fall back to "default" so
        // tokenization never panics on a malformed compiled artifact.
        let start_mode = match &grammar.start_mode {
            Some(m) if group_patterns.contains_key(m) || m == "default" => m.clone(),
            _ => "default".to_string(),
        };

        // F10: a group targeted by a `set-mode` action is a *flat mode* that
        // inherits the default patterns; a group targeted only by `push` is a
        // *nested region* that stays exclusive (F04). `push` targets win the
        // classification when a group is both (it is then treated as exclusive).
        let mut set_mode_targets: HashSet<String> = HashSet::new();
        let mut push_targets: HashSet<String> = HashSet::new();
        for rule in &grammar.transitions {
            for action in &rule.actions {
                match action {
                    TransitionAction::SetMode(m) => {
                        set_mode_targets.insert(m.clone());
                    }
                    TransitionAction::Push(g) => {
                        push_targets.insert(g.clone());
                    }
                    _ => {}
                }
            }
        }
        let inheriting_modes: HashSet<String> = set_mode_targets
            .into_iter()
            .filter(|m| m != "default" && !push_targets.contains(m))
            .collect();

        GrammarLexer {
            chars: source.chars().collect(),
            range_recorder: None,
            has_tokenized: false,
            incremental_id: None,
            stopped_at_lex_error: false,
            source,
            byte_pos: 0,
            char_pos: 0,
            line: 1,
            column: 1,
            keyword_set,
            reserved_set,
            patterns,
            skip_patterns,
            indent_mode,
            layout_mode,
            escape_mode,
            group_patterns,
            group_names,
            group_stack: PersistentStack::single(start_mode.clone()),
            on_token: None,
            skip_enabled: true,
            pre_tokenize_hooks: Vec::new(),
            post_tokenize_hooks: Vec::new(),
            case_insensitive,
            last_emitted_token: None,
            newline_before_next: false,
            space_before_next: false,
            bracket_depths: BracketDepths::default(),
            template_entry_depths: PersistentStack::new(),
            context_keyword_set,
            layout_keyword_set,
            transitions: grammar.transitions.clone(),
            start_mode,
            inheriting_modes,
            scan_cache: None,
        }
    }

    /// Register a callback that fires on every token match.
    ///
    /// The callback receives the matched token and a [`LexerContext`].
    /// It can use the context to push/pop groups, emit extra tokens,
    /// or suppress the current token.
    ///
    /// Only one callback can be registered. Pass `None` to clear.
    ///
    /// The callback is NOT invoked for:
    /// - Skip pattern matches (they produce no tokens)
    /// - Tokens emitted via `context.emit()` (prevents infinite loops)
    /// - The built-in NEWLINE token (standard mode). F10 declarative
    ///   transitions *do* fire on it — `on NEWLINE -> set-mode beg`.
    /// - The EOF token
    pub fn set_on_token(&mut self, callback: Option<OnTokenCallback>) {
        self.on_token = callback;
    }

    /// Register a text transform to run before tokenization.
    ///
    /// The hook receives the source string and returns a (possibly modified)
    /// source string. Multiple hooks compose left-to-right.
    pub fn add_pre_tokenize(&mut self, hook: Box<dyn Fn(String) -> String>) {
        self.pre_tokenize_hooks.push(hook);
    }

    /// Register a token transform to run after tokenization.
    ///
    /// The hook receives the full token list and returns a (possibly modified)
    /// token list. Multiple hooks compose left-to-right.
    pub fn add_post_tokenize(&mut self, hook: Box<dyn Fn(Vec<Token>) -> Vec<Token>>) {
        self.post_tokenize_hooks.push(hook);
    }

    // -----------------------------------------------------------------------
    // Cursor operations
    // -----------------------------------------------------------------------

    fn advance(&mut self) {
        if self.char_pos < self.chars.len() {
            let ch = self.chars[self.char_pos];
            if let Some(recorder) = self.range_recorder.as_mut() {
                recorder.cursor.advance(ch);
            }
            self.byte_pos += ch.len_utf8();
            self.char_pos += 1;
            if ch == '\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
    }

    fn advance_n(&mut self, n: usize) {
        for _ in 0..n {
            self.advance();
        }
    }

    #[allow(dead_code)]
    fn current_char(&self) -> Option<char> {
        self.chars.get(self.char_pos).copied()
    }

    // -----------------------------------------------------------------------
    // Token type resolution
    // -----------------------------------------------------------------------

    /// Resolve a grammar token name to a TokenType and optional string type name.
    ///
    /// Handles keyword promotion, reserved keyword rejection, alias resolution,
    /// and fallback to string-based type names for custom token types.
    fn resolve_token_type(
        &self,
        token_name: &str,
        alias: Option<&str>,
        value: &str,
    ) -> Result<(TokenType, Option<String>), LexerError> {
        // When case-insensitive mode is active, compare against the keyword
        // and reserved sets using the uppercased form of the value. The sets
        // were built with uppercase entries in GrammarLexer::new.
        let lookup_key: String;
        let lookup_value: &str = if self.case_insensitive {
            lookup_key = value.to_uppercase();
            &lookup_key
        } else {
            value
        };

        // Check reserved keywords first — if a NAME matches a reserved word,
        // that's an error.
        if token_name == "NAME" && self.reserved_set.contains(lookup_value) {
            return Err(LexerError {
                message: format!("Reserved keyword '{}' cannot be used as an identifier", value),
                line: self.line,
                column: self.column,
            });
        }

        // Keyword promotion: NAME tokens whose value is in the keyword set.
        // When case-insensitive, emit the normalized (uppercase) form so that
        // `select`, `SELECT`, and `Select` all produce the same token value.
        if token_name == "NAME" && self.keyword_set.contains(lookup_value) {
            return Ok((TokenType::Keyword, Some("KEYWORD".to_string())));
        }

        // Determine the effective type name (alias takes precedence).
        let effective_name = alias.unwrap_or(token_name);

        // Try to map to a known TokenType enum variant.
        let token_type = string_to_token_type(effective_name);

        // If string_to_token_type returned Name but the effective name is not
        // "NAME", it means we have a custom type — store it as type_name.
        if token_type == TokenType::Name && effective_name != "NAME" {
            Ok((token_type, Some(effective_name.to_string())))
        } else {
            Ok((token_type, None))
        }
    }

    // -----------------------------------------------------------------------
    // Quote detection helpers
    // -----------------------------------------------------------------------

    /// Check if a matched string starts and ends with matching quote characters.
    ///
    /// Handles both single-char quotes (`"..."`, `'...'`) and triple-char
    /// quotes (`"""..."""`, `'''...'''`) used by languages like TOML and Python.
    fn is_quoted(s: &str) -> bool {
        if s.len() >= 6 && (s.starts_with("\"\"\"") && s.ends_with("\"\"\"")
            || s.starts_with("'''") && s.ends_with("'''"))
        {
            return true;
        }
        if s.len() >= 2 {
            let first = s.as_bytes()[0];
            let last = s.as_bytes()[s.len() - 1];
            return (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'');
        }
        false
    }

    /// Return the number of quote characters on each side (1 or 3).
    fn quote_len(s: &str) -> usize {
        if s.len() >= 6 && (s.starts_with("\"\"\"") || s.starts_with("'''")) {
            3
        } else {
            1
        }
    }

    // -----------------------------------------------------------------------
    // Escape processing
    // -----------------------------------------------------------------------

    fn process_escapes(s: &str) -> String {
        let mut result = String::with_capacity(s.len());
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            if chars[i] == '\\' && i + 1 < chars.len() {
                let next = chars[i + 1];
                match next {
                    'n'  => result.push('\n'),
                    't'  => result.push('\t'),
                    'r'  => result.push('\r'),
                    '\\' => result.push('\\'),
                    '"'  => result.push('"'),
                    '\'' => result.push('\''),
                    other => result.push(other),
                }
                i += 2;
            } else {
                result.push(chars[i]);
                i += 1;
            }
        }

        result
    }

    // -----------------------------------------------------------------------
    // Skip pattern matching
    // -----------------------------------------------------------------------

    /// Try to match and consume a skip pattern at the current position.
    /// Returns true if something was skipped.
    fn try_skip(&mut self) -> bool {
        let matched: Option<(usize, bool)> = self.skip_len().map(|len| {
            let s = &self.source[self.byte_pos..self.byte_pos + len];
            let has_line_terminator = s.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
            (s.chars().count(), has_line_terminator)
        });
        match matched {
            Some((char_count, has_line_terminator)) => {
                // Record that a line terminator preceded the next token (ASI).
                if has_line_terminator {
                    self.newline_before_next = true;
                }
                // Any skipped trivia separates the next token from the last.
                self.space_before_next = true;
                self.advance_n(char_count);
                true
            }
            None => false,
        }
    }

    /// The length in bytes of the first skip pattern that matches here,
    /// from the F12 scan cache when there is one.
    fn skip_len(&mut self) -> Option<usize> {
        let at = self.byte_pos;
        if let Some(&len) = self.scan_cache.as_ref().and_then(|c| c.skips.get(&at)) {
            return len;
        }
        let len = self.scan_skip();
        if let Some(cache) = &mut self.scan_cache {
            cache.skips.insert(at, len);
        }
        len
    }

    /// Scan the skip patterns at the cursor (first match wins).
    fn scan_skip(&self) -> Option<usize> {
        let position = self.position_facts();
        let remaining = &self.source[self.byte_pos..];
        self.skip_patterns
            .iter()
            .filter(|p| position.allows(p.guard))
            .find_map(|p| search(p, remaining).map(|m| m.len()))
    }

    // -----------------------------------------------------------------------
    // Gap flags (F11): what was consumed between two emitted tokens
    // -----------------------------------------------------------------------
    //
    // Two pending bits ride between tokens. Everything the lexer consumes
    // without emitting it sets them; the next emitted pattern token takes
    // them (as `TOKEN_PRECEDED_BY_SPACE` / `TOKEN_PRECEDED_BY_NEWLINE`) and
    // clears them:
    //
    //   consumed as trivia                      space  newline
    //   --------------------------------------  -----  -------
    //   skip match without a line terminator      x
    //   skip match with one (`/* ⏎ */`, `\n`)     x       x
    //   built-in ' ' / '\t'                       x
    //   built-in '\r' (a line terminator)         x       x
    //   built-in NEWLINE token (for the next)     x       x
    //   suppressed token                          x    if its text has one

    /// Record a character skipped by the built-in whitespace rule (used when
    /// a grammar has no `skip:` patterns, and always in indentation mode).
    fn note_builtin_whitespace(&mut self, ch: char) {
        self.space_before_next = true;
        if ch == '\r' {
            self.newline_before_next = true;
        }
    }

    /// Record that a built-in `NEWLINE` token (or a newline swallowed inside
    /// brackets in indentation mode) separates the next token from the last.
    fn note_builtin_newline(&mut self) {
        self.space_before_next = true;
        self.newline_before_next = true;
    }

    /// Return the pending gap bits as token flags, clearing them.
    fn take_gap_flags(&mut self) -> u32 {
        let mut bits = 0;
        if self.newline_before_next {
            bits |= TOKEN_PRECEDED_BY_NEWLINE;
        }
        if self.space_before_next {
            bits |= TOKEN_PRECEDED_BY_SPACE;
        }
        self.newline_before_next = false;
        self.space_before_next = false;
        bits
    }

    /// A token was matched but suppressed: give its gap back, plus the token
    /// itself, which is now trivia for whatever is emitted next.
    fn restore_gap_flags(&mut self, gap_bits: u32, suppressed_text: &str) {
        self.space_before_next = true;
        if gap_bits & TOKEN_PRECEDED_BY_NEWLINE != 0
            || suppressed_text.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
        {
            self.newline_before_next = true;
        }
    }

    /// Try to match a token pattern at the current position using the
    /// default group's patterns. Used by indentation mode (which does
    /// not support group switching).
    ///
    /// Returns `(name, alias, matched_text)` or `None`.
    fn try_match_token(&self) -> Option<(String, Option<String>, String)> {
        let position = self.position_facts();
        let remaining = &self.source[self.byte_pos..];
        for p in &self.patterns {
            if !position.allows(p.guard) {
                continue;
            }
            if let Some(m) = search(p, remaining) {
                return Some((
                    p.name.clone(),
                    p.alias.clone(),
                    m.as_str().to_string(),
                ));
            }
        }
        None
    }

    /// Try to match a token pattern from a specific named group.
    ///
    /// Tries each compiled pattern in the named group in priority order
    /// (first match wins). Falls back to the default patterns if the
    /// group name is not found (defensive, should not happen in practice).
    ///
    /// Returns `(name, alias, matched_text)` or `None`.
    fn try_match_token_in_group(&self, group_name: &str) -> Option<(String, Option<String>, String)> {
        self.scan_group(group_name).map(|hit| self.pattern_hit_token(group_name, hit))
    }

    /// Which pattern of `group_name` matches at the cursor, and how long
    /// the match is. Tries the group's own patterns in priority order
    /// (first match wins), falling back to the default patterns if the
    /// group name is not found (defensive, should not happen in practice).
    fn scan_group(&self, group_name: &str) -> Option<PatternHit> {
        let position = self.position_facts();
        let remaining = &self.source[self.byte_pos..];
        let patterns = match self.group_patterns.get(group_name) {
            Some(p) => p,
            None => &self.patterns, // fallback to default
        };
        for (index, p) in patterns.iter().enumerate() {
            if !position.allows(p.guard) {
                continue;
            }
            if let Some(m) = search(p, remaining) {
                return Some(PatternHit { inherited: false, index, len: m.len() });
            }
        }
        // F10: a flat mode (set-mode target) inherits the default patterns —
        // its own patterns above take priority, the rest fall through here.
        // Nested regions (push targets) are NOT in `inheriting_modes` and so
        // remain exclusive, preserving F04 semantics for XML-style grammars.
        if group_name != "default" && self.inheriting_modes.contains(group_name) {
            for (index, p) in self.patterns.iter().enumerate() {
                if !position.allows(p.guard) {
                    continue;
                }
                if let Some(m) = search(p, remaining) {
                    return Some(PatternHit { inherited: true, index, len: m.len() });
                }
            }
        }
        None
    }

    /// `(name, alias, matched_text)` for a hit [`scan_group`](Self::scan_group)
    /// found at the cursor.
    fn pattern_hit_token(&self, group_name: &str, hit: PatternHit) -> (String, Option<String>, String) {
        let patterns = if hit.inherited {
            &self.patterns
        } else {
            self.group_patterns.get(group_name).unwrap_or(&self.patterns)
        };
        let p = &patterns[hit.index];
        let matched = &self.source[self.byte_pos..self.byte_pos + hit.len];
        (p.name.clone(), p.alias.clone(), matched.to_string())
    }

    /// [`try_match_token_in_group`](Self::try_match_token_in_group) through
    /// the F12 scan cache when there is one (the incremental path). Every
    /// scan on that path goes through the cache, a group the grammar does
    /// not define included.
    fn match_token_in_group(&mut self, group_name: &str) -> Option<(String, Option<String>, String)> {
        let Some(cache) = &self.scan_cache else { return self.try_match_token_in_group(group_name) };
        let key = (self.byte_pos, self.scan_list_id(cache, group_name));
        let cached = self.scan_cache.as_ref().and_then(|c| c.tokens.get(&key).copied());
        let hit = match cached {
            Some(hit) => hit,
            None => {
                let hit = self.scan_group(group_name);
                if let Some(cache) = &mut self.scan_cache {
                    cache.tokens.insert(key, hit);
                }
                hit
            }
        };
        hit.map(|hit| self.pattern_hit_token(group_name, hit))
    }

    /// The cache id of the pattern list [`scan_group`](Self::scan_group)
    /// tries for `group_name`.
    ///
    /// A defined group has its own id. A name the grammar does not define
    /// still reaches the lexer -- the template-substitution override picks
    /// `template` / `template_div` whenever a `TEMPLATE_HEAD` token was
    /// seen, and `parse_token_grammar` accepts a `push` or `set-mode` to an
    /// undeclared mode -- and `scan_group` then tries the default patterns,
    /// and tries them again (the F10 inherited pass) if the name is a flat
    /// mode. Those two facts are all that decide its result, so every
    /// undefined name shares one of two reserved ids:
    ///
    /// ```text
    ///   name               patterns tried                 id
    ///   defined group      its own (+ default if flat)    its index
    ///   undefined, flat    default, then default again    UNDEFINED_FLAT_GROUP
    ///   undefined          default                        UNDEFINED_GROUP
    /// ```
    ///
    /// Without these, an undefined name was scanned afresh on every rewind:
    /// the quadratic re-lexing the cache exists to prevent.
    fn scan_list_id(&self, cache: &ScanCache, group_name: &str) -> u32 {
        match cache.group_ids.get(group_name) {
            Some(&id) => id,
            None if self.inheriting_modes.contains(group_name) => UNDEFINED_FLAT_GROUP,
            None => UNDEFINED_GROUP,
        }
    }

    // -----------------------------------------------------------------------
    // LANG84 E1: where the cursor is
    // -----------------------------------------------------------------------

    /// The two position facts E1 guards read, for the current cursor.
    ///
    /// "Line start" is offset 0 or "the previous character is `\n`". That is
    /// one array read, and it is the same no matter which rule consumed the
    /// previous text (a token, a skip pattern, the built-in `NEWLINE`, or the
    /// built-in whitespace rule) — everything before the cursor has been
    /// consumed. `\r\n` ends in `\n`, so it counts; a lone `\r` does not,
    /// which matches how the lexer counts lines.
    fn position_facts(&self) -> PositionFacts {
        PositionFacts {
            input_start: self.char_pos == 0,
            line_start: self.char_pos == 0 || self.chars[self.char_pos - 1] == '\n',
        }
    }

    // -----------------------------------------------------------------------
    // F10: declarative mode transitions
    // -----------------------------------------------------------------------

    /// The name used to match a token against transition rules (F10).
    ///
    /// Token identity in a `.tokens` grammar is UPPER_SNAKE (e.g. `NAME`,
    /// `SLASH`, `RPAREN`). Custom token names that don't map to a built-in
    /// `TokenType` are carried verbatim in `type_name` (and `KEYWORD` for
    /// promoted keywords), so those are returned directly. Tokens whose name
    /// *does* map to a built-in `TokenType` carry `type_name == None` and only
    /// the enum — so we invert [`string_to_token_type`] to recover the grammar
    /// name. Anything unrecognised returns `""` and matches no rule.
    fn transition_key(token: &Token) -> &str {
        if let Some(name) = token.type_name.as_deref() {
            return name;
        }
        match token.type_ {
            TokenType::Name => "NAME",
            TokenType::Number => "NUMBER",
            TokenType::String => "STRING",
            TokenType::Keyword => "KEYWORD",
            TokenType::Plus => "PLUS",
            TokenType::Minus => "MINUS",
            TokenType::Star => "STAR",
            TokenType::Slash => "SLASH",
            TokenType::Equals => "EQUALS",
            TokenType::EqualsEquals => "EQUALS_EQUALS",
            TokenType::LParen => "LPAREN",
            TokenType::RParen => "RPAREN",
            TokenType::Comma => "COMMA",
            TokenType::Colon => "COLON",
            TokenType::Semicolon => "SEMICOLON",
            TokenType::LBrace => "LBRACE",
            TokenType::RBrace => "RBRACE",
            TokenType::LBracket => "LBRACKET",
            TokenType::RBracket => "RBRACKET",
            TokenType::Dot => "DOT",
            TokenType::Bang => "BANG",
            TokenType::Newline => "NEWLINE",
            TokenType::Indent => "INDENT",
            TokenType::Dedent => "DEDENT",
            TokenType::Eof => "EOF",
        }
    }

    /// Whether `token` carries the F11 space-before flag.
    fn has_space_before(token: &Token) -> bool {
        token.flags.unwrap_or(0) & TOKEN_PRECEDED_BY_SPACE != 0
    }

    /// Apply the declarative mode transition table after `token` is emitted (F10).
    ///
    /// The first rule whose trigger token, optional `in MODE` guard, and
    /// optional keyword-value guard all match wins; its actions mutate the
    /// active-mode register (top of `group_stack`) and/or the skip flag:
    ///
    /// - `SetMode(m)` — replace the active mode in place (flat toggle, no depth
    ///   change). This is how regex-vs-division position is tracked.
    /// - `Push(g)` / `Pop` — F04 nested-region save/restore (templates).
    /// - `EnableSkip` / `DisableSkip` — toggle `skip_enabled`.
    ///
    /// No-op when the table is empty (F04 behaviour).
    ///
    /// LANG84 E8 adds two things:
    ///
    /// - a rule's `if` conditions, read from `facts` (computed by the caller,
    ///   who knows where the token started and what follows it), must all
    ///   hold, or the rule is skipped like one whose `in MODE` guard fails;
    /// - the `Refuse` action stops lexing with an error at the token.
    fn apply_transitions(&mut self, token: &Token, facts: TokenFacts) -> Result<(), LexerError> {
        if self.transitions.is_empty() {
            return Ok(());
        }
        let key = Self::transition_key(token);
        let active = self
            .group_stack
            .last()
            .map(|s| s.as_str())
            .unwrap_or("default")
            .to_string();

        // Find the first matching rule, cloning its actions so the immutable
        // borrow of `self.transitions` ends before we mutate `self.group_stack`.
        let mut matched: Option<Vec<TransitionAction>> = None;
        for rule in &self.transitions {
            if !rule.on_tokens.iter().any(|t| t == key) {
                continue;
            }
            if let Some(m) = &rule.in_mode {
                if m != &active {
                    continue;
                }
            }
            if let Some(v) = &rule.on_value {
                if v != &token.value {
                    continue;
                }
            }
            if !rule.conditions.iter().all(|c| facts.holds(*c)) {
                continue;
            }
            matched = Some(rule.actions.clone());
            break;
        }

        if let Some(actions) = matched {
            for action in actions {
                match action {
                    TransitionAction::SetMode(m) => {
                        self.group_stack.replace_top(m);
                    }
                    TransitionAction::Push(g) => self.group_stack.push(g),
                    TransitionAction::Pop => {
                        if self.group_stack.len() > 1 {
                            self.group_stack.pop();
                        }
                    }
                    TransitionAction::EnableSkip => self.skip_enabled = true,
                    TransitionAction::DisableSkip => self.skip_enabled = false,
                    TransitionAction::Refuse => {
                        return Err(LexerError {
                            message: format!(
                                "token {} ({:?}) is not supported in mode '{}' by this grammar",
                                key, token.value, active
                            ),
                            line: token.line,
                            column: token.column,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Main tokenization — standard mode
    // -----------------------------------------------------------------------

    /// Tokenize the whole source in standard mode: step until the cursor
    /// reaches the end, then append EOF.
    ///
    /// The per-token work lives in [`standard_step`](Self::standard_step), so
    /// F12's [`next_token_in_mode`](Self::next_token_in_mode) runs exactly
    /// this code and the two can never disagree. They differ only in what a
    /// step that matches nothing means: here it is fatal.
    fn tokenize_standard(&mut self) -> Result<Vec<Token>, LexicalError> {
        let mut tokens = Vec::new();

        while self.char_pos < self.chars.len() {
            match self.standard_step(None, &mut tokens)? {
                StandardStep::Advanced => {}
                // Nothing was consumed, so the cursor is still on the culprit.
                StandardStep::Unmatched => {
                    return Err(LexerError {
                        message: format!("Unexpected sequence {:?}", self.chars[self.char_pos]),
                        line: self.line,
                        column: self.column,
                    }
                    .into());
                }
                StandardStep::Reserved { error, .. } => return Err(error.into()),
            }
        }

        let eof_start = self.prepare_range_piece()?;
        self.finish_range_piece(eof_start, LexicalPieceKind::Eof(tokens.len()));
        tokens.push(Token { cv: None,
            type_: TokenType::Eof,
            value: String::new(),
            line: self.line,
            column: self.column,
            type_name: None, flags: None,
        });

        // Reset group stack, template depth stack, and skip_enabled for reuse.
        // F10: reset to the configured start mode, not the bare "default".
        self.group_stack = PersistentStack::single(self.start_mode.clone());
        self.template_entry_depths.clear();
        self.skip_enabled = true;
        self.take_gap_flags();

        Ok(tokens)
    }

    /// Lex from the cursor (which must not be at the end) until one thing is
    /// consumed: one skip match or whitespace character, the built-in
    /// `NEWLINE`, or one matched token, which is pushed onto `tokens` (with
    /// whatever an on-token callback emits, or nothing if it suppresses it).
    ///
    /// `mode`, when given, replaces the active group for the token matched
    /// in this step (F12); `None` is exactly the `tokenize()` behaviour.
    ///
    /// When nothing matches, nothing is consumed and the step says why
    /// ([`StandardStep::Unmatched`], [`StandardStep::Reserved`]), so each
    /// caller picks its own policy: `tokenize()` fails, F12 defers.
    fn standard_step(
        &mut self,
        mode: Option<&str>,
        tokens: &mut Vec<Token>,
    ) -> Result<StandardStep, LexicalError> {
        let has_skip_patterns = !self.skip_patterns.is_empty();

        // Charge the prospective descriptor before matching owns raw/value text.
        let range_start = self.prepare_range_piece()?;
        let byte_start = self.byte_pos;
        let ch = self.chars[self.char_pos];

        // --- Skip patterns (grammar-defined) ---
        // When the grammar has skip patterns AND skip is enabled, they
        // take over whitespace handling. The callback can disable skip
        // processing for groups where whitespace is significant (CDATA).
        if has_skip_patterns {
            if self.skip_enabled && self.try_skip() {
                if range_start.is_some() && self.byte_pos == byte_start {
                    return Err(LexicalError::Invalid("zero-width skip match"));
                }
                self.finish_range_piece(range_start, LexicalPieceKind::Trivia);
                return Ok(StandardStep::Advanced);
            }
        } else {
            // --- Default whitespace skip ---
            // Without skip patterns, use hardcoded behavior: skip
            // spaces, tabs, carriage returns silently.
            if ch == ' ' || ch == '\t' || ch == '\r' {
                self.note_builtin_whitespace(ch);
                self.advance();
                self.finish_range_piece(range_start, LexicalPieceKind::Trivia);
                return Ok(StandardStep::Advanced);
            }
        }

        // --- Newlines ---
        //
        // A bare `\n` that survived the skip check above becomes the
        // engine's built-in NEWLINE token. It is checked *before* any
        // grammar pattern, so a `.tokens` file cannot intercept it by
        // declaring its own `NEWLINE = /\n/` — the built-in always wins.
        //
        // F10: the built-in NEWLINE is an *emitted* token like any other,
        // so it participates in the declarative transition table. That is
        // what lets a grammar say "a new line resets the lexical state":
        //
        //     transitions:
        //       on NEWLINE -> set-mode beg          (Ruby: EXPR_BEG)
        //       on NEWLINE in str -> pop            (guarded, push/pop)
        //
        // Semantics are identical to a declared token: first matching rule
        // wins, `in MODE` guards apply, and the new mode governs the NEXT
        // match. Rules only fire when they name `NEWLINE`, and
        // `apply_transitions` early-returns on an empty table, so grammars
        // without such a rule are byte-identical to before.
        //
        // Deliberately unchanged: NEWLINE is still not handed to the F04
        // `on_token` callback, does not update `last_emitted_token`
        // (lookbehind), and does not touch `bracket_depths`. Only the
        // declarative table sees it.
        if ch == '\n' {
            let newline = Token { cv: None,
                type_: TokenType::Newline,
                value: "\\n".to_string(),
                line: self.line,
                column: self.column,
                type_name: None, flags: None,
            };
            let facts = TokenFacts {
                // The gap is still pending: NEWLINE does not take it.
                space_before: self.space_before_next,
                line_start: self.position_facts().line_start,
                next_char: self.chars.get(self.char_pos + 1).copied(),
            };
            self.apply_transitions(&newline, facts)?;
            tokens.push(newline);
            self.advance();
            self.note_builtin_newline();
            self.finish_range_piece(range_start, LexicalPieceKind::Token(tokens.len() - 1));
            return Ok(StandardStep::Advanced);
        }

        // --- Try active group's token patterns (first match wins) ---
        // The active group is the top of the group stack. When no
        // groups are defined, this is always "default" (the top-level
        // definitions), preserving backward compatibility.
        //
        // Template-substitution override (gap-044b): F10 flat-mode
        // transitions like `on NAME -> set-mode div` can fire inside a
        // template `${...}` expression and overwrite the active mode to
        // "div" or "default", losing the template context.  When we are
        // inside at least one open template substitution AND the current
        // brace depth equals the depth recorded when that substitution
        // was opened, the `}` at this position MUST be TEMPLATE_TAIL or
        // TEMPLATE_MIDDLE rather than RBRACE.  We restore the template
        // group so those patterns take priority.
        let active_group = {
            let base = self.group_stack.last().cloned()
                .unwrap_or_else(|| "default".to_string());
            if let Some(&entry_depth) = self.template_entry_depths.last() {
                if self.bracket_depths.brace == entry_depth {
                    match base.as_str() {
                        "div"     => "template_div".to_string(),
                        "default" => "template".to_string(),
                        _         => base,
                    }
                } else {
                    base
                }
            } else {
                base
            }
        };
        // F12: an explicit mode replaces the active group for this one token,
        // the template override above included.
        let active_group = mode.map_or(active_group, str::to_string);
        // LANG84 E8: whether this token starts a line, read before the
        // cursor moves past it.
        let token_line_start = self.position_facts().line_start;
        if let Some((name, alias, matched)) = self.match_token_in_group(&active_group) {
            if range_start.is_some() && matched.is_empty() {
                return Err(LexicalError::Invalid("zero-width token match"));
            }
            let start_line = self.line;
            let start_col = self.column;

            let (token_type, type_name) =
                match self.resolve_token_type(&name, alias.as_deref(), &matched) {
                    Ok(resolved) => resolved,
                    // A reserved word. Nothing has been consumed; the caller
                    // decides whether that is fatal (`tokenize`) or one
                    // LEX_ERROR token for the whole word (F12).
                    Err(error) => {
                        return Ok(StandardStep::Reserved {
                            error,
                            matched_chars: matched.chars().count(),
                        });
                    }
                };

            // Accept the raw match and its end cursor before value processing.
            // Quote stripping, escape decoding and case normalization never
            // participate in source measurement.
            let char_count = matched.chars().count();
            self.advance_n(char_count);
            self.finish_range_piece(range_start, LexicalPieceKind::Token(tokens.len()));

            // For STRING tokens, strip quotes and process escapes.
            //
            // A token is considered a "string" if its effective name ends
            // with "STRING" (catches STRING, BASIC_STRING, LITERAL_STRING,
            // ML_BASIC_STRING, ML_LITERAL_STRING, etc.) AND its matched
            // text starts and ends with matching quote characters.
            //
            // When escape_mode is "none", we strip quotes but leave escape
            // sequences as raw text. This is used by grammars like CSS and
            // TOML where the semantic layer handles type-specific escape
            // processing (e.g., TOML has four string types with different
            // escape rules).
            let effective_name = alias.as_deref().unwrap_or(&name);
            let final_value = if effective_name.ends_with("STRING") && matched.len() >= 2
                && Self::is_quoted(&matched)
            {
                let quote_len = Self::quote_len(&matched);
                let inner = &matched[quote_len..matched.len() - quote_len];
                if self.escape_mode.as_deref() == Some("none") {
                    inner.to_string()
                } else {
                    Self::process_escapes(inner)
                }
            } else if self.case_insensitive && token_type == TokenType::Keyword {
                // In case-insensitive mode, normalize keyword values to
                // uppercase so that "select", "SELECT", and "Select" all
                // produce the same canonical token value ("SELECT").
                matched.to_uppercase()
            } else {
                matched.clone()
            };

            // Compute the token's flag bits.
            //
            // - TOKEN_CONTEXT_KEYWORD: a NAME token whose value appears in
            //   the grammar's `context_keywords:` section, so the parser
            //   knows it might be a keyword depending on syntactic context.
            // - TOKEN_PRECEDED_BY_NEWLINE: a line terminator was consumed as
            //   trivia since the previous token (tracked in `try_skip`).
            //   Read here and cleared, so it reflects only the gap between
            //   the previous token and this one. Used for ASI.
            let mut flag_bits = 0u32;
            if (token_type == TokenType::Name || type_name.as_deref() == Some("NAME"))
                && self.context_keyword_set.contains(&final_value)
            {
                flag_bits |= TOKEN_CONTEXT_KEYWORD;
            }
            // - TOKEN_PRECEDED_BY_SPACE (F11): any trivia at all was
            //   consumed since the previous token. Same read-and-clear.
            let gap_bits = self.take_gap_flags();
            flag_bits |= gap_bits;
            let flags = if flag_bits == 0 { None } else { Some(flag_bits) };

            let token = Token { cv: None,
                type_: token_type,
                value: final_value,
                line: start_line,
                column: start_col,
                type_name,
                flags,
            };

            // --- Invoke on-token callback ---
            // The callback can push/pop groups, emit extra tokens,
            // suppress the current token, or toggle skip processing.
            // Emitted tokens do NOT re-trigger the callback.
            if self.on_token.is_some() {
                // Build a LexerContext for the callback. We need to
                // temporarily take the callback out of self to satisfy
                // the borrow checker (callback borrows token, which
                // would conflict with &mut self).
                let mut ctx = LexerContext {
                    group_names: &self.group_names,
                    group_stack: &self.group_stack,
                    source: &self.source,
                    pos_after_token: self.byte_pos,
                    actions: Vec::new(),
                    suppressed: false,
                    previous_token: self.last_emitted_token.as_deref(),
                    bracket_depths: self.bracket_depths.clone(),
                    current_token_line: token.line,
                };

                // Take the callback out temporarily.
                let mut callback = self.on_token.take().unwrap();
                callback(&token, &mut ctx);
                // Put it back.
                self.on_token = Some(callback);

                // Consume the context: it borrows `last_emitted_token`,
                // which is reassigned below.
                let LexerContext {
                    actions: ctx_actions,
                    suppressed: ctx_suppressed,
                    ..
                } = ctx;

                // Apply suppression: if the callback suppressed this
                // token, don't add it to the output.
                //
                // F10: capture the (emitted) main token so the declarative
                // table can fire on IT after the callback's own actions —
                // not on a callback-synthetic Emit token.
                let main_token_for_trans = if ctx_suppressed {
                    None
                } else {
                    Some(token.clone())
                };
                if !ctx_suppressed {
                    self.bracket_depths.update(&token.value);
                    // Template-substitution depth tracking (gap-044b).
                    match name.as_str() {
                        "TEMPLATE_HEAD" | "TEMPLATE_MIDDLE" => {
                            self.template_entry_depths.push(self.bracket_depths.brace);
                        }
                        "TEMPLATE_TAIL" => {
                            self.template_entry_depths.pop();
                        }
                        _ => {}
                    }
                    self.last_emitted_token = Some(Rc::new(token.clone()));
                    tokens.push(token);
                }

                // F11: if the callback suppressed this token, its gap
                // still has to land somewhere. When the callback emits a
                // replacement (excel-lexer turns NAME into FUNCTION_NAME
                // this way), the first emitted token stands where the
                // suppressed one stood, so it inherits the gap. Only when
                // nothing replaces it does the suppressed text become
                // trivia for the next matched token (below).
                let mut unplaced_gap = if main_token_for_trans.is_none() {
                    Some(gap_bits)
                } else {
                    None
                };

                // Process actions in order.
                for action in ctx_actions {
                    match action {
                        ContextAction::Push(group_name) => {
                            self.group_stack.push(group_name);
                        }
                        ContextAction::Pop => {
                            if self.group_stack.len() > 1 {
                                self.group_stack.pop();
                            }
                        }
                        ContextAction::Emit(mut emitted_token) => {
                            if let Some(bits) = unplaced_gap.take() {
                                if bits != 0 {
                                    emitted_token.flags =
                                        Some(emitted_token.flags.unwrap_or(0) | bits);
                                }
                            }
                            self.bracket_depths.update(&emitted_token.value);
                            self.last_emitted_token = Some(Rc::new(emitted_token.clone()));
                            tokens.push(emitted_token);
                        }
                        ContextAction::Suppress => {
                            // Already handled above via ctx.suppressed
                        }
                        ContextAction::SetSkipEnabled(enabled) => {
                            self.skip_enabled = enabled;
                        }
                    }
                }

                // F11: a suppressed token that nothing replaced becomes
                // trivia for the next matched token — it separates it
                // from the previous one — and the gap before it is kept.
                if let Some(bits) = unplaced_gap {
                    self.restore_gap_flags(bits, &matched);
                }

                // F10: the declarative table is the default; a registered
                // callback runs first (above) and the table refines.
                if let Some(t) = main_token_for_trans {
                    let facts = TokenFacts {
                        space_before: Self::has_space_before(&t),
                        line_start: token_line_start,
                        next_char: self.chars.get(self.char_pos).copied(),
                    };
                    self.apply_transitions(&t, facts)?;
                }
            } else {
                self.bracket_depths.update(&token.value);
                // Template-substitution depth tracking (gap-044b): push the
                // current brace depth after TEMPLATE_HEAD/MIDDLE so the next
                // `}` at that depth is intercepted as TEMPLATE_TAIL/MIDDLE.
                match name.as_str() {
                    "TEMPLATE_HEAD" | "TEMPLATE_MIDDLE" => {
                        self.template_entry_depths.push(self.bracket_depths.brace);
                    }
                    "TEMPLATE_TAIL" => {
                        self.template_entry_depths.pop();
                    }
                    _ => {}
                }
                // F10: consult the declarative table before the token is
                // moved into `tokens`, so the new mode governs the NEXT match.
                let facts = TokenFacts {
                    space_before: Self::has_space_before(&token),
                    line_start: token_line_start,
                    next_char: self.chars.get(self.char_pos).copied(),
                };
                self.apply_transitions(&token, facts)?;
                self.last_emitted_token = Some(Rc::new(token.clone()));
                tokens.push(token);
            }
            return Ok(StandardStep::Advanced);
        }

        Ok(StandardStep::Unmatched)
    }

    // -----------------------------------------------------------------------
    // Main tokenization — indentation mode
    // -----------------------------------------------------------------------

    /// Tokenize with indentation tracking (Python/Starlark style).
    ///
    /// In indentation mode, the lexer:
    /// - Tracks an indent stack (starts at [0])
    /// - At each logical line start, counts leading spaces and emits
    ///   INDENT/DEDENT tokens as needed
    /// - Suppresses NEWLINE/INDENT/DEDENT inside brackets
    /// - Skips blank lines and recognized hash comments
    /// - Rejects tabs in leading indentation
    fn tokenize_indentation(&mut self) -> Result<Vec<Token>, LexerError> {
        let mut tokens = Vec::new();
        let mut indent_stack: Vec<usize> = vec![0];
        let mut bracket_depth: usize = 0;
        let mut at_line_start = true;

        while self.char_pos < self.chars.len() {
            // --- Line start: handle indentation ---
            if at_line_start && bracket_depth == 0 {
                at_line_start = false;

                // Count leading spaces (reject tabs).
                let mut spaces = 0;
                while self.char_pos < self.chars.len() {
                    let ch = self.chars[self.char_pos];
                    if ch == ' ' {
                        spaces += 1;
                        self.advance();
                    } else if ch == '\t' {
                        return Err(LexerError {
                            message: "Tabs are not allowed in indentation (use spaces)".to_string(),
                            line: self.line,
                            column: self.column,
                        });
                    } else {
                        break;
                    }
                }
                // F11: indentation is trivia before the line's first token.
                if spaces > 0 {
                    self.space_before_next = true;
                }

                // A leading hash only takes the trivia path when the
                // grammar actually consumes it. Otherwise leave the hash
                // for normal indentation and token matching.
                let is_blank_or_comment = match self.chars.get(self.char_pos).copied() {
                    None | Some('\n' | '\r') => {
                        self.try_skip();
                        true
                    }
                    Some('#') => {
                        let start = self.char_pos;
                        let skipped = self.try_skip();
                        if skipped && self.char_pos == start {
                            return Err(LexerError {
                                message: "Zero-width skip match in indentation".to_string(),
                                line: self.line,
                                column: self.column,
                            });
                        }
                        skipped
                    }
                    _ => false,
                };

                // Consume blank/comment lines without emitting NEWLINE.
                if is_blank_or_comment {
                    // Consume the newline if present.
                    if self.char_pos < self.chars.len() {
                        let ch = self.chars[self.char_pos];
                        if ch == '\n' || ch == '\r' {
                            self.note_builtin_newline();
                        }
                        if ch == '\n' {
                            self.advance();
                        } else if ch == '\r' {
                            self.advance();
                            if self.char_pos < self.chars.len() && self.chars[self.char_pos] == '\n' {
                                self.advance();
                            }
                        }
                    }
                    at_line_start = true;
                    continue;
                }

                // Compare indentation with the current stack top.
                let current_indent = *indent_stack.last().unwrap();
                let indent_line = self.line;
                let indent_col = self.column;

                if spaces > current_indent {
                    indent_stack.push(spaces);
                    tokens.push(Token { cv: None,
                        type_: TokenType::Indent,
                        value: String::new(),
                        line: indent_line,
                        column: indent_col,
                        type_name: None, flags: None,
                    });
                } else if spaces < current_indent {
                    // Emit DEDENT for each level we're leaving.
                    while indent_stack.len() > 1 && *indent_stack.last().unwrap() > spaces {
                        indent_stack.pop();
                        tokens.push(Token { cv: None,
                            type_: TokenType::Dedent,
                            value: String::new(),
                            line: indent_line,
                            column: indent_col,
                            type_name: None, flags: None,
                        });
                    }
                    // Check that we landed on a valid indentation level.
                    if *indent_stack.last().unwrap() != spaces {
                        return Err(LexerError {
                            message: "Indentation does not match any outer level".to_string(),
                            line: indent_line,
                            column: indent_col,
                        });
                    }
                }
                // If spaces == current_indent, no INDENT/DEDENT needed.

                continue;
            }

            let ch = self.chars[self.char_pos];

            // --- Skip whitespace (not newlines) ---
            if ch == ' ' || ch == '\t' || ch == '\r' {
                self.note_builtin_whitespace(ch);
                self.advance();
                continue;
            }

            // --- Try skip patterns ---
            if self.try_skip() {
                continue;
            }

            // --- Newlines ---
            if ch == '\n' {
                if bracket_depth == 0 {
                    tokens.push(Token { cv: None,
                        type_: TokenType::Newline,
                        value: "\\n".to_string(),
                        line: self.line,
                        column: self.column,
                        type_name: None, flags: None,
                    });
                    at_line_start = true;
                }
                self.advance();
                // F11: whether emitted or swallowed inside brackets, the
                // newline separates the next token from the previous one.
                self.note_builtin_newline();
                continue;
            }

            // --- Try each pattern ---
            if let Some((name, alias, matched)) = self.try_match_token() {
                let start_line = self.line;
                let start_col = self.column;
                // Emitting an empty token would grow the output without
                // consuming input, so reject it before building the token.
                if matched.is_empty() {
                    return Err(LexerError {
                        message: "Zero-width token match in indentation".to_string(),
                        line: start_line,
                        column: start_col,
                    });
                }

                let (token_type, type_name) = self.resolve_token_type(
                    &name,
                    alias.as_deref(),
                    &matched,
                )?;

                // Track bracket depth.
                match matched.as_str() {
                    "(" | "[" | "{" => bracket_depth += 1,
                    ")" | "]" | "}" => {
                        bracket_depth = bracket_depth.saturating_sub(1);
                    }
                    _ => {}
                }

                let effective_name = alias.as_deref().unwrap_or(&name);
                let final_value = if effective_name.ends_with("STRING") && matched.len() >= 2
                    && Self::is_quoted(&matched)
                {
                    let quote_len = Self::quote_len(&matched);
                    let inner = &matched[quote_len..matched.len() - quote_len];
                    if self.escape_mode.as_deref() == Some("none") {
                        inner.to_string()
                    } else {
                        Self::process_escapes(inner)
                    }
                } else if self.case_insensitive && token_type == TokenType::Keyword {
                    // In case-insensitive mode, normalize keyword values to
                    // uppercase so that "select", "SELECT", and "Select" all
                    // produce the same canonical token value ("SELECT").
                    matched.to_uppercase()
                } else {
                    matched.clone()
                };

                // F11: the same gap flags as standard mode.
                let gap_bits = self.take_gap_flags();
                tokens.push(Token { cv: None,
                    type_: token_type,
                    value: final_value,
                    line: start_line,
                    column: start_col,
                    type_name,
                    flags: if gap_bits == 0 { None } else { Some(gap_bits) },
                });

                let char_count = matched.chars().count();
                self.advance_n(char_count);
                continue;
            }

            return Err(LexerError {
                message: format!("Unexpected sequence {:?}", ch),
                line: self.line,
                column: self.column,
            });
        }

        // At EOF: emit remaining DEDENTs.
        if bracket_depth == 0 {
            // Emit a final NEWLINE if the last token isn't one.
            let need_newline = tokens.last().is_some_and(|t| t.type_ != TokenType::Newline);
            if need_newline {
                tokens.push(Token { cv: None,
                    type_: TokenType::Newline,
                    value: "\\n".to_string(),
                    line: self.line,
                    column: self.column,
                    type_name: None, flags: None,
                });
            }

            while indent_stack.len() > 1 {
                indent_stack.pop();
                tokens.push(Token { cv: None,
                    type_: TokenType::Dedent,
                    value: String::new(),
                    line: self.line,
                    column: self.column,
                    type_name: None, flags: None,
                });
            }
        }

        tokens.push(Token { cv: None,
            type_: TokenType::Eof,
            value: String::new(),
            line: self.line,
            column: self.column,
            type_name: None, flags: None,
        });
        self.take_gap_flags();

        Ok(tokens)
    }

    fn tokenize_layout(&mut self) -> Result<Vec<Token>, LexerError> {
        let tokens = self.tokenize_standard().map_err(LexicalError::into_lexer_error)?;
        Ok(self.apply_layout(tokens))
    }

    fn apply_layout(&self, tokens: Vec<Token>) -> Vec<Token> {
        let mut result = Vec::with_capacity(tokens.len());
        let mut layout_stack: Vec<usize> = Vec::new();
        let mut pending_layouts = 0usize;
        let mut suppress_depth = 0usize;

        for index in 0..tokens.len() {
            let token = tokens[index].clone();
            let type_name = token.type_name.as_deref().unwrap_or(match token.type_ {
                TokenType::Newline => "NEWLINE",
                TokenType::Eof => "EOF",
                _ => "",
            });

            if type_name == "NEWLINE" {
                result.push(token.clone());
                if suppress_depth == 0 {
                    if let Some(next_token) = self.next_layout_token(&tokens, index + 1) {
                        while !layout_stack.is_empty() && next_token.column < *layout_stack.last().unwrap() {
                            result.push(self.virtual_layout_token("VIRTUAL_RBRACE", "}", next_token));
                            layout_stack.pop();
                        }

                        let next_type = next_token.type_name.as_deref().unwrap_or(match next_token.type_ {
                            TokenType::Newline => "NEWLINE",
                            TokenType::Eof => "EOF",
                            _ => "",
                        });
                        if !layout_stack.is_empty()
                            && next_type != "EOF"
                            && next_token.value != "}"
                            && next_token.column == *layout_stack.last().unwrap()
                        {
                            result.push(self.virtual_layout_token("VIRTUAL_SEMICOLON", ";", next_token));
                        }
                    }
                }
                continue;
            }

            if type_name == "EOF" {
                while !layout_stack.is_empty() {
                    result.push(self.virtual_layout_token("VIRTUAL_RBRACE", "}", &token));
                    layout_stack.pop();
                }
                result.push(token);
                continue;
            }

            if pending_layouts > 0 {
                if token.value == "{" {
                    pending_layouts -= 1;
                } else {
                    for _ in 0..pending_layouts {
                        layout_stack.push(token.column);
                        result.push(self.virtual_layout_token("VIRTUAL_LBRACE", "{", &token));
                    }
                    pending_layouts = 0;
                }
            }

            result.push(token.clone());

            if !token
                .type_name
                .as_deref()
                .unwrap_or("")
                .starts_with("VIRTUAL_")
            {
                match token.value.as_str() {
                    "(" | "[" | "{" => suppress_depth += 1,
                    ")" | "]" | "}" => {
                        suppress_depth = suppress_depth.saturating_sub(1);
                    }
                    _ => {}
                }
            }

            if self.is_layout_keyword(&token) {
                pending_layouts += 1;
            }
        }

        result
    }

    fn next_layout_token<'b>(&self, tokens: &'b [Token], start_index: usize) -> Option<&'b Token> {
        tokens[start_index..]
            .iter()
            .find(|token| {
                let type_name = token.type_name.as_deref().unwrap_or(match token.type_ {
                    TokenType::Newline => "NEWLINE",
                    TokenType::Eof => "EOF",
                    _ => "",
                });
                type_name != "NEWLINE"
            })
    }

    fn virtual_layout_token(&self, type_name: &str, value: &str, anchor: &Token) -> Token {
        Token { cv: None,
            type_: TokenType::Name,
            value: value.to_string(),
            line: anchor.line,
            column: anchor.column,
            type_name: Some(type_name.to_string()),
            flags: None,
        }
    }

    fn is_layout_keyword(&self, token: &Token) -> bool {
        if self.layout_keyword_set.is_empty() {
            return false;
        }
        self.layout_keyword_set.contains(&token.value)
            || self.layout_keyword_set.contains(&token.value.to_lowercase())
    }

    // -----------------------------------------------------------------------
    // Public API
    // -----------------------------------------------------------------------

    /// Capture exact standard-mode intervals after admitting source ownership.
    /// No Token field changes; the returned snapshot borrows this exact buffer.
    pub fn tokenize_source_with_ranges(
        source: &'a str,
        grammar: &TokenGrammar,
        limits: LexicalLimits,
    ) -> Result<LexicalSnapshot<'a>, LexicalError> {
        limits.admit_source(source.len())?;
        Self::new(source, grammar).tokenize_with_ranges(limits)
    }

    /// Capture with an existing fresh standard lexer. Constructor-owned source
    /// chars already exist; hooks/synthesis/reuse reject before any execution.
    pub fn tokenize_with_ranges(
        &mut self,
        limits: LexicalLimits,
    ) -> Result<LexicalSnapshot<'a>, LexicalError> {
        // F12: a lexer that has lexed one token at a time counts as reused.
        if self.has_tokenized || self.incremental_id.is_some() {
            return Err(LexicalError::Unsupported("lexer reuse"));
        }
        if self.indent_mode || self.layout_mode {
            return Err(LexicalError::Unsupported("indentation/layout synthesis"));
        }
        if self.on_token.is_some()
            || !self.pre_tokenize_hooks.is_empty()
            || !self.post_tokenize_hooks.is_empty()
        {
            return Err(LexicalError::Unsupported("callbacks or source/token hooks"));
        }
        let source = match self.source {
            Cow::Borrowed(source) => source,
            Cow::Owned(_) => return Err(LexicalError::Unsupported("transformed source")),
        };
        let recorder = RangeRecorder::new(source.len(), limits)?;
        self.has_tokenized = true;
        self.range_recorder = Some(recorder);
        let result = self.tokenize_standard();
        // Take/discard partial evidence even on failure. Nothing can export a
        // partial snapshot or restart this cursor with a fresh budget.
        let recorder = self
            .range_recorder
            .take()
            .expect("capture recorder installed");
        let tokens = result?;
        Ok(LexicalSnapshot {
            source,
            tokens,
            pieces: recorder.pieces,
        })
    }

    fn prepare_range_piece(&mut self) -> Result<Option<SourcePosition>, LexicalError> {
        self.range_recorder
            .as_mut()
            .map(RangeRecorder::prepare)
            .transpose()
    }
    fn finish_range_piece(&mut self, start: Option<SourcePosition>, kind: LexicalPieceKind) {
        if let (Some(recorder), Some(start)) = (self.range_recorder.as_mut(), start) {
            recorder.finish(start, kind);
        }
    }

    /// Tokenize the source code according to the grammar's patterns.
    ///
    /// Dispatches to either standard or indentation mode based on the
    /// grammar's mode directive.
    pub fn tokenize(&mut self) -> Result<Vec<Token>, LexerError> {
        // F12: one lexer, one way of lexing. tokenize() would apply the
        // pre-tokenize hooks a second time and lex from wherever
        // next_token_in_mode() stopped.
        if self.incremental_id.is_some() {
            return Err(self.incremental_error(TOKENIZE_AFTER_INCREMENTAL_MESSAGE.to_string()));
        }
        self.has_tokenized = true;
        // Stage 1: Pre-tokenize hooks transform the source text.
        self.apply_pre_tokenize_hooks();

        // Stage 2: Core tokenization.
        let mut tokens = if self.indent_mode {
            self.tokenize_indentation()?
        } else if self.layout_mode {
            self.tokenize_layout()?
        } else {
            self.tokenize_standard().map_err(LexicalError::into_lexer_error)?
        };

        // Stage 3: Post-tokenize hooks transform the token list.
        for hook in &self.post_tokenize_hooks {
            tokens = hook(tokens);
        }

        Ok(tokens)
    }

    /// Run the pre-tokenize hooks left to right on a copy of the source, then
    /// rebuild `chars` and `source` from the result. No hooks, no copy.
    fn apply_pre_tokenize_hooks(&mut self) {
        if self.pre_tokenize_hooks.is_empty() {
            return;
        }
        let mut source = self.source.clone().into_owned();
        for hook in &self.pre_tokenize_hooks {
            source = hook(source);
        }
        self.chars = source.chars().collect();
        self.source = Cow::Owned(source);
    }

    // -----------------------------------------------------------------------
    // F12: resumable, one-token-at-a-time lexing
    // -----------------------------------------------------------------------
    //
    // `tokenize()` lexes the whole file before the parser starts, so a wrong
    // first guess about a context-dependent token (is `/` a regex or a
    // division?) is baked into the stream. F12 lets the parser correct it:
    // its token source records a snapshot before each token, and when the
    // grammar expects a different reading it restores that snapshot and lexes
    // one token in another mode. The three pieces:
    //
    //   snapshot()                every bit of state the next token depends on
    //   restore(&s)               go back to it
    //   next_token_in_mode(mode)  lex exactly one token; `Some(mode)` replaces
    //                             the active group for that token only
    //
    //   source   a / b / c
    //            ^ snapshot s, next_token_in_mode(None)     -> NAME a
    //              ^ snapshot t, next_token_in_mode(None)   -> REGEX "/ b /" (guess)
    //            restore(&t), next_token_in_mode(Some("div")) -> SLASH "/"
    //
    // Each call runs `standard_step`, the very code `tokenize()` loops over,
    // until a token comes out, so pulling tokens until EOF gives exactly
    // `tokenize()`'s tokens, flags and all. The one difference is what a step
    // that matches nothing means. `tokenize()` fails; here the text becomes a
    // LEX_ERROR token (one `char`, or a whole reserved word), because a wrong
    // guess can run into text that only lexes under the right reading:
    // `/'/` read as division opens a string that never closes.
    //
    // A LEX_ERROR ends the stream. Every later call returns EOF, at the
    // position just after the LEX_ERROR, without scanning, until a restore():
    //
    //   ' \ ' \ ' \ …      LEX_ERROR "'"   EOF   EOF   EOF …
    //
    // No grammar rule may consume a LEX_ERROR (the parser refuses it), so a
    // parser never needs what follows one without restoring first. Lexing on
    // would also be quadratic: in `'\'\'\…` every failed STRING attempt scans
    // to the end of the source, and each LEX_ERROR moves on by one char.
    //
    // An error that is not about unmatched text (an E8 `refuse` transition,
    // a refusal below) is never deferred, and it leaves the lexer exactly as
    // it was before the call: asking again gives the same error rather than
    // the token after the refused one.
    //
    // Standard mode only. Indentation and layout modes, on-token callbacks
    // and post-tokenize hooks work on the whole stream, so these methods
    // refuse them rather than lex differently from `tokenize()`. One lexer
    // lexes one way: whichever of `tokenize()` and this API runs first, the
    // other refuses afterwards. Source ranges (`tokenize_with_ranges`) are
    // whole-stream too and refuse a lexer that has started here.
    //
    // Snapshots are O(1): the two stacks are persistent (shared, never
    // copied; see `persistent_stack`) and the lookbehind token is an `Rc`.
    //
    // There is no token cap: the crate's only limits (`LexicalLimits`) belong
    // to range capture, and `tokenize()` has none either. Each call consumes
    // at least one `char` before returning anything other than EOF (as long
    // as no pattern matches the empty string, which also hangs `tokenize()`).

    /// Record every piece of state the next token depends on (F12).
    /// Restoring it and lexing again gives the same tokens, because lexing is
    /// deterministic. O(1) in time and memory.
    ///
    /// # Errors
    ///
    /// The same refusals as [`next_token_in_mode`](Self::next_token_in_mode).
    pub fn snapshot(&mut self) -> Result<LexerSnapshot, LexerError> {
        let lexer_id = self.start_incremental()?;
        Ok(self.capture(lexer_id))
    }

    /// Characters (`char`s) of the source consumed so far: where the next
    /// token's leading trivia starts. Read-only, and it never moves
    /// backwards except through [`restore`](Self::restore). An F12 token
    /// source charges each token it lexes by how far this moves, so
    /// re-reading a token after a long comment costs what the lexer redid.
    pub fn offset(&self) -> usize {
        self.char_pos
    }

    /// Return to a state that [`snapshot`](Self::snapshot) recorded on this
    /// lexer. The snapshot is unchanged and can be restored again. Restoring
    /// a snapshot taken before a [`LEX_ERROR`] lexes on from there.
    ///
    /// # Errors
    ///
    /// [`FOREIGN_SNAPSHOT_MESSAGE`] when another lexer issued `snapshot`, and
    /// the same refusals as [`next_token_in_mode`](Self::next_token_in_mode).
    pub fn restore(&mut self, snapshot: &LexerSnapshot) -> Result<(), LexerError> {
        let lexer_id = self.start_incremental()?;
        if snapshot.lexer_id != lexer_id {
            return Err(self.incremental_error(FOREIGN_SNAPSHOT_MESSAGE.to_string()));
        }
        self.reinstate(snapshot);
        Ok(())
    }

    /// Lex exactly one token and return it (F12). At the end of the source,
    /// return EOF, and again on every later call.
    ///
    /// `mode`, if given, is the group used for this token instead of the
    /// active one (and instead of the template-substitution override). The
    /// F10 transitions then run as usual on the real group stack, so the
    /// override never leaks into the following tokens. `None` lexes exactly
    /// as [`tokenize`](Self::tokenize) does.
    ///
    /// Text that matches nothing is returned as a [`LEX_ERROR`] token rather
    /// than an error: one `char`, or the whole word for a reserved keyword.
    /// A LEX_ERROR ends the stream: every later call, in any mode, returns
    /// EOF at the position just after it, until [`restore`](Self::restore).
    ///
    /// The first call of this method, [`snapshot`](Self::snapshot) or
    /// [`restore`](Self::restore) applies the pre-tokenize hooks, once.
    ///
    /// # Errors
    ///
    /// On any error the lexer is left as it was before the call, so the
    /// same call fails the same way again.
    ///
    /// - [`INCREMENTAL_UNSUPPORTED_MESSAGE`]: indentation or layout mode, an
    ///   on-token callback, or post-tokenize hooks;
    /// - [`INCREMENTAL_AFTER_TOKENIZE_MESSAGE`]: `tokenize()` already ran;
    /// - [`UNKNOWN_MODE_MESSAGE`]: `mode` is not a group of this grammar;
    /// - a LANG84 E8 `refuse` transition, exactly as `tokenize()` reports it.
    pub fn next_token_in_mode(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
        let lexer_id = self.start_incremental()?;
        if let Some(mode) = mode {
            if !self.group_patterns.contains_key(mode) {
                return Err(self.incremental_error(format!("{UNKNOWN_MODE_MESSAGE} {mode:?}")));
            }
        }
        if self.stopped_at_lex_error {
            return Ok(self.eof_token());
        }
        // Fail closed: a refused token must not be stepped over by asking
        // again. The entry state is O(1) to take (persistent stacks, `Rc`).
        let entry = self.capture(lexer_id);
        let result = self.lex_one_token(mode);
        if result.is_err() {
            self.reinstate(&entry);
        }
        result
    }

    /// The body of [`next_token_in_mode`](Self::next_token_in_mode): step
    /// until a token comes out, a step matches nothing, or the source ends.
    fn lex_one_token(&mut self, mode: Option<&str>) -> Result<Token, LexerError> {
        let mut out = Vec::with_capacity(1);
        while self.char_pos < self.chars.len() {
            // No range recorder runs here, so only a `LexerError` can come back.
            match self
                .standard_step(mode, &mut out)
                .map_err(LexicalError::into_lexer_error)?
            {
                // Without a callback a step pushes at most one token; a step
                // that consumed trivia pushes none, so keep going.
                StandardStep::Advanced => {
                    if let Some(token) = out.pop() {
                        return Ok(token);
                    }
                }
                StandardStep::Unmatched => return Ok(self.lex_error_token(1)),
                // The whole word, so its tail never reads as a NAME of its own.
                StandardStep::Reserved { matched_chars, .. } => {
                    return Ok(self.lex_error_token(matched_chars.max(1)));
                }
            }
        }
        Ok(self.eof_token())
    }

    /// The EOF token at the cursor, as `tokenize()` builds it.
    fn eof_token(&self) -> Token {
        Token {
            cv: None,
            type_: TokenType::Eof,
            value: String::new(),
            line: self.line,
            column: self.column,
            type_name: None,
            flags: None,
        }
    }

    /// The state a snapshot holds, stamped with `lexer_id`. Every field is
    /// a copy, an `Rc` clone or a persistent-stack clone: O(1).
    fn capture(&self, lexer_id: u64) -> LexerSnapshot {
        LexerSnapshot {
            lexer_id,
            byte_pos: self.byte_pos,
            char_pos: self.char_pos,
            line: self.line,
            column: self.column,
            group_stack: self.group_stack.clone(),
            skip_enabled: self.skip_enabled,
            last_emitted_token: self.last_emitted_token.clone(),
            bracket_depths: self.bracket_depths.clone(),
            template_entry_depths: self.template_entry_depths.clone(),
            newline_before_next: self.newline_before_next,
            space_before_next: self.space_before_next,
            stopped_at_lex_error: self.stopped_at_lex_error,
        }
    }

    /// Put back the state `snapshot` holds (its owner already checked).
    fn reinstate(&mut self, snapshot: &LexerSnapshot) {
        self.byte_pos = snapshot.byte_pos;
        self.char_pos = snapshot.char_pos;
        self.line = snapshot.line;
        self.column = snapshot.column;
        self.group_stack = snapshot.group_stack.clone();
        self.skip_enabled = snapshot.skip_enabled;
        self.last_emitted_token = snapshot.last_emitted_token.clone();
        self.bracket_depths = snapshot.bracket_depths.clone();
        self.template_entry_depths = snapshot.template_entry_depths.clone();
        self.newline_before_next = snapshot.newline_before_next;
        self.space_before_next = snapshot.space_before_next;
        self.stopped_at_lex_error = snapshot.stopped_at_lex_error;
    }

    /// Refuse whole-stream configurations, then, on first use, apply the
    /// pre-tokenize hooks and take a lexer id. Returns the id.
    ///
    /// The configuration is checked on every call, because a callback or a
    /// post-tokenize hook can be registered after lexing started.
    fn start_incremental(&mut self) -> Result<u64, LexerError> {
        if self.indent_mode
            || self.layout_mode
            || self.on_token.is_some()
            || !self.post_tokenize_hooks.is_empty()
        {
            return Err(self.incremental_error(INCREMENTAL_UNSUPPORTED_MESSAGE.to_string()));
        }
        if let Some(id) = self.incremental_id {
            return Ok(id);
        }
        if self.has_tokenized {
            return Err(self.incremental_error(INCREMENTAL_AFTER_TOKENIZE_MESSAGE.to_string()));
        }
        // All hooks or none: they run on a copy that replaces the source only
        // once every hook has returned (a panicking hook leaves it as it was).
        self.apply_pre_tokenize_hooks();
        // The source is final now, so scans can be cached (see `ScanCache`).
        let group_ids = self.group_patterns.keys().zip(0u32..).map(|(g, i)| (g.clone(), i)).collect();
        self.scan_cache = Some(ScanCache { group_ids, tokens: HashMap::new(), skips: HashMap::new() });
        let id = NEXT_LEXER_ID.fetch_add(1, Ordering::Relaxed);
        self.incremental_id = Some(id);
        Ok(id)
    }

    /// A refusal from the F12 API, positioned at the cursor.
    fn incremental_error(&self, message: String) -> LexerError {
        LexerError {
            message,
            line: self.line,
            column: self.column,
        }
    }

    /// Consume `char_count` chars as one [`LEX_ERROR`] token and end the
    /// stream (later calls return EOF until a restore).
    ///
    /// It is emitted like any token (it takes the pending F11 gap flags and
    /// becomes the lookbehind token) but changes no bracket depth and fires
    /// no transition: it has no meaning to react to.
    fn lex_error_token(&mut self, char_count: usize) -> Token {
        let (line, column, start) = (self.line, self.column, self.byte_pos);
        self.advance_n(char_count);
        let gap_bits = self.take_gap_flags();
        let token = Token {
            cv: None,
            type_: TokenType::Name,
            value: self.source[start..self.byte_pos].to_string(),
            line,
            column,
            type_name: Some(LEX_ERROR.to_string()),
            flags: (gap_bits != 0).then_some(gap_bits),
        };
        self.last_emitted_token = Some(Rc::new(token.clone()));
        // The stream ends here; see the F12 block comment.
        self.stopped_at_lex_error = true;
        token
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use grammar_tools::token_grammar::{parse_token_grammar, validate_token_grammar};

    // -----------------------------------------------------------------------
    // Helper: build a Python-like grammar for testing
    // -----------------------------------------------------------------------

    fn python_grammar() -> TokenGrammar {
        parse_token_grammar(
            r#"
# Token definitions for a subset of Python
NAME          = /[a-zA-Z_][a-zA-Z0-9_]*/
NUMBER        = /[0-9]+/
STRING        = /"([^"\\]|\\.)*"/
EQUALS_EQUALS = "=="
EQUALS        = "="
PLUS          = "+"
MINUS         = "-"
STAR          = "*"
SLASH         = "/"
LPAREN        = "("
RPAREN        = ")"
COMMA         = ","
COLON         = ":"
SEMICOLON     = ";"
LBRACE        = "{"
RBRACE        = "}"
LBRACKET      = "["
RBRACKET      = "]"
DOT           = "."
BANG          = "!"
keywords:
  if
  else
  while
  def
  return
"#,
        )
        .unwrap()
    }

    fn tokenize(source: &str) -> Vec<Token> {
        let grammar = python_grammar();
        GrammarLexer::new(source, &grammar).tokenize().unwrap()
    }

    // -----------------------------------------------------------------------
    // Basic arithmetic
    // -----------------------------------------------------------------------

    #[test]
    fn test_math_expression() {
        let tokens = tokenize("x = 1 + 2 * 3");

        let expected = [(TokenType::Name, "x"),
            (TokenType::Equals, "="),
            (TokenType::Number, "1"),
            (TokenType::Plus, "+"),
            (TokenType::Number, "2"),
            (TokenType::Star, "*"),
            (TokenType::Number, "3"),
            (TokenType::Eof, "")];

        assert_eq!(tokens.len(), expected.len());
        for (i, (exp_type, exp_val)) in expected.iter().enumerate() {
            assert_eq!(tokens[i].type_, *exp_type, "token {} type mismatch", i);
            assert_eq!(tokens[i].value, *exp_val, "token {} value mismatch", i);
        }
    }

    // -----------------------------------------------------------------------
    // Keywords
    // -----------------------------------------------------------------------

    #[test]
    fn test_keyword_promotion() {
        let tokens = tokenize("if x == 5");
        assert_eq!(tokens[0].type_, TokenType::Keyword);
        assert_eq!(tokens[0].value, "if");
        assert_eq!(tokens[2].type_, TokenType::EqualsEquals);
    }

    #[test]
    fn test_non_keyword_is_name() {
        let tokens = tokenize("foo");
        assert_eq!(tokens[0].type_, TokenType::Name);
    }

    // -----------------------------------------------------------------------
    // String literals
    // -----------------------------------------------------------------------

    #[test]
    fn test_string_literal() {
        let tokens = tokenize(r#""hello""#);
        assert_eq!(tokens[0].type_, TokenType::String);
        assert_eq!(tokens[0].value, "hello");
    }

    #[test]
    fn test_string_escape_newline() {
        let tokens = tokenize(r#"print("Hello\n")"#);
        assert_eq!(tokens[2].type_, TokenType::String);
        assert_eq!(tokens[2].value, "Hello\n");
    }

    #[test]
    fn test_string_escape_tab() {
        let tokens = tokenize(r#""\t""#);
        assert_eq!(tokens[0].type_, TokenType::String);
        assert_eq!(tokens[0].value, "\t");
    }

    #[test]
    fn test_string_escape_backslash() {
        let tokens = tokenize(r#""\\""#);
        assert_eq!(tokens[0].type_, TokenType::String);
        assert_eq!(tokens[0].value, "\\");
    }

    // -----------------------------------------------------------------------
    // All single-character tokens
    // -----------------------------------------------------------------------

    #[test]
    fn test_all_operators_and_delimiters() {
        let tokens = tokenize("+ - * / ( ) , : ; { } [ ] . !");

        let expected_types = vec![
            TokenType::Plus,
            TokenType::Minus,
            TokenType::Star,
            TokenType::Slash,
            TokenType::LParen,
            TokenType::RParen,
            TokenType::Comma,
            TokenType::Colon,
            TokenType::Semicolon,
            TokenType::LBrace,
            TokenType::RBrace,
            TokenType::LBracket,
            TokenType::RBracket,
            TokenType::Dot,
            TokenType::Bang,
            TokenType::Eof,
        ];

        assert_eq!(tokens.len(), expected_types.len());
        for (i, exp_type) in expected_types.iter().enumerate() {
            assert_eq!(tokens[i].type_, *exp_type, "token {} type mismatch", i);
        }
    }

    // -----------------------------------------------------------------------
    // Equals vs EqualsEquals
    // -----------------------------------------------------------------------

    #[test]
    fn test_equals_single() {
        let tokens = tokenize("x = 5");
        assert_eq!(tokens[1].type_, TokenType::Equals);
    }

    #[test]
    fn test_equals_double() {
        let tokens = tokenize("x == 5");
        assert_eq!(tokens[1].type_, TokenType::EqualsEquals);
    }

    // -----------------------------------------------------------------------
    // Newlines
    // -----------------------------------------------------------------------

    #[test]
    fn test_newline_tokens() {
        let tokens = tokenize("x\ny");
        assert_eq!(tokens[0].type_, TokenType::Name);
        assert_eq!(tokens[1].type_, TokenType::Newline);
        assert_eq!(tokens[2].type_, TokenType::Name);
    }

    // -----------------------------------------------------------------------
    // Position tracking
    // -----------------------------------------------------------------------

    #[test]
    fn test_position_tracking() {
        let tokens = tokenize("x = 1");
        assert_eq!(tokens[0].line, 1);
        assert_eq!(tokens[0].column, 1);
        assert_eq!(tokens[1].line, 1);
        assert_eq!(tokens[1].column, 3);
        assert_eq!(tokens[2].line, 1);
        assert_eq!(tokens[2].column, 5);
    }

    #[test]
    fn test_multiline_position() {
        let tokens = tokenize("x\ny");
        assert_eq!(tokens[0].line, 1);
        assert_eq!(tokens[2].line, 2);
    }

    // -----------------------------------------------------------------------
    // Empty input / error
    // -----------------------------------------------------------------------

    #[test]
    fn test_empty_input() {
        let tokens = tokenize("");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].type_, TokenType::Eof);
    }

    #[test]
    fn test_unexpected_character() {
        let grammar = python_grammar();
        let result = GrammarLexer::new("x @ y", &grammar).tokenize();
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("Unexpected"));
    }

    // -----------------------------------------------------------------------
    // Complex expression
    // -----------------------------------------------------------------------

    #[test]
    fn test_function_definition() {
        let tokens = tokenize("def add(x, y):\n    return x + y");
        assert_eq!(tokens[0].type_, TokenType::Keyword);
        assert_eq!(tokens[0].value, "def");
        let return_tok = tokens.iter().find(|t| t.value == "return").unwrap();
        assert_eq!(return_tok.type_, TokenType::Keyword);
    }

    // -----------------------------------------------------------------------
    // Process escapes (unit test)
    // -----------------------------------------------------------------------

    #[test]
    fn test_process_escapes_newline() {
        assert_eq!(GrammarLexer::process_escapes(r"hello\nworld"), "hello\nworld");
    }

    #[test]
    fn test_process_escapes_tab() {
        assert_eq!(GrammarLexer::process_escapes(r"a\tb"), "a\tb");
    }

    #[test]
    fn test_process_escapes_backslash() {
        assert_eq!(GrammarLexer::process_escapes(r"a\\b"), "a\\b");
    }

    #[test]
    fn test_process_escapes_quote() {
        assert_eq!(GrammarLexer::process_escapes(r#"a\"b"#), "a\"b");
    }

    #[test]
    fn test_process_escapes_unknown() {
        assert_eq!(GrammarLexer::process_escapes(r"a\xb"), "axb");
    }

    #[test]
    fn test_process_escapes_no_escapes() {
        assert_eq!(GrammarLexer::process_escapes("plain text"), "plain text");
    }

    // -----------------------------------------------------------------------
    // Grammar without keywords
    // -----------------------------------------------------------------------

    #[test]
    fn test_grammar_without_keywords() {
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_]+/\nNUMBER = /[0-9]+/\nPLUS = \"+\"\n",
        )
        .unwrap();
        let tokens = GrammarLexer::new("if 42", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Name);
        assert_eq!(tokens[0].value, "if");
    }

    // -----------------------------------------------------------------------
    // Consistency: grammar lexer matches hand-written lexer
    // -----------------------------------------------------------------------

    #[test]
    fn test_consistency_with_hand_written_lexer() {
        use crate::tokenizer::Lexer;
        let source = "x = 1 + 2 * 3";
        let hand_tokens = Lexer::new(source, None).tokenize().unwrap();
        let grammar = python_grammar();
        let grammar_tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();
        assert_eq!(hand_tokens.len(), grammar_tokens.len());
        for (i, (h, g)) in hand_tokens.iter().zip(grammar_tokens.iter()).enumerate() {
            assert_eq!(h.type_, g.type_, "token {} type mismatch", i);
            assert_eq!(h.value, g.value, "token {} value mismatch", i);
        }
    }

    #[test]
    fn test_consistency_with_keywords() {
        use crate::tokenizer::{Lexer, LexerConfig};
        let source = "if x == 5";
        let config = LexerConfig {
            keywords: vec!["if".to_string()],
        };
        let hand_tokens = Lexer::new(source, Some(config)).tokenize().unwrap();
        let grammar = python_grammar();
        let grammar_tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();
        assert_eq!(hand_tokens.len(), grammar_tokens.len());
        for (i, (h, g)) in hand_tokens.iter().zip(grammar_tokens.iter()).enumerate() {
            assert_eq!(h.type_, g.type_, "token {} type mismatch", i);
            assert_eq!(h.value, g.value, "token {} value mismatch", i);
        }
    }

    #[test]
    fn test_consistency_with_strings() {
        use crate::tokenizer::Lexer;
        let source = r#"print("Hello\n")"#;
        let hand_tokens = Lexer::new(source, None).tokenize().unwrap();
        let grammar = python_grammar();
        let grammar_tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();
        assert_eq!(hand_tokens.len(), grammar_tokens.len());
        for (i, (h, g)) in hand_tokens.iter().zip(grammar_tokens.iter()).enumerate() {
            assert_eq!(h.type_, g.type_, "token {} type mismatch", i);
            assert_eq!(h.value, g.value, "token {} value mismatch", i);
        }
    }

    // -----------------------------------------------------------------------
    // Skip patterns
    // -----------------------------------------------------------------------

    #[test]
    fn test_skip_patterns() {
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_]+/\nNUMBER = /[0-9]+/\nskip:\n  WHITESPACE = /[ \\t]+/\n  COMMENT = /#[^\\n]*/",
        ).unwrap();
        let tokens = GrammarLexer::new("x 42 # comment", &grammar).tokenize().unwrap();
        // Should see: NAME("x"), NUMBER("42"), EOF — comment and whitespace skipped
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0].value, "x");
        assert_eq!(tokens[1].value, "42");
        assert_eq!(tokens[2].type_, TokenType::Eof);
    }

    // -----------------------------------------------------------------------
    // Aliases
    // -----------------------------------------------------------------------

    #[test]
    fn test_alias_resolution() {
        let grammar = parse_token_grammar(
            r#"INT = /[0-9]+/ -> NUMBER
PLUS = "+""#,
        ).unwrap();
        let tokens = GrammarLexer::new("42 + 5", &grammar).tokenize().unwrap();
        // The token should be resolved to NUMBER type via the alias.
        assert_eq!(tokens[0].type_, TokenType::Number);
        assert_eq!(tokens[0].value, "42");
    }

    // -----------------------------------------------------------------------
    // Reserved keywords
    // -----------------------------------------------------------------------

    #[test]
    fn test_reserved_keyword_error() {
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_]+/\nreserved:\n  class\n  import",
        ).unwrap();
        let result = GrammarLexer::new("class", &grammar).tokenize();
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("Reserved keyword"));
    }

    #[test]
    fn test_reserved_keyword_allows_non_reserved() {
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_]+/\nreserved:\n  class",
        ).unwrap();
        let tokens = GrammarLexer::new("foo", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Name);
        assert_eq!(tokens[0].value, "foo");
    }

    // -----------------------------------------------------------------------
    // String-based type names for custom tokens
    // -----------------------------------------------------------------------

    #[test]
    fn test_string_type_for_custom_tokens() {
        let grammar = parse_token_grammar(
            "IDENTIFIER = /[a-zA-Z_]+/\nINT = /[0-9]+/",
        ).unwrap();
        let tokens = GrammarLexer::new("foo 42", &grammar).tokenize().unwrap();
        // Custom types should have type_name set.
        assert_eq!(tokens[0].type_name, Some("IDENTIFIER".to_string()));
        assert_eq!(tokens[1].type_name, Some("INT".to_string()));
    }

    // -----------------------------------------------------------------------
    // Indentation mode
    // -----------------------------------------------------------------------

    #[test]
    fn test_indent_basic() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/\nCOLON = \":\"",
        ).unwrap();
        let source = "foo:\n    bar\n";
        let tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();

        // Expected: NAME("foo"), COLON, NEWLINE, INDENT, NAME("bar"), NEWLINE, DEDENT, EOF
        let types: Vec<TokenType> = tokens.iter().map(|t| t.type_).collect();
        assert!(types.contains(&TokenType::Indent));
        assert!(types.contains(&TokenType::Dedent));
    }

    #[test]
    fn test_indent_nested() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/\nCOLON = \":\"",
        ).unwrap();
        let source = "a:\n    b:\n        c\n";
        let tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();

        // Count INDENTs and DEDENTs.
        let indent_count = tokens.iter().filter(|t| t.type_ == TokenType::Indent).count();
        let dedent_count = tokens.iter().filter(|t| t.type_ == TokenType::Dedent).count();
        assert_eq!(indent_count, 2);
        assert_eq!(dedent_count, 2);
    }

    #[test]
    fn test_indent_blank_lines_skipped() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/",
        ).unwrap();
        let source = "a\n\n    \nb\n";
        let tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();

        // Blank lines should not produce NEWLINE tokens — just a, NEWLINE, b, NEWLINE, EOF
        let names: Vec<&str> = tokens.iter()
            .filter(|t| t.type_ == TokenType::Name)
            .map(|t| t.value.as_str())
            .collect();
        assert_eq!(names, vec!["a", "b"]);
    }

    #[test]
    fn test_indent_tab_rejected() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/",
        ).unwrap();
        let source = "a\n\tb\n";
        let result = GrammarLexer::new(source, &grammar).tokenize();
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("Tabs"));
    }

    #[test]
    fn test_indent_bracket_suppression() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/\nLPAREN = \"(\"\nRPAREN = \")\"",
        ).unwrap();
        let source = "a(\n    b\n)\n";
        let tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();

        // Inside brackets, no INDENT/DEDENT should be emitted.
        let indent_count = tokens.iter().filter(|t| t.type_ == TokenType::Indent).count();
        assert_eq!(indent_count, 0);
    }

    // -----------------------------------------------------------------------
    // Indentation mode with skip patterns
    // -----------------------------------------------------------------------

    #[test]
    fn test_indent_with_skip_patterns() {
        let grammar = parse_token_grammar(
            "mode: indentation\nNAME = /[a-zA-Z_]+/\nCOLON = \":\"\nskip:\n  WHITESPACE = /[ \\t]+/\n  COMMENT = /#[^\\n]*/",
        ).unwrap();
        let source = "foo:\n    # comment\n    bar\n";
        let tokens = GrammarLexer::new(source, &grammar).tokenize().unwrap();

        let names: Vec<&str> = tokens.iter()
            .filter(|t| t.type_ == TokenType::Name)
            .map(|t| t.value.as_str())
            .collect();
        assert_eq!(names, vec!["foo", "bar"]);
    }

    // ===================================================================
    // Helper: build a group grammar for testing (XML-like)
    // ===================================================================

    /// Create a grammar with pattern groups for testing.
    ///
    /// This simulates a simplified XML-like grammar:
    /// - Default group: TEXT and OPEN_TAG
    /// - tag group: TAG_NAME, EQUALS, VALUE, TAG_CLOSE
    ///
    /// The grammar uses skip patterns for whitespace and escape mode "none".
    fn make_group_grammar() -> TokenGrammar {
        parse_token_grammar(
            "escapes: none\n\n\
             skip:\n  WS = /[ \\t\\r\\n]+/\n\n\
             TEXT      = /[^<]+/\n\
             OPEN_TAG  = \"<\"\n\n\
             group tag:\n\
             \x20 TAG_NAME  = /[a-zA-Z_][a-zA-Z0-9_]*/\n\
             \x20 EQUALS    = \"=\"\n\
             \x20 VALUE     = /\"[^\"]*\"/\n\
             \x20 TAG_CLOSE = \">\"\n",
        )
        .unwrap()
    }

    /// Normalize a token's type to a string name.
    ///
    /// Tokens can have a `type_name` (for grammar-driven custom types) or
    /// fall back to the `TokenType` enum variant name. This helper gives
    /// a consistent string for assertions.
    fn token_type_name(t: &Token) -> String {
        if let Some(ref name) = t.type_name {
            name.clone()
        } else {
            format!("{}", t.type_)
        }
    }

    // ===================================================================
    // LexerContext unit tests
    // ===================================================================

    #[test]
    fn test_ctx_push_group_records_action() {
        // push_group() records a Push action.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        ctx.push_group("tag").unwrap();
        assert_eq!(ctx.actions, vec![ContextAction::Push("tag".to_string())]);
    }

    #[test]
    fn test_ctx_push_unknown_group_errors() {
        // push_group() with unknown name returns Err.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        let result = ctx.push_group("nonexistent");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown pattern group"));
    }

    #[test]
    fn test_ctx_pop_group_records_action() {
        // pop_group() records a Pop action.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        ctx.pop_group();
        assert_eq!(ctx.actions, vec![ContextAction::Pop]);
    }

    #[test]
    fn test_ctx_active_group_reads_stack() {
        // active_group() returns the top of the lexer's group stack.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        assert_eq!(ctx.active_group(), "default");
    }

    #[test]
    fn test_ctx_group_stack_depth() {
        // group_stack_depth() returns the length of the group stack.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        assert_eq!(ctx.group_stack_depth(), 1);
    }

    #[test]
    fn test_ctx_emit_appends_token() {
        // emit() records an Emit action with the given token.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        let synthetic = Token { cv: None,
            type_: TokenType::Name,
            value: "!".to_string(),
            line: 1,
            column: 1,
            type_name: Some("SYNTHETIC".to_string()),
            flags: None,
        };
        ctx.emit(synthetic.clone());
        assert_eq!(ctx.actions, vec![ContextAction::Emit(synthetic)]);
    }

    #[test]
    fn test_ctx_suppress_sets_flag() {
        // suppress() sets the suppressed flag.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        assert!(!ctx.suppressed);
        ctx.suppress();
        assert!(ctx.suppressed);
    }

    #[test]
    fn test_ctx_peek_reads_source() {
        // peek() reads characters from the source after the token.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("hello", &grammar);
        // Suppose token ended at byte position 3 (consumed "hel")
        let ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "hello",
            pos_after_token: 3,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        assert_eq!(ctx.peek(1), "l");
        assert_eq!(ctx.peek(2), "o");
        assert_eq!(ctx.peek(3), "");  // past EOF
    }

    #[test]
    fn test_ctx_peek_str_reads_source() {
        // peek_str() reads a substring from the source after the token.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("hello world", &grammar);
        let ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "hello world",
            pos_after_token: 5,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        assert_eq!(ctx.peek_str(6), " world");
    }

    #[test]
    fn test_ctx_set_skip_enabled() {
        // set_skip_enabled() records a SetSkipEnabled action.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        ctx.set_skip_enabled(false);
        assert_eq!(ctx.actions, vec![ContextAction::SetSkipEnabled(false)]);
    }

    #[test]
    fn test_ctx_multiple_pushes() {
        // Multiple push_group() calls are recorded in order.
        let grammar = make_group_grammar();
        let lexer = GrammarLexer::new("x", &grammar);
        let mut ctx = LexerContext {
            group_names: &lexer.group_names,
            group_stack: &lexer.group_stack,
            source: "x",
            pos_after_token: 1,
            actions: Vec::new(),
            suppressed: false,
            previous_token: None,
            bracket_depths: BracketDepths::default(),
            current_token_line: 1,
        };
        ctx.push_group("tag").unwrap();
        ctx.push_group("tag").unwrap();
        assert_eq!(ctx.actions, vec![
            ContextAction::Push("tag".to_string()),
            ContextAction::Push("tag".to_string()),
        ]);
    }

    // ===================================================================
    // Pattern group tokenization tests
    // ===================================================================

    #[test]
    fn test_no_callback_uses_default_group() {
        // Without a callback, only default group patterns are used.
        let grammar = make_group_grammar();
        let tokens = GrammarLexer::new("hello", &grammar).tokenize().unwrap();
        assert_eq!(token_type_name(&tokens[0]), "TEXT");
        assert_eq!(tokens[0].value, "hello");
    }

    #[test]
    fn test_callback_push_pop_group() {
        // Callback can push/pop groups to switch pattern sets.
        // Simulates: <div> where < triggers push("tag"), > triggers pop().
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("<div>hello", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.push_group("tag").unwrap();
            } else if token.type_name.as_deref() == Some("TAG_CLOSE") {
                ctx.pop_group();
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("OPEN_TAG".to_string(), "<".to_string()),
            ("TAG_NAME".to_string(), "div".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
            ("TEXT".to_string(), "hello".to_string()),
        ]);
    }

    #[test]
    fn test_callback_with_attributes() {
        // Callback handles tag with attributes.
        // Simulates: <div class="main"> with the tag group.
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("<div class=\"main\">", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.push_group("tag").unwrap();
            } else if token.type_name.as_deref() == Some("TAG_CLOSE") {
                ctx.pop_group();
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("OPEN_TAG".to_string(), "<".to_string()),
            ("TAG_NAME".to_string(), "div".to_string()),
            ("TAG_NAME".to_string(), "class".to_string()),
            ("Equals".to_string(), "=".to_string()),
            ("VALUE".to_string(), "\"main\"".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
        ]);
    }

    #[test]
    fn test_nested_tags() {
        // Group stack handles nested structures.
        // Simulates: <a>text<b>inner</b></a> with push/pop on < and >.
        let grammar = parse_token_grammar(
            "escapes: none\n\n\
             skip:\n  WS = /[ \\t\\r\\n]+/\n\n\
             TEXT             = /[^<]+/\n\
             CLOSE_TAG_START  = \"</\"\n\
             OPEN_TAG         = \"<\"\n\n\
             group tag:\n\
             \x20 TAG_NAME  = /[a-zA-Z_][a-zA-Z0-9_]*/\n\
             \x20 TAG_CLOSE = \">\"\n\
             \x20 SLASH     = \"/\"\n",
        ).unwrap();

        let mut lexer = GrammarLexer::new("<a>text<b>inner</b></a>", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            let name = token.type_name.as_deref().unwrap_or("");
            if name == "OPEN_TAG" || name == "CLOSE_TAG_START" {
                ctx.push_group("tag").unwrap();
            } else if name == "TAG_CLOSE" {
                ctx.pop_group();
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("OPEN_TAG".to_string(), "<".to_string()),
            ("TAG_NAME".to_string(), "a".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
            ("TEXT".to_string(), "text".to_string()),
            ("OPEN_TAG".to_string(), "<".to_string()),
            ("TAG_NAME".to_string(), "b".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
            ("TEXT".to_string(), "inner".to_string()),
            ("CLOSE_TAG_START".to_string(), "</".to_string()),
            ("TAG_NAME".to_string(), "b".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
            ("CLOSE_TAG_START".to_string(), "</".to_string()),
            ("TAG_NAME".to_string(), "a".to_string()),
            ("TAG_CLOSE".to_string(), ">".to_string()),
        ]);
    }

    #[test]
    fn test_suppress_token() {
        // Callback can suppress tokens (remove from output).
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("<hello", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.suppress();
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<String> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(token_type_name)
            .collect();
        // OPEN_TAG was suppressed, only TEXT remains
        assert_eq!(types, vec!["TEXT"]);
    }

    #[test]
    fn test_emit_synthetic_token() {
        // Callback can emit synthetic tokens after the current one.
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("<hello", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.emit(Token { cv: None,
                    type_: TokenType::Name,
                    value: "[start]".to_string(),
                    line: token.line,
                    column: token.column,
                    type_name: Some("MARKER".to_string()),
                    flags: None,
                });
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("OPEN_TAG".to_string(), "<".to_string()),
            ("MARKER".to_string(), "[start]".to_string()),
            ("TEXT".to_string(), "hello".to_string()),
        ]);
    }

    #[test]
    fn test_suppress_and_emit() {
        // Suppress + emit = token replacement.
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("<hello", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.suppress();
                ctx.emit(Token { cv: None,
                    type_: TokenType::Name,
                    value: "<".to_string(),
                    line: token.line,
                    column: token.column,
                    type_name: Some("REPLACED".to_string()),
                    flags: None,
                });
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("REPLACED".to_string(), "<".to_string()),
            ("TEXT".to_string(), "hello".to_string()),
        ]);
    }

    #[test]
    fn test_pop_at_bottom_is_noop() {
        // Popping when only default remains is a no-op (no crash).
        let grammar = make_group_grammar();
        let mut lexer = GrammarLexer::new("hello", &grammar);
        lexer.set_on_token(Some(Box::new(|_token: &Token, ctx: &mut LexerContext| {
            ctx.pop_group();
        })));
        let tokens = lexer.tokenize().unwrap();

        // Should still produce TEXT token without crashing.
        assert_eq!(token_type_name(&tokens[0]), "TEXT");
    }

    #[test]
    fn test_set_skip_enabled_false() {
        // Callback can disable skip patterns for significant whitespace.
        let grammar = parse_token_grammar(
            "escapes: none\n\n\
             skip:\n  WS = /[ \\t]+/\n\n\
             TEXT      = /[^<]+/\n\
             START     = \"<!\"\n\n\
             group raw:\n\
             \x20 RAW_TEXT = /[^>]+/\n\
             \x20 END      = \">\"\n",
        ).unwrap();

        let mut lexer = GrammarLexer::new("<! hello world >after", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            let name = token.type_name.as_deref().unwrap_or("");
            if name == "START" {
                ctx.push_group("raw").unwrap();
                ctx.set_skip_enabled(false);
            } else if name == "END" {
                ctx.pop_group();
                ctx.set_skip_enabled(true);
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| token_type_name(t) != "EOF")
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("START".to_string(), "<!".to_string()),
            ("RAW_TEXT".to_string(), " hello world ".to_string()),
            ("END".to_string(), ">".to_string()),
            ("TEXT".to_string(), "after".to_string()),
        ]);
    }

    #[test]
    fn test_no_groups_backward_compat() {
        // A grammar with no groups behaves identically to before.
        let grammar = parse_token_grammar(
            "NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/\n\
             NUMBER = /[0-9]+/\n\
             PLUS   = \"+\"\n",
        ).unwrap();
        let tokens = GrammarLexer::new("x + 1", &grammar).tokenize().unwrap();

        let types: Vec<(String, String)> = tokens.iter()
            .filter(|t| {
                let name = token_type_name(t);
                name != "Newline" && name != "EOF"
            })
            .map(|t| (token_type_name(t), t.value.clone()))
            .collect();
        assert_eq!(types, vec![
            ("Name".to_string(), "x".to_string()),
            ("Plus".to_string(), "+".to_string()),
            ("Number".to_string(), "1".to_string()),
        ]);
    }

    #[test]
    fn test_clear_callback() {
        // Passing None to set_on_token clears the callback.
        let grammar = make_group_grammar();
        use std::sync::{Arc, Mutex};
        let called = Arc::new(Mutex::new(Vec::<String>::new()));
        let called_clone = called.clone();

        let mut lexer = GrammarLexer::new("hello", &grammar);
        lexer.set_on_token(Some(Box::new(move |token: &Token, _ctx: &mut LexerContext| {
            called_clone.lock().unwrap().push(token_type_name(token));
        })));
        lexer.set_on_token(None);
        lexer.tokenize().unwrap();

        assert!(called.lock().unwrap().is_empty());
    }

    #[test]
    fn test_group_stack_resets_between_calls() {
        // The group stack resets when tokenize() is called again.
        // In Rust, we create a fresh lexer each time (GrammarLexer doesn't
        // support re-tokenizing the same source), but the reset logic in
        // tokenize_standard ensures clean state.
        let grammar = make_group_grammar();

        // First tokenization: push "tag" group
        let mut lexer1 = GrammarLexer::new("<div", &grammar);
        lexer1.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.push_group("tag").unwrap();
            }
        })));
        let tokens1 = lexer1.tokenize().unwrap();
        assert!(tokens1.iter().any(|t| token_type_name(t) == "TAG_NAME"));

        // Second tokenization: should start fresh from "default"
        let mut lexer2 = GrammarLexer::new("<div", &grammar);
        lexer2.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                ctx.push_group("tag").unwrap();
            }
        })));
        let tokens2 = lexer2.tokenize().unwrap();
        assert!(tokens2.iter().any(|t| token_type_name(t) == "TAG_NAME"));
    }

    #[test]
    fn test_multiple_push_pop_sequence() {
        // Multiple push/pop in one callback are applied in order.
        let grammar = make_group_grammar();

        let mut lexer = GrammarLexer::new("<div", &grammar);
        lexer.set_on_token(Some(Box::new(|token: &Token, ctx: &mut LexerContext| {
            if token.type_name.as_deref() == Some("OPEN_TAG") {
                // Push tag twice (stacking)
                ctx.push_group("tag").unwrap();
                ctx.push_group("tag").unwrap();
            }
        })));
        let tokens = lexer.tokenize().unwrap();

        // Should not crash and should still produce TAG_NAME.
        assert!(tokens.iter().any(|t| token_type_name(t) == "TAG_NAME"));
    }

    // -----------------------------------------------------------------------
    // Case-insensitive keyword support
    // -----------------------------------------------------------------------

    /// Build a small SQL-like grammar with case_insensitive mode enabled.
    ///
    /// The grammar declares `SELECT` and `FROM` as keywords. With
    /// `# @case_insensitive true`, the lexer stores them as uppercase
    /// internally and accepts any casing in source code.
    fn case_insensitive_grammar() -> TokenGrammar {
        // Note: indentation in skip: and keywords: sections MUST be preserved
        // in the source string. Rust's \n\ continuation strips leading whitespace,
        // so the indented content is written inline with explicit \n and spaces.
        parse_token_grammar(
            "# @case_insensitive true\nNAME = /[a-zA-Z_][a-zA-Z0-9_]*/\nskip:\n  WS = /[ \\t\\n]+/\nkeywords:\n  SELECT\n  FROM\n"
        )
        .unwrap()
    }

    fn layout_grammar() -> TokenGrammar {
        parse_token_grammar(
            "mode: layout\n\
             NAME = /[a-zA-Z_][a-zA-Z0-9_]*/\n\
             EQUALS = \"=\"\n\
             LBRACE = \"{\"\n\
             RBRACE = \"}\"\n\
             skip:\n\
             \x20 WS = /[ \\t]+/\n\
             layout_keywords:\n\
             \x20 let\n\
             \x20 where\n\
             \x20 do\n\
             \x20 of\n",
        )
        .unwrap()
    }

    #[test]
    fn test_layout_mode_injects_virtual_tokens() {
        let grammar = layout_grammar();
        let tokens = GrammarLexer::new("let\n  x = y\n  z = q\n", &grammar)
            .tokenize()
            .unwrap();

        let types: Vec<String> = tokens.iter().map(token_type_name).collect();
        assert_eq!(
            types,
            vec![
                "Name",
                "Newline",
                "VIRTUAL_LBRACE",
                "Name",
                "Equals",
                "Name",
                "Newline",
                "VIRTUAL_SEMICOLON",
                "Name",
                "Equals",
                "Name",
                "Newline",
                "VIRTUAL_RBRACE",
                "EOF",
            ]
        );
    }

    #[test]
    fn test_layout_mode_respects_explicit_braces() {
        let grammar = layout_grammar();
        let tokens = GrammarLexer::new("let {\n  x = y\n}\n", &grammar)
            .tokenize()
            .unwrap();

        let types: Vec<String> = tokens.iter().map(token_type_name).collect();
        assert!(!types.iter().any(|t| t == "VIRTUAL_LBRACE"));
        assert!(!types.iter().any(|t| t == "VIRTUAL_SEMICOLON"));
    }

    #[test]
    fn test_case_insensitive_lowercase_keyword() {
        // Lowercase "select" must be promoted to KEYWORD with value "SELECT".
        //
        // Truth table row: input="select", case_insensitive=true
        //   lookup key = "SELECT" (in keyword_set) → KEYWORD
        //   emitted value = "SELECT"               (normalized)
        let grammar = case_insensitive_grammar();
        let tokens = GrammarLexer::new("select", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Keyword,
            "lowercase 'select' must be KEYWORD when case_insensitive=true");
        assert_eq!(tokens[0].value, "SELECT",
            "emitted value must be normalized to uppercase");
    }

    #[test]
    fn test_case_insensitive_uppercase_keyword() {
        // Uppercase "SELECT" must also be promoted and emitted as "SELECT".
        //
        // Truth table row: input="SELECT", case_insensitive=true
        //   lookup key = "SELECT" (in keyword_set) → KEYWORD
        //   emitted value = "SELECT"
        let grammar = case_insensitive_grammar();
        let tokens = GrammarLexer::new("SELECT", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Keyword,
            "uppercase 'SELECT' must be KEYWORD when case_insensitive=true");
        assert_eq!(tokens[0].value, "SELECT",
            "emitted value must be normalized to uppercase");
    }

    #[test]
    fn test_case_insensitive_mixed_case_keyword() {
        // Mixed-case "Select" must also be promoted and emitted as "SELECT".
        //
        // Truth table row: input="Select", case_insensitive=true
        //   lookup key = "SELECT" (in keyword_set) → KEYWORD
        //   emitted value = "SELECT"
        let grammar = case_insensitive_grammar();
        let tokens = GrammarLexer::new("Select", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Keyword,
            "mixed-case 'Select' must be KEYWORD when case_insensitive=true");
        assert_eq!(tokens[0].value, "SELECT",
            "emitted value must be normalized to uppercase");
    }

    #[test]
    fn test_case_sensitive_default_keeps_original_value() {
        // When case_insensitive=false (the default), keyword lookup is
        // case-sensitive. "select" is a keyword; its emitted value stays
        // "select" — no uppercasing is applied.
        //
        // Truth table row: input="select", case_insensitive=false
        //   lookup key = "select" (in keyword_set) → KEYWORD
        //   emitted value = "select"                (no normalization)
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_][a-zA-Z0-9_]*/\nskip:\n  WS = /[ \\t\\n]+/\nkeywords:\n  select\n",
        ).unwrap();
        let tokens = GrammarLexer::new("select", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Keyword,
            "'select' must be KEYWORD when it is in the keyword list");
        assert_eq!(tokens[0].value, "select",
            "case-sensitive mode must not alter the emitted value");
    }

    #[test]
    fn test_case_sensitive_uppercase_not_promoted() {
        // When case_insensitive=false, "SELECT" is NOT a keyword if only
        // "select" (lowercase) is in the keyword list.
        //
        // Truth table row: input="SELECT", case_insensitive=false, keyword="select"
        //   lookup key = "SELECT" (not in keyword_set) → NAME
        let grammar = parse_token_grammar(
            "NAME = /[a-zA-Z_][a-zA-Z0-9_]*/\nskip:\n  WS = /[ \\t\\n]+/\nkeywords:\n  select\n",
        ).unwrap();
        let tokens = GrammarLexer::new("SELECT", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Name,
            "uppercase 'SELECT' must be NAME when grammar is case-sensitive and keyword is lowercase");
        assert_eq!(tokens[0].value, "SELECT",
            "NAME token value must preserve original casing");
    }

    #[test]
    fn test_case_insensitive_non_keyword_identifier_preserves_case() {
        // A non-keyword identifier must be emitted as NAME with its original
        // case, even when case_insensitive=true. Only keywords are normalized.
        //
        // Truth table row: input="myTable", case_insensitive=true, keyword="SELECT"
        //   lookup key = "MYTABLE" (not in keyword_set) → NAME
        //   emitted value = "myTable"                    (no normalization)
        let grammar = case_insensitive_grammar();
        let tokens = GrammarLexer::new("myTable", &grammar).tokenize().unwrap();
        assert_eq!(tokens[0].type_, TokenType::Name,
            "non-keyword identifier must be NAME even in case_insensitive mode");
        assert_eq!(tokens[0].value, "myTable",
            "NAME tokens must retain their original casing");
    }

    #[test]
    fn test_case_insensitive_multiple_keywords_in_sequence() {
        // A realistic SQL-like snippet: "select id from users" should produce
        // KEYWORD("SELECT"), NAME("id"), KEYWORD("FROM"), NAME("users").
        let grammar = case_insensitive_grammar();
        let tokens = GrammarLexer::new("select id from users", &grammar).tokenize().unwrap();

        let pairs: Vec<(TokenType, &str)> = tokens.iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| (t.type_, t.value.as_str()))
            .collect();

        assert_eq!(pairs, vec![
            (TokenType::Keyword, "SELECT"),
            (TokenType::Name,    "id"),
            (TokenType::Keyword, "FROM"),
            (TokenType::Name,    "users"),
        ]);
    }

    // -----------------------------------------------------------------------
    // F10: declarative lexer mode transitions
    // -----------------------------------------------------------------------

    /// A small JS-shaped grammar that exercises regex-vs-division. `default`
    /// (expression position) lists `REGEX` before `SLASH`; the `div` mode
    /// (operand position) overrides only the slash tokens and inherits the
    /// rest from `default`.
    fn regex_div_grammar() -> TokenGrammar {
        parse_token_grammar(
            "\
NAME = /[a-z]+/
REGEX = /\\/[a-z]+\\//
SLASH_EQUALS = \"/=\"
SLASH = \"/\"
EQUALS = \"=\"
PLUS = \"+\"

group div:
  SLASH_EQUALS = \"/=\"
  SLASH = \"/\"

start_mode: default
transitions:
  on NAME -> set-mode div
  on (EQUALS | PLUS | SLASH | SLASH_EQUALS | REGEX) -> set-mode default
",
        )
        .unwrap()
    }

    fn names(tokens: &[Token]) -> Vec<String> {
        // Use the same canonical UPPER_SNAKE identity the matcher uses.
        tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| GrammarLexer::transition_key(t).to_string())
            .collect()
    }

    #[test]
    fn f10_division_chain_lexed_as_slashes() {
        // `a/b/c` in operand position: each `/` is division, not a regex.
        let g = regex_div_grammar();
        let toks = GrammarLexer::new("a/b/c", &g).tokenize().unwrap();
        assert_eq!(
            names(&toks),
            vec!["NAME", "SLASH", "NAME", "SLASH", "NAME"]
        );
    }

    #[test]
    fn f10_regex_in_expression_position() {
        // After `=`, a `/.../`  is a regex literal.
        let g = regex_div_grammar();
        let toks = GrammarLexer::new("x=/ab/", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "EQUALS", "REGEX"]);
    }

    #[test]
    fn f10_flat_mode_inherits_default_patterns() {
        // In `div` mode a NAME has no override, so it must be matched via
        // inheritance from the default group. If inheritance were off, the
        // second identifier would fail to lex.
        let g = regex_div_grammar();
        let toks = GrammarLexer::new("ab cd", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "NAME"]);
    }

    #[test]
    fn f10_slash_equals_override_beats_inherited_regex() {
        // `a/=b` — in div mode the `/=` override wins over the inherited
        // `REGEX`/`SLASH` patterns.
        let g = regex_div_grammar();
        let toks = GrammarLexer::new("a/=b", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "SLASH_EQUALS", "NAME"]);
    }

    #[test]
    fn f10_no_transitions_is_backward_compatible() {
        // The SAME tokens without a transitions table: `REGEX` greedily wins,
        // so `a/b/c` lexes as NAME REGEX NAME (the pre-F10 behaviour). This
        // pins that an empty table changes nothing.
        let g = parse_token_grammar(
            "NAME = /[a-z]+/\nREGEX = /\\/[a-z]+\\//\nSLASH = \"/\"\n",
        )
        .unwrap();
        let toks = GrammarLexer::new("a/b/c", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "REGEX", "NAME"]);
    }

    #[test]
    fn f10_push_region_stays_exclusive() {
        // A `push`ed region is NOT a flat mode: it does NOT inherit default,
        // preserving F04 exclusivity. Here the `tag` region only knows `WORD`
        // and `CLOSE`; the default `BANG` is invisible inside it, so a `!`
        // inside the region is a lex error.
        let g = parse_token_grammar(
            "\
OPEN = \"<\"
BANG = \"!\"
group tag:
  WORD = /[a-z]+/
  CLOSE = \">\"
transitions:
  on OPEN -> push tag
  on CLOSE -> pop
",
        )
        .unwrap();
        // Inside the region, `!` (a default token) must NOT match.
        assert!(GrammarLexer::new("<a!>", &g).tokenize().is_err());
        // A well-formed region tokenizes; after `>` we pop back to default
        // where `!` is valid again.
        let toks = GrammarLexer::new("<ab>!", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["OPEN", "WORD", "CLOSE", "BANG"]);
    }

    #[test]
    fn f10_start_mode_is_respected() {
        // Starting directly in `div` means the first `/` is a division slash.
        let g = regex_div_grammar();
        let mut g2 = g.clone();
        g2.start_mode = Some("div".to_string());
        let toks = GrammarLexer::new("a/b", &g2).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "SLASH", "NAME"]);
    }

    // -----------------------------------------------------------------------
    // F10: transitions on the engine's built-in NEWLINE token
    // -----------------------------------------------------------------------
    //
    // The built-in NEWLINE is emitted by the engine itself (a bare `\n` that
    // no skip pattern consumed), not by a grammar pattern. It must still drive
    // the transition table exactly like a declared token. The motivating case
    // is Ruby: its lexer state returns to EXPR_BEG at the start of every line,
    // so `?a` at the start of a line is a character literal even when the
    // previous line ended in a value (where `?` would be the ternary).
    //
    // The miniature below models that with two flat modes:
    //
    //   mode      `?a` lexes as        entered by
    //   ----      -------------        ----------
    //   beg       CHAR                 start, `;`, NEWLINE
    //   default   QUESTION NAME        a NAME (a value was just produced)

    fn ruby_like_newline_grammar(extra_rules: &str) -> TokenGrammar {
        let src = format!(
            "\
start_mode: beg
NAME = /[a-z]+/
QUESTION = \"?\"
SEMI = \";\"
BANG = \"!\"
group beg:
  CHAR = /\\?[a-z]/
group hold:
  HASH = \"#\"
transitions:
{extra_rules}"
        );
        let g = parse_token_grammar(&src).unwrap();
        // The validator must accept `NEWLINE` as a trigger even though no
        // pattern declares it: it is a built-in emitted token.
        assert!(
            validate_token_grammar(&g).is_empty(),
            "unexpected validation issues: {:?}",
            validate_token_grammar(&g)
        );
        g
    }

    #[test]
    fn f10_newline_set_mode_resets_line_start_state() {
        let g = ruby_like_newline_grammar(
            "  on NAME -> set-mode default\n  on (SEMI | NEWLINE) -> set-mode beg\n",
        );
        // Line 1 ends in a value (`x`), so `?a` after it is QUESTION NAME on
        // the same line; after the NEWLINE we are back in `beg` and `?a` is
        // a CHAR. Before the fix, the second `?a` lexed as QUESTION NAME.
        let toks = GrammarLexer::new("x ?a\n?a", &g).tokenize().unwrap();
        assert_eq!(
            names(&toks),
            vec!["NAME", "QUESTION", "NAME", "NEWLINE", "CHAR"]
        );
        // `;` (an ordinary declared token) and NEWLINE behave identically.
        let toks = GrammarLexer::new("x;?a", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "SEMI", "CHAR"]);
    }

    #[test]
    fn f10_newline_in_mode_guard_is_respected() {
        let g = ruby_like_newline_grammar(
            "  on NAME -> set-mode default\n  on BANG -> set-mode hold\n  on NEWLINE in default -> set-mode beg\n",
        );
        // In `default` the guarded rule fires: next line starts in `beg`.
        let toks = GrammarLexer::new("x\n?a", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "NEWLINE", "CHAR"]);
        // In `hold` the guard does not match, so the mode survives the line
        // break: `?a` is QUESTION NAME (hold inherits default's patterns).
        let toks = GrammarLexer::new("!\n?a", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["BANG", "NEWLINE", "QUESTION", "NAME"]);
    }

    #[test]
    fn f10_newline_pops_a_pushed_region() {
        // A line comment as a nested region: `#` pushes `comment`, and the
        // end of the line pops it. Before the fix the region leaked onto the
        // next line and `b` lexed as TEXT.
        let g = parse_token_grammar(
            "\
NAME = /[a-z]+/
HASH = \"#\"
group comment:
  TEXT = /[^\\n]+/
transitions:
  on HASH -> push comment
  on NEWLINE in comment -> pop
",
        )
        .unwrap();
        assert!(validate_token_grammar(&g).is_empty());
        let toks = GrammarLexer::new("a # hi there\nb", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "HASH", "TEXT", "NEWLINE", "NAME"]);
        assert_eq!(toks[2].value, "hi there");
    }

    #[test]
    fn f10_newline_pushes_a_region() {
        // NEWLINE can also push: every line after the first starts in an
        // exclusive `head` region that only accepts a LABEL, which pops back.
        let g = parse_token_grammar(
            "\
NAME = /[a-z]+/
group head:
  LABEL = /[a-z]+:/
transitions:
  on NEWLINE in default -> push head
  on LABEL -> pop
",
        )
        .unwrap();
        let toks = GrammarLexer::new("a\nb: c", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "NEWLINE", "LABEL", "NAME"]);
        // `head` is exclusive (push target), so a line that does not start
        // with a label is an error — proof the region really was entered.
        assert!(GrammarLexer::new("a\nb c", &g).tokenize().is_err());
    }

    #[test]
    fn f10_table_without_newline_rule_is_unchanged_across_lines() {
        // A grammar WITH a transition table but no NEWLINE rule: the mode set
        // by `a` (div) survives the line break, exactly as before the fix. So
        // `/b/` on the next line is SLASH NAME SLASH, not a REGEX.
        let g = parse_token_grammar(
            "\
NAME = /[a-z]+/
REGEX = /\\/[a-z]+\\//
group div:
  SLASH = \"/\"
transitions:
  on NAME -> set-mode div
",
        )
        .unwrap();
        let toks = GrammarLexer::new("a\n/b/", &g).tokenize().unwrap();
        assert_eq!(
            names(&toks),
            vec!["NAME", "NEWLINE", "SLASH", "NAME", "SLASH"]
        );
    }

    #[test]
    fn f10_newline_rule_cannot_fire_when_skip_consumes_newlines() {
        // Lesson `skip-pattern-ordering-affects-newline-emission`: a skip
        // pattern that eats `\n` means no NEWLINE is ever emitted, so an
        // `on NEWLINE` rule has nothing to fire on and the mode carries over.
        let g = parse_token_grammar(
            "\
start_mode: beg
NAME = /[a-z]+/
QUESTION = \"?\"
group beg:
  CHAR = /\\?[a-z]/
skip:
  WS = /[ \\t\\n]+/
transitions:
  on NAME -> set-mode default
  on NEWLINE -> set-mode beg
",
        )
        .unwrap();
        let toks = GrammarLexer::new("x\n?a", &g).tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "QUESTION", "NAME"]);
    }

    #[test]
    fn f10_newline_emitted_while_skip_disabled_fires_multi_action_rule() {
        // With skip disabled (by `!`), the newline-eating skip pattern is not
        // consulted, so the `\n` becomes a built-in NEWLINE — whose rule both
        // resets the mode AND re-enables skip, in order.
        let g = parse_token_grammar(
            "\
start_mode: beg
NAME = /[a-z]+/
QUESTION = \"?\"
BANG = \"!\"
group beg:
  CHAR = /\\?[a-z]/
skip:
  WS = /[ \\t\\n]+/
transitions:
  on NAME -> set-mode default
  on BANG -> disable-skip
  on NEWLINE -> set-mode beg, enable-skip
",
        )
        .unwrap();
        assert!(validate_token_grammar(&g).is_empty());
        let toks = GrammarLexer::new("x!\n?a \n ?b", &g).tokenize().unwrap();
        // After the first NEWLINE, skip is back on: the later ` \n ` is
        // skipped trivia (no second NEWLINE), and `?b` follows `?a`'s CHAR
        // in `beg` mode (no NAME switched it to default).
        assert_eq!(
            names(&toks),
            vec!["NAME", "BANG", "NEWLINE", "CHAR", "CHAR"]
        );
    }

    #[test]
    fn f10_newline_transition_runs_alongside_a_callback() {
        // A registered F04 callback is still not invoked for the built-in
        // NEWLINE (unchanged), but the declarative table is.
        use std::cell::RefCell;
        use std::rc::Rc;
        let g = ruby_like_newline_grammar(
            "  on NAME -> set-mode default\n  on NEWLINE -> set-mode beg\n",
        );
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_cb = Rc::clone(&seen);
        let mut lexer = GrammarLexer::new("x\n?a", &g);
        lexer.set_on_token(Some(Box::new(move |t: &Token, _ctx: &mut LexerContext| {
            seen_cb
                .borrow_mut()
                .push(GrammarLexer::transition_key(t).to_string());
        })));
        let toks = lexer.tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "NEWLINE", "CHAR"]);
        assert_eq!(*seen.borrow(), vec!["NAME", "CHAR"]);
    }

    #[test]
    fn f10_newline_state_resets_between_tokenize_calls() {
        // The mode a NEWLINE rule sets must not leak into the next run: the
        // stack resets to start_mode at EOF, as for any other transition.
        let g = ruby_like_newline_grammar(
            // `on SEMI -> set-mode beg` keeps `beg` a flat (inheriting) mode.
            "  on NAME -> set-mode default\n  on SEMI -> set-mode beg\n  on NEWLINE -> set-mode hold\n",
        );
        let mut lexer = GrammarLexer::new("x\n", &g);
        let toks = lexer.tokenize().unwrap();
        assert_eq!(names(&toks), vec!["NAME", "NEWLINE"]);
        // The NEWLINE rule left the lexer in `hold` at EOF; the reset puts the
        // register back to `beg`, the declared start mode.
        assert_eq!(lexer.group_stack.to_vec(), vec!["beg".to_string()]);
    }

    // -----------------------------------------------------------------------
    // F12: snapshots share their stacks
    // -----------------------------------------------------------------------

    #[test]
    fn f12_snapshots_inside_deep_nesting_share_their_stacks() {
        // `${` pushes a group and a template depth; one snapshot per token.
        // With `Vec` stacks every snapshot copied both (tokens × depth);
        // persistent stacks share every node, so the distinct nodes across
        // all snapshots are only the ones the pushes created.
        let g = parse_token_grammar(
            "NAME = /[a-z]+/\nTEMPLATE_HEAD = \"${\"\nskip:\n  WS = /[ ]+/\n\
             group sub:\n  TEMPLATE_HEAD = \"${\"\n  TEMPLATE_TAIL = \"}\"\n  NAME = /[a-z]+/\n\
             transitions:\n  on TEMPLATE_HEAD -> push sub\n  on TEMPLATE_TAIL -> pop\n",
        )
        .unwrap();
        const DEPTH: usize = 200;
        const NAMES: usize = 1_000;
        let source = format!(
            "{}{}{}",
            "${".repeat(DEPTH),
            " a".repeat(NAMES),
            "}".repeat(DEPTH)
        );
        let mut lexer = GrammarLexer::new(&source, &g);
        let mut snaps = Vec::new();
        loop {
            snaps.push(lexer.snapshot().unwrap());
            if lexer.next_token_in_mode(None).unwrap().type_ == TokenType::Eof {
                break;
            }
        }
        assert_eq!(snaps.len(), 2 * DEPTH + NAMES + 1);
        let deepest = snaps.iter().map(|s| s.group_stack.len()).max().unwrap();
        assert_eq!(deepest, DEPTH + 1);
        assert_eq!(
            snaps.iter().map(|s| s.template_entry_depths.len()).max(),
            Some(DEPTH)
        );

        let mut group_nodes = HashSet::new();
        let mut depth_nodes = HashSet::new();
        let mut held = 0;
        for s in &snaps {
            held += s.group_stack.len() + s.template_entry_depths.len();
            group_nodes.extend(s.group_stack.node_addresses());
            depth_nodes.extend(s.template_entry_depths.node_addresses());
        }
        // Every snapshot "holds" its whole stacks (over 400,000 entries), but
        // only the DEPTH pushes (plus the start mode) ever made a node.
        assert!(held > NAMES * 2 * DEPTH, "{held}");
        assert_eq!(group_nodes.len(), DEPTH + 1);
        assert_eq!(depth_nodes.len(), DEPTH);
        // A snapshot's clone shares too.
        let copy = snaps[DEPTH + 1].clone();
        assert_eq!(
            copy.group_stack.node_addresses(),
            snaps[DEPTH + 1].group_stack.node_addresses()
        );
        // And the lexer's own stacks are back to the start state.
        assert_eq!(lexer.group_stack.to_vec(), ["default"]);
        assert!(lexer.template_entry_depths.is_empty());
    }

    // -----------------------------------------------------------------------
    // F12 scan cache
    // -----------------------------------------------------------------------

    /// Regex searches run so far on this thread.
    fn searches() -> usize {
        REGEX_SEARCHES.with(|n| n.get())
    }

    #[test]
    fn rewinding_never_repeats_a_scan_at_the_same_position_and_mode() {
        // `QS` reads the whole run of `a`s and fails, then `Q` takes one
        // char; `/* …` with no `*/` makes the skip pattern read to the end
        // too. Re-lexing after a restore must not read any of it again.
        let grammar = parse_token_grammar(
            "X = /x/\nQS = /\"[a-z]*\"/\nQ = /\"/\nNAME = /[a-z]+/\nSTAR = \"*\"\nSLASH = \"/\"\nskip:\n  WS = /[ ]+/\n  C = /\\/\\*[^!]*\\*\\//\ngroup m:\n  Y = /x/\n",
        )
        .unwrap();
        let source = format!("x \"{} /*{}", "a".repeat(5000), "b".repeat(5000));
        let mut lexer = GrammarLexer::new(&source, &grammar);
        let start = lexer.snapshot().unwrap();
        let lex_all = |lexer: &mut GrammarLexer, mode: Option<&str>| {
            let mut out = vec![lexer.next_token_in_mode(mode).unwrap()];
            while out.last().unwrap().type_ != TokenType::Eof {
                out.push(lexer.next_token_in_mode(None).unwrap());
            }
            out
        };
        let first = lex_all(&mut lexer, None);
        let mut expected = GrammarLexer::new(&source, &grammar).tokenize().unwrap();
        // Same tokens as `tokenize()` (which never touches the cache).
        assert_eq!(first.len(), expected.len());
        assert!(first.iter().zip(expected.drain(..)).all(|(a, b)| a == &b));
        for _ in 0..3 {
            lexer.restore(&start).unwrap();
            let before = searches();
            assert_eq!(lex_all(&mut lexer, None), first);
            assert_eq!(searches(), before, "a rewind repeated a scan");
        }
        // Another mode at the first position is a new key: scanned once,
        // then cached like the rest.
        lexer.restore(&start).unwrap();
        let before = searches();
        let in_m = lex_all(&mut lexer, Some("m"));
        assert_eq!(in_m[0].type_name.as_deref(), Some("Y"));
        let new_scans = searches() - before;
        assert!(new_scans > 0 && new_scans <= 2, "{new_scans}");
        lexer.restore(&start).unwrap();
        let before = searches();
        assert_eq!(lex_all(&mut lexer, Some("m")), in_m);
        assert_eq!(searches(), before);
    }

    /// Lex to EOF from `start` three times; the 2nd and 3rd must run no
    /// regex search. Returns the tokens.
    fn assert_rewinds_without_scanning(grammar: &TokenGrammar, source: &str) -> Vec<Token> {
        let mut lexer = GrammarLexer::new(source, grammar);
        let start = lexer.snapshot().unwrap();
        let lex_all = |lexer: &mut GrammarLexer| {
            let mut out = vec![lexer.next_token_in_mode(None).unwrap()];
            while out.last().unwrap().type_ != TokenType::Eof {
                out.push(lexer.next_token_in_mode(None).unwrap());
            }
            out
        };
        let first = lex_all(&mut lexer);
        assert_eq!(first, GrammarLexer::new(source, grammar).tokenize().unwrap());
        for _ in 0..2 {
            lexer.restore(&start).unwrap();
            let before = searches();
            assert_eq!(lex_all(&mut lexer), first);
            assert_eq!(searches(), before, "a rewind repeated a scan");
        }
        first
    }

    #[test]
    fn the_template_override_into_an_undefined_group_is_cached_too() {
        // A `TEMPLATE_HEAD` makes the effective group `template` -- which
        // this grammar does not define -- for every token at its brace
        // depth, so the long failing `QS` scan runs under that name.
        let grammar = parse_token_grammar(
            "TEMPLATE_HEAD = /t/\nQS = /\"[a-z]*\"/\nQ = /\"/\nNAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\n",
        )
        .unwrap();
        let source = format!("t \"{}", "a".repeat(5000));
        let tokens = assert_rewinds_without_scanning(&grammar, &source);
        assert_eq!(tokens[1].type_name.as_deref(), Some("Q"));
    }

    #[test]
    fn a_push_or_set_mode_to_an_undeclared_mode_is_cached_too() {
        // `parse_token_grammar` accepts a transition to a mode no group
        // declares (only validation flags it). `push` makes `zz` a nested
        // region; `set-mode` makes it a flat mode, which runs the default
        // patterns twice: the two reserved cache ids.
        for action in ["push zz", "set-mode zz"] {
            let grammar = parse_token_grammar(&format!(
                "K = /k/\nQS = /\"[a-z]*\"/\nQ = /\"/\nNAME = /[a-z]+/\nskip:\n  WS = /[ ]+/\ntransitions:\n  on K -> {action}\n"
            ))
            .unwrap();
            let source = format!("k \"{} k \"{}", "a".repeat(5000), "b".repeat(5000));
            let tokens = assert_rewinds_without_scanning(&grammar, &source);
            assert_eq!(tokens[1].type_name.as_deref(), Some("Q"), "{action}");
        }
    }

    #[test]
    fn tokenize_does_not_build_a_scan_cache() {
        let grammar = parse_token_grammar("X = /x/\nskip:\n  WS = /[ ]+/\n").unwrap();
        let mut lexer = GrammarLexer::new("x x", &grammar);
        lexer.tokenize().unwrap();
        assert!(lexer.scan_cache.is_none());
    }
}
