//! # Source → typed tree
//!
//! ```text
//!   &str
//!    │ size limit                 SFX-LIM-001
//!    │ lexical safety             SFX-LEX-002/004/006
//!    ▼
//!   shared grammar lexer          safex.tokens   SFX-LEX-001/005
//!    │ token limit, nesting limit SFX-LIM-002
//!    ▼
//!   shared grammar parser         safex.grammar  SFX-SYN-001
//!    ▼
//!   convert → ast::File           literals decoded  SFX-LEX-003
//! ```
//!
//! There is **no hand-written SafeX lexer or parser** (SAFEX20 §3): the two
//! grammar files are compiled by `grammar-tools` into `_tokens.rs` and
//! `_grammar.rs`, and `tests/grammar.rs` fails if they drift.
//!
//! ## Why nesting is bounded before parsing (CWE-674)
//!
//! The shared parser is recursive descent: `((((…))))` recurses once per
//! level, and a stack overflow kills the process. So the depth of nesting is
//! first measured on the **flat token list**, with a loop, and refused above
//! [`MAX_NESTING`]. What can nest is exactly:
//!
//! | Construct | Counted by |
//! |---|---|
//! | indented blocks | `INDENT` / `DEDENT` |
//! | parentheses | `(` / `)` |
//! | prefix words: `optional X`, `N of X`, `after X`, … | the words below |
//!
//! Prefix words accumulate along one step and reset at the next one.

use crate::ast::{self, *};
use crate::diag::{quoted, Code, Diagnostic, Diagnostics, Span};
use crate::{_grammar, _tokens, lexsafe};
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};

/// The deepest nesting any source may have. It is a hard ceiling: the parser
/// recurses, so no configuration can raise it.
pub const MAX_NESTING: usize = 32;

/// The parser's own backstop, in grammar rules. A source level costs at most
/// five (`step`, `suffixed`, `core`, the construct, and a block's `steps`).
const MAX_RULE_DEPTH: usize = 5 * MAX_NESTING + 16;

/// The largest source any configuration may admit.
pub const MAX_SOURCE_CEILING: usize = 1 << 20;

/// The most tokens any configuration may admit.
pub const MAX_TOKENS_CEILING: usize = 1 << 16;

/// How much more source is lexed between two looks at the token count.
const LEX_STEP: usize = 16 * 1024;

/// Limits on the source text itself (CWE-400).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceLimits {
    /// UTF-8 bytes. Capped at [`MAX_SOURCE_CEILING`].
    pub max_source_bytes: usize,
    /// Tokens, including layout tokens. Capped at [`MAX_TOKENS_CEILING`].
    pub max_tokens: usize,
    /// Nesting depth. Capped at [`MAX_NESTING`].
    pub max_nesting: usize,
}

impl Default for SourceLimits {
    fn default() -> Self {
        SourceLimits {
            max_source_bytes: 64 * 1024,
            max_tokens: 16 * 1024,
            max_nesting: MAX_NESTING,
        }
    }
}

/// Parse bytes, refusing anything that is not UTF-8.
///
/// # Errors
///
/// As [`parse`], and `SFX-LEX-001` for invalid UTF-8.
pub fn parse_bytes(source: &[u8], limits: &SourceLimits) -> Result<File, Diagnostics> {
    check_size(source.len(), limits)?;
    match std::str::from_utf8(source) {
        Ok(text) => parse(text, limits),
        Err(e) => {
            let at = e.valid_up_to();
            Err(Diagnostic::new(
                Code::LexCharacter,
                Span {
                    start: at,
                    end: at + 1,
                },
                "the source is not UTF-8",
            )
            .into())
        }
    }
}

fn check_size(bytes: usize, limits: &SourceLimits) -> Result<(), Diagnostics> {
    let max = limits.max_source_bytes.min(MAX_SOURCE_CEILING);
    if bytes > max {
        return Err(Diagnostic::new(
            Code::SourceTooLarge,
            Span {
                start: max,
                end: max,
            },
            format!("the source is {bytes} bytes; the limit is {max}"),
        )
        .into());
    }
    Ok(())
}

/// Parse SafeX source into its typed tree. This checks syntax only; the
/// language's rules are [`crate::compile`]'s.
///
/// # Errors
///
/// `SFX-LIM-001/002`, `SFX-LEX-*`, `SFX-SYN-001`, `SFX-NAME-001`.
pub fn parse(source: &str, limits: &SourceLimits) -> Result<File, Diagnostics> {
    parse_counted(source, limits).map(|(file, _)| file)
}

/// [`parse`], and how many tokens the source has: the linker shares one token
/// budget between a file and its modules.
pub(crate) fn parse_counted(
    source: &str,
    limits: &SourceLimits,
) -> Result<(File, usize), Diagnostics> {
    parse_stages(source, limits, None)
}

/// [`parse`], telling `sink` (for source that parses) the token kinds in order
/// and the grammar rules entered ([`crate::observe`]).
#[cfg(feature = "observe")]
pub(crate) fn parse_observed(
    source: &str,
    limits: &SourceLimits,
    sink: &mut dyn FnMut(&str),
) -> Result<File, Diagnostics> {
    parse_stages(source, limits, Some(sink)).map(|(file, _)| file)
}

fn parse_stages(
    source: &str,
    limits: &SourceLimits,
    sink: Option<&mut dyn FnMut(&str)>,
) -> Result<(File, usize), Diagnostics> {
    check_size(source.len(), limits)?;
    let unsafe_characters = lexsafe::scan(source);
    if !unsafe_characters.is_empty() {
        return Err(Diagnostics(unsafe_characters));
    }
    let positions = Positions::new(source);
    version_line(source, &positions)?;
    let max_tokens = limits.max_tokens.min(MAX_TOKENS_CEILING);
    count_tokens(source, max_tokens, &positions)?;
    let tokens = tokenize(source, &positions)?;
    if tokens.len() > max_tokens {
        return Err(too_many_tokens(
            max_tokens,
            positions.span(&tokens[max_tokens]),
        ));
    }
    check_nesting(&tokens, limits.max_nesting.min(MAX_NESTING), &positions)?;
    reserved_names(&tokens, &positions)?;
    let count = tokens.len();
    // Held back until the parse succeeds: the fuzzer should not keep broken
    // text merely for the order of its tokens.
    let pairs: Vec<String> = match sink {
        Some(_) => tokens
            .windows(2)
            .map(|pair| format!("token:{}>{}", token_kind(&pair[0]), token_kind(&pair[1])))
            .collect(),
        None => Vec::new(),
    };
    let tree = GrammarParser::new(tokens, _grammar::parser_grammar())
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|e| {
            let span = positions.span(&e.token);
            if e.is_depth_exceeded() {
                Diagnostic::new(Code::TooComplex, span, "the source nests too deeply")
            } else if e.message.starts_with("parse tree too large") {
                Diagnostic::new(Code::TooComplex, span, "the parse tree is too large")
            } else {
                let what = match e.token.type_ {
                    TokenType::Eof => "the end of the source".to_owned(),
                    TokenType::Newline => "the end of the line".to_owned(),
                    TokenType::Indent => "an indented block".to_owned(),
                    TokenType::Dedent => "the end of a block".to_owned(),
                    _ => quoted(&e.token.value),
                };
                Diagnostic::new(Code::Syntax, span, format!("{what} was not expected here"))
            }
        })?;
    if let Some(sink) = sink {
        pairs.iter().for_each(|pair| sink(pair));
        let mut stack = vec![&tree];
        while let Some(node) = stack.pop() {
            for child in nodes(node) {
                sink(&format!("rule:{}>{}", node.rule_name, child.rule_name));
                stack.push(child);
            }
            for word in words(node) {
                sink(&format!("word:{}>{}", node.rule_name, token_kind(word)));
            }
        }
    }
    let file = Converter {
        positions: &positions,
    }
    .file(&tree)?;
    Ok((file, count))
}

/// A token's kind, never its text, except for the language's own words.
#[cfg_attr(not(feature = "observe"), allow(dead_code))]
fn token_kind(token: &Token) -> &str {
    match (&token.type_name, token.type_) {
        (_, TokenType::Keyword) => &token.value,
        (Some(name), _) => name,
        (None, _) => "other",
    }
}

/// The most bytes of each of the first two words the version check lexes:
/// enough for `safex` and for any number that could be `1`.
const VERSION_WORD: usize = 16;

/// A module of a later language version is refused before the rest of it is
/// read, since its syntax may be unknown here (SAFEX23 §7.1). Only the first
/// two words of the first line that says something are lexed, by the shared
/// lexer, so the answer does not depend on how far apart they stand, and
/// lexing a long line never comes before the token budget (LOW-5).
fn version_line(source: &str, positions: &Positions<'_>) -> Result<(), Diagnostics> {
    crate::work::tick(source.len());
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            start += line.len();
            continue;
        }
        let head: Vec<&str> = text
            .split_ascii_whitespace()
            .take(2)
            .map(cut_word)
            .collect();
        let head = head.join(" ");
        let grammar = _tokens::token_grammar();
        let Ok(tokens) = GrammarLexer::new(&head, &grammar).tokenize() else {
            return Ok(());
        };
        let mut words = tokens.iter().filter(|t| t.type_ != TokenType::Indent);
        let safex = words.next().is_some_and(|t| t.value == "safex");
        let number = words.next().filter(|t| t.type_ == TokenType::Number);
        match number {
            Some(n) if safex && n.value != "1" => {
                let span = Span {
                    start,
                    end: (start + line.trim_end().len()).min(positions.source.len()),
                };
                return Err(Diagnostic::new(
                    Code::LanguageVersion,
                    span,
                    "this core reads only `safex 1`",
                )
                .into());
            }
            _ => return Ok(()),
        }
    }
    Ok(())
}

fn cut_word(word: &str) -> &str {
    let mut at = word.len().min(VERSION_WORD);
    while !word.is_char_boundary(at) {
        at -= 1;
    }
    &word[..at]
}

/// Byte offsets for the lexer's (line, column) pairs, in constant time each.
struct Positions<'a> {
    source: &'a str,
    /// Byte offset of every character, then the length.
    offsets: Vec<usize>,
    /// The character index at which each line starts.
    lines: Vec<usize>,
}

impl<'a> Positions<'a> {
    fn new(source: &'a str) -> Self {
        crate::work::tick(source.len());
        let mut offsets = Vec::new();
        let mut lines = vec![0];
        for (index, (at, c)) in source.char_indices().enumerate() {
            offsets.push(at);
            if c == '\n' {
                lines.push(index + 1);
            }
        }
        offsets.push(source.len());
        Positions {
            source,
            offsets,
            lines,
        }
    }

    fn offset(&self, line: usize, column: usize) -> usize {
        let first = self.lines.get(line.saturating_sub(1)).copied();
        first
            .and_then(|f| self.offsets.get(f + column.saturating_sub(1)))
            .copied()
            .unwrap_or(self.source.len())
    }

    fn span(&self, token: &Token) -> Span {
        let start = self.offset(token.line, token.column);
        let length = match token.type_ {
            TokenType::Eof | TokenType::Newline | TokenType::Indent | TokenType::Dedent => 0,
            _ => token.value.len(),
        };
        Span {
            start,
            end: (start + length).min(self.source.len()),
        }
    }
}

fn tokenize(source: &str, positions: &Positions<'_>) -> Result<Vec<Token>, Diagnostics> {
    crate::work::tick(source.len());
    let grammar = _tokens::token_grammar();
    GrammarLexer::new(source, &grammar).tokenize().map_err(|e| {
        let start = positions.offset(e.line, e.column);
        let c = source[start..].chars().next();
        let span = Span {
            start,
            end: start + c.map_or(0, char::len_utf8),
        };
        let d = if e.message.contains("ndentation") {
            Diagnostic::new(
                Code::LexIndentation,
                span,
                "indent with spaces, to a level used above",
            )
        } else if c == Some('"') {
            Diagnostic::new(Code::LexCharacter, span, "this string has no closing quote")
        } else {
            let shown = c.map(|c| quoted(&c.to_string())).unwrap_or_default();
            Diagnostic::new(
                Code::LexCharacter,
                span,
                format!("{shown} cannot start anything in SafeX"),
            )
        };
        d.into()
    })
}

fn too_many_tokens(max: usize, at: Span) -> Diagnostics {
    Diagnostic::new(Code::TooComplex, at, format!("more than {max} tokens")).into()
}

/// Refuse a source with too many tokens **before** lexing all of it.
///
/// The shared lexer returns every token at once and cannot be stopped, so it
/// is given longer and longer prefixes, [`LEX_STEP`] bytes at a time. At most
/// `max` plus one step's worth of tokens is ever built. The layout tokens a
/// cut adds at the end, and a last token the cut may have split, are not
/// counted, so a prefix never counts more than the whole.
fn count_tokens(source: &str, max: usize, positions: &Positions<'_>) -> Result<(), Diagnostics> {
    let grammar = _tokens::token_grammar();
    let mut end = LEX_STEP;
    while end < source.len() {
        while !source.is_char_boundary(end) {
            end += 1;
        }
        // The prefix is lexed from its start.
        crate::work::tick(end);
        let tokens = GrammarLexer::new(&source[..end], &grammar)
            .tokenize()
            .or_else(|e| {
                // The cut may have split a string. Count what precedes the
                // failure; a real error is reported by the full lex.
                let at = positions.offset(e.line, e.column).min(end);
                GrammarLexer::new(&source[..at], &grammar).tokenize()
            });
        if let Ok(tokens) = tokens {
            let layout = |t: &Token| {
                matches!(
                    t.type_,
                    TokenType::Eof | TokenType::Newline | TokenType::Dedent
                )
            };
            let real = tokens.len() - tokens.iter().rev().take_while(|t| layout(t)).count();
            let certain = real.saturating_sub(1);
            if certain > max {
                return Err(too_many_tokens(max, positions.span(&tokens[max])));
            }
        }
        end += LEX_STEP;
    }
    Ok(())
}

/// Measure nesting on the flat token list (see the module notes).
fn check_nesting(
    tokens: &[Token],
    max: usize,
    positions: &Positions<'_>,
) -> Result<(), Diagnostics> {
    let mut indent = 0_usize;
    // Prefix words seen so far, one entry per open parenthesis plus one.
    let mut prefixes = vec![0_usize];
    let mut total_prefixes = 0_usize;
    // Inside the literals of a `one of` list, whose commas separate items of
    // the list and not steps.
    let mut in_list = false;
    for (i, token) in tokens.iter().enumerate() {
        crate::work::tick(1);
        let after_one = i > 0 && tokens[i - 1].value == "one";
        let next_is_text = tokens
            .get(i + 1)
            .is_some_and(|t| t.type_name.as_deref() == Some("TEXT"));
        if token.value == "of" && after_one {
            in_list = true;
            continue;
        }
        if in_list {
            if token.type_name.as_deref() == Some("TEXT") || (token.value == "," && next_is_text) {
                continue;
            }
            in_list = false;
        }
        let reset = |prefixes: &mut Vec<usize>, total: &mut usize| {
            if let Some(last) = prefixes.last_mut() {
                *total -= *last;
                *last = 0;
            }
        };
        match token.type_ {
            TokenType::Indent => {
                indent += 1;
                reset(&mut prefixes, &mut total_prefixes);
            }
            TokenType::Dedent => {
                indent = indent.saturating_sub(1);
                reset(&mut prefixes, &mut total_prefixes);
            }
            TokenType::Newline => reset(&mut prefixes, &mut total_prefixes),
            _ => match token.value.as_str() {
                "(" => prefixes.push(0),
                ")" => {
                    if prefixes.len() > 1 {
                        total_prefixes -= prefixes.pop().unwrap_or(0);
                    }
                }
                "," => {
                    // These commas continue the step they are in.
                    let next = tokens.get(i + 1).map_or("", |t| t.value.as_str());
                    // `, at most D deep` and `, at least N long`.
                    let measure = next == "at"
                        && tokens
                            .get(i + 4)
                            .is_some_and(|t| t.value == "deep" || t.value == "long");
                    let continues = matches!(
                        next,
                        "containing" | "separated" | "where" | "except" | "repeated" | "trimmed"
                    ) || measure;
                    if !continues {
                        reset(&mut prefixes, &mut total_prefixes);
                    }
                }
                "optional" | "of" | "after" | "before" | "capture" | "nested" | "wrapped"
                | "either" | "many" => {
                    if let Some(last) = prefixes.last_mut() {
                        *last += 1;
                        total_prefixes += 1;
                    }
                }
                _ => {}
            },
        }
        // The pattern body's own indentation is not a level of nesting.
        if indent.saturating_sub(1) + (prefixes.len() - 1) + total_prefixes > max {
            return Err(Diagnostic::new(
                Code::TooComplex,
                positions.span(token),
                format!("the source nests more than {max} deep"),
            )
            .into());
        }
    }
    Ok(())
}

/// `capture text: …` would otherwise be a bare syntax error.
fn reserved_names(tokens: &[Token], positions: &Positions<'_>) -> Result<(), Diagnostics> {
    crate::work::tick(tokens.len());
    for pair in tokens.windows(2) {
        let introduces = matches!(pair[0].value.as_str(), "pattern" | "parameter" | "capture")
            && pair[0].type_ == TokenType::Keyword;
        if introduces && pair[1].type_ == TokenType::Keyword {
            return Err(Diagnostic::new(
                Code::ReservedName,
                positions.span(&pair[1]),
                format!(
                    "{} is a keyword and cannot be a name",
                    quoted(&pair[1].value)
                ),
            )
            .into());
        }
    }
    reserved_snippet_names(tokens, positions)
}

/// The names SAFEX23 introduces may not be keywords either (`SFX-COMP-005`).
fn reserved_snippet_names(tokens: &[Token], positions: &Positions<'_>) -> Result<(), Diagnostics> {
    crate::work::tick(tokens.len());
    let refuse = |t: &Token| {
        Err(Diagnostic::new(
            Code::ReservedSnippetName,
            positions.span(t),
            format!("{} is a keyword and cannot be a name", quoted(&t.value)),
        )
        .into())
    };
    let mut importing = false;
    let mut formals = false;
    for (i, token) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1);
        match token.value.as_str() {
            "use" if token.type_ == TokenType::Keyword => {
                importing = true;
                if let Some(t) = next.filter(|t| t.type_ == TokenType::Keyword) {
                    return refuse(t);
                }
            }
            "snippet" if token.type_ == TokenType::Keyword => {
                if let Some(t) = next.filter(|t| t.type_ == TokenType::Keyword) {
                    return refuse(t);
                }
                formals = tokens.get(i + 2).is_some_and(|t| t.value == "(");
            }
            "," if importing => {
                if let Some(t) = next.filter(|t| t.type_ == TokenType::Keyword) {
                    return refuse(t);
                }
            }
            "as" if importing => {
                if let Some(t) = next.filter(|t| t.type_ == TokenType::Keyword) {
                    return refuse(t);
                }
            }
            "(" | "," if formals => {
                if let Some(t) = next.filter(|t| t.type_ == TokenType::Keyword) {
                    return refuse(t);
                }
            }
            ")" | ":" => formals = false,
            _ => {}
        }
        if token.type_ == TokenType::Newline {
            importing = false;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Parse tree → typed tree
// ---------------------------------------------------------------------------

struct Converter<'p, 'a> {
    positions: &'p Positions<'a>,
}

/// The child rules of a node, in order.
fn nodes(node: &GrammarASTNode) -> impl Iterator<Item = &GrammarASTNode> {
    // Every child looked at is a step, so a walk repeated is counted again.
    node.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Node(n) => {
            crate::work::tick(1);
            Some(n)
        }
        ASTNodeOrToken::Token(_) => None,
    })
}

/// The direct tokens of a node, in order.
fn words(node: &GrammarASTNode) -> impl Iterator<Item = &Token> {
    node.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Token(t) => {
            crate::work::tick(1);
            Some(t)
        }
        ASTNodeOrToken::Node(_) => None,
    })
}

fn has_word(node: &GrammarASTNode, word: &str) -> bool {
    words(node).any(|t| t.value == word)
}

/// The words joined, to tell `rest of line` from `rest of text`.
fn phrase(node: &GrammarASTNode) -> String {
    words(node)
        .map(|t| t.value.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Converter<'_, '_> {
    /// The source span of a node: its first to its last real token.
    fn span(&self, node: &GrammarASTNode) -> Span {
        let mut first: Option<Span> = None;
        let mut last = Span::default();
        let mut stack = vec![node];
        // Walk down the leftmost and then the rightmost edge; no full scan, so
        // a long list costs its depth, not its length.
        while let Some(n) = stack.pop() {
            match n.children.first() {
                Some(ASTNodeOrToken::Token(t)) => first = Some(self.positions.span(t)),
                Some(ASTNodeOrToken::Node(c)) => stack.push(c),
                None => {}
            }
        }
        let mut n = node;
        loop {
            let real = n.children.iter().rev().find(|c| match c {
                ASTNodeOrToken::Token(t) => {
                    // Layout and the separator after a step are not part of it.
                    !matches!(t.type_, TokenType::Newline | TokenType::Dedent)
                        && !(n.rule_name == "step_item" && t.value == ",")
                }
                ASTNodeOrToken::Node(_) => true,
            });
            match real {
                Some(ASTNodeOrToken::Token(t)) => {
                    last = self.positions.span(t);
                    break;
                }
                Some(ASTNodeOrToken::Node(c)) => n = c,
                None => break,
            }
        }
        first.map_or(last, |f| f.to(last))
    }

    /// An impossible shape: the grammar and this converter disagree.
    fn broken<T>(&self, node: &GrammarASTNode) -> Result<T, Diagnostics> {
        Err(Diagnostic::new(
            Code::Internal,
            self.span(node),
            format!("unexpected parse shape in rule {}", node.rule_name),
        )
        .into())
    }

    fn only<'n>(&self, node: &'n GrammarASTNode) -> Result<&'n GrammarASTNode, Diagnostics> {
        match nodes(node).next() {
            Some(n) => Ok(n),
            None => self.broken(node),
        }
    }

    fn token<'n>(&self, node: &'n GrammarASTNode, kind: &str) -> Result<&'n Token, Diagnostics> {
        match words(node).find(|t| t.type_name.as_deref() == Some(kind)) {
            Some(t) => Ok(t),
            None => self.broken(node),
        }
    }

    fn file(&self, root: &GrammarASTNode) -> Result<File, Diagnostics> {
        let mut file = File::default();
        for declaration in nodes(root) {
            if declaration.rule_name == "version_line" {
                // The text, not its value: `01` is not a version.
                let number = words(declaration).find(|t| t.type_ == TokenType::Number);
                if number.map(|t| t.value.as_str()) != Some("1") {
                    return Err(Diagnostic::new(
                        Code::LanguageVersion,
                        self.span(declaration),
                        "this core reads only `safex 1`",
                    )
                    .into());
                }
                file.version = Some(1);
                continue;
            }
            let d = self.only(declaration)?;
            if d.rule_name == "import" {
                file.imports.push(self.import(d)?);
                continue;
            }
            if d.rule_name == "snippet_decl" {
                file.snippets.push(self.snippet(d)?);
                continue;
            }
            if d.rule_name == "parameter_decl" {
                file.parameters.push(self.name(self.only(d)?)?);
                continue;
            }
            let mut name = None;
            let mut body = None;
            for child in nodes(d) {
                match child.rule_name.as_str() {
                    "name" => name = Some(self.name(child)?),
                    _ => body = Some(child),
                }
            }
            let (Some(name), Some(body)) = (name, body) else {
                return self.broken(d);
            };
            let mut scope = None;
            let mut steps = Vec::new();
            for child in nodes(body) {
                match child.rule_name.as_str() {
                    "scope" => {
                        scope = Some(match phrase(child).as_str() {
                            "whole text" => Scope::WholeText,
                            "anywhere in the text" => Scope::Anywhere,
                            "at the start of the text" => Scope::AtStart,
                            "each line" => Scope::EachLine,
                            _ => Scope::EachLineUnicode,
                        });
                    }
                    _ => steps = self.steps(child)?,
                }
            }
            file.patterns.push(PatternDecl { name, scope, steps });
        }
        Ok(file)
    }

    fn import(&self, node: &GrammarASTNode) -> Result<Import, Diagnostics> {
        let mut names = Vec::new();
        let mut prefix = None;
        for child in nodes(node) {
            if child.rule_name == "name" {
                prefix = Some(self.name(child)?);
                continue;
            }
            for item in nodes(child) {
                let mut parts = nodes(item);
                let Some(name) = parts.next() else {
                    return self.broken(item);
                };
                let alias = parts.next().map(|a| self.name(a)).transpose()?;
                names.push((self.name(name)?, alias));
            }
        }
        Ok(Import {
            span: self.span(node),
            module: self.text(self.token(node, "TEXT")?)?,
            names,
            prefix,
        })
    }

    fn snippet(&self, node: &GrammarASTNode) -> Result<SnippetDecl, Diagnostics> {
        let mut formals = Vec::new();
        let mut steps = Vec::new();
        for child in nodes(node) {
            match child.rule_name.as_str() {
                "name" => {}
                "formals" => {
                    formals = nodes(child)
                        .map(|n| self.name(n))
                        .collect::<Result<_, _>>()?;
                }
                _ => steps = self.steps(child)?,
            }
        }
        Ok(SnippetDecl {
            name: self.name_of(node)?,
            private: has_word(node, "private"),
            formals,
            steps,
        })
    }

    /// `name{.name}`, as one dotted name.
    fn reference(&self, node: &GrammarASTNode) -> Result<Name, Diagnostics> {
        let Some(found) = nodes(node).find(|n| n.rule_name == "ref") else {
            return self.broken(node);
        };
        let mut parts = nodes(found)
            .map(|n| self.name(n))
            .collect::<Result<Vec<_>, _>>()?;
        if parts.is_empty() {
            return self.broken(found);
        }
        let mut whole = parts.remove(0);
        for part in parts {
            whole.text.push('.');
            whole.text.push_str(&part.text);
            whole.span = whole.span.to(part.span);
        }
        Ok(whole)
    }

    fn name(&self, node: &GrammarASTNode) -> Result<Name, Diagnostics> {
        match words(node).next() {
            Some(t) => Ok(Name {
                text: t.value.clone(),
                span: self.positions.span(t),
            }),
            None => self.broken(node),
        }
    }

    fn name_of(&self, node: &GrammarASTNode) -> Result<Name, Diagnostics> {
        match nodes(node).find(|n| n.rule_name == "name") {
            Some(n) => self.name(n),
            None => self.broken(node),
        }
    }

    fn steps(&self, node: &GrammarASTNode) -> Result<Vec<Step>, Diagnostics> {
        let mut steps = Vec::new();
        for item in nodes(node) {
            // `step_item` holds a step, or one of the two blocks.
            let inner = self.only(item)?;
            steps.push(match inner.rule_name.as_str() {
                "either_block" => {
                    let mut branches = Vec::new();
                    for child in nodes(inner) {
                        let list = if child.rule_name == "or_block" {
                            self.only(child)?
                        } else {
                            child
                        };
                        branches.push(self.steps(list)?);
                    }
                    Step {
                        span: self.span(inner),
                        kind: StepKind::BlockEither(branches),
                    }
                }
                "all_block" => Step {
                    span: self.span(inner),
                    kind: StepKind::AllOf(self.steps(self.only(inner)?)?),
                },
                _ => self.step(inner)?,
            });
        }
        Ok(steps)
    }

    fn step(&self, node: &GrammarASTNode) -> Result<Step, Diagnostics> {
        let inner = self.only(node)?;
        if inner.rule_name == "inline_either" {
            let branches = nodes(inner)
                .map(|b| self.branch(b))
                .collect::<Result<_, _>>()?;
            return Ok(Step {
                span: self.span(inner),
                kind: StepKind::InlineEither(branches),
            });
        }
        self.suffixed(inner)
    }

    fn branch(&self, node: &GrammarASTNode) -> Result<Step, Diagnostics> {
        let mut parts: Vec<&GrammarASTNode> = nodes(node).collect();
        let Some(atom) = parts.pop() else {
            return self.broken(node);
        };
        let atom_inner = self.only(atom)?;
        let mut step = if atom_inner.rule_name == "set_atom" {
            let a = self.set_atom(atom_inner)?;
            self.atom_step(a, self.span(atom_inner))
        } else {
            self.core_inner(atom_inner)?
        };
        // Prefixes wrap from the inside out.
        for prefix in parts.into_iter().rev() {
            let span = self.span(prefix).to(step.span);
            let kind = match nodes(prefix).next() {
                Some(count) => StepKind::Repeat {
                    count: self.count(count)?,
                    item: Box::new(step),
                    separator: None,
                },
                None => StepKind::Optional(Box::new(step)),
            };
            step = Step { span, kind };
        }
        Ok(step)
    }

    fn suffixed(&self, node: &GrammarASTNode) -> Result<Step, Diagnostics> {
        let mut parts = nodes(node);
        let Some(core) = parts.next() else {
            return self.broken(node);
        };
        let mut step = self.core(core)?;
        for suffix in parts {
            let span = step.span.to(self.span(suffix));
            let kind = match suffix.rule_name.as_str() {
                "whole_word" => StepKind::WholeWord {
                    item: Box::new(step),
                    word: nodes(suffix).next().map(|s| self.set(s)).transpose()?,
                },
                "except_suffix" => StepKind::Except {
                    item: Box::new(step),
                    except: Box::new(self.core(self.only(suffix)?)?),
                },
                _ => StepKind::Separated {
                    item: Box::new(step),
                    separator: Box::new(self.core(self.only(suffix)?)?),
                },
            };
            step = Step { span, kind };
        }
        Ok(step)
    }

    fn core(&self, node: &GrammarASTNode) -> Result<Step, Diagnostics> {
        self.core_inner(self.only(node)?)
    }

    fn number(&self, node: &GrammarASTNode, index: usize) -> Result<u32, Diagnostics> {
        let Some(t) = words(node)
            .filter(|t| t.type_ == TokenType::Number)
            .nth(index)
        else {
            return self.broken(node);
        };
        t.value.parse().map_err(|_| {
            Diagnostic::new(
                Code::RepeatLimit,
                self.positions.span(t),
                "this number is too large",
            )
            .into()
        })
    }

    fn count(&self, node: &GrammarASTNode) -> Result<Count, Diagnostics> {
        let second = words(node).nth(1).map_or("", |t| t.value.as_str());
        Ok(match words(node).next().map(|t| t.value.as_str()) {
            Some("exactly") => Count::Exactly(self.number(node, 0)?),
            Some("between") => Count::Between(self.number(node, 0)?, self.number(node, 1)?),
            Some("at") if second == "least" => Count::AtLeast(self.number(node, 0)?),
            Some("at") => Count::AtMost(self.number(node, 0)?),
            _ => Count::Any,
        })
    }

    /// Decode a `TEXT` token: the quotes and the five escapes (SAFEX20 §3).
    fn text(&self, token: &Token) -> Result<String, Diagnostics> {
        let span = self.positions.span(token);
        let raw = token.value.get(1..token.value.len().saturating_sub(1));
        let Some(raw) = raw else {
            return Err(Diagnostic::new(Code::Internal, span, "a literal without quotes").into());
        };
        let bad = |from: usize, len: usize| {
            let start = span.start + 1 + from;
            Diagnostics::from(
                Diagnostic::new(
                    Code::LexEscape,
                    Span {
                        start,
                        end: (start + len).min(span.end),
                    },
                    "unknown or invalid escape",
                )
                .with_help("the escapes are \\\" \\\\ \\n \\t and \\u{1F600}"),
            )
        };
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.char_indices();
        while let Some((at, c)) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next().map(|(_, c)| c) {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    if chars.next().map(|(_, c)| c) != Some('{') {
                        return Err(bad(at, 2));
                    }
                    let mut value = 0_u32;
                    let mut digits = 0;
                    loop {
                        match chars.next().map(|(_, c)| c) {
                            Some('}') if digits > 0 => break,
                            Some(h) if digits < 6 => match h.to_digit(16) {
                                Some(d) => {
                                    value = value * 16 + d;
                                    digits += 1;
                                }
                                None => return Err(bad(at, 4)),
                            },
                            _ => return Err(bad(at, 4)),
                        }
                    }
                    match char::from_u32(value) {
                        Some(c) => out.push(c),
                        None => return Err(bad(at, digits + 4)),
                    }
                }
                _ => return Err(bad(at, 2)),
            }
        }
        Ok(out)
    }

    fn texts(&self, node: &GrammarASTNode) -> Result<Vec<String>, Diagnostics> {
        words(node)
            .filter(|t| t.type_name.as_deref() == Some("TEXT"))
            .map(|t| self.text(t))
            .collect()
    }

    fn set_atom(&self, node: &GrammarASTNode) -> Result<SetAtom, Diagnostics> {
        let inner = self.only(node)?;
        let kind = match inner.rule_name.as_str() {
            "literal" => {
                let text = self.text(self.token(inner, "TEXT")?)?;
                let case = if has_word(inner, "Unicode") {
                    Case::IgnoreUnicode
                } else if has_word(inner, "ignoring") {
                    Case::IgnoreAscii
                } else {
                    Case::Exact
                };
                AtomKind::Char(text, case)
            }
            "one_of" => AtomKind::OneOf(self.texts(inner)?),
            "range" => {
                let mut texts = self.texts(inner)?.into_iter();
                let (Some(from), Some(to)) = (texts.next(), texts.next()) else {
                    return self.broken(inner);
                };
                AtomKind::Range(from, to)
            }
            _ => {
                let words = phrase(inner);
                match NamedSet::ALL.iter().find(|s| s.words() == words) {
                    Some(&s) => AtomKind::Named(s),
                    None => return self.broken(inner),
                }
            }
        };
        Ok(SetAtom {
            span: self.span(inner),
            kind,
        })
    }

    /// A lone operand: a quoted string alone is a literal step, not a set.
    fn atom_step(&self, atom: SetAtom, span: Span) -> Step {
        let kind = match atom.kind {
            AtomKind::Char(text, case) => StepKind::Text(text, case),
            _ => StepKind::Set(SetExpr {
                first: atom,
                rest: Vec::new(),
            }),
        };
        Step { span, kind }
    }

    fn set(&self, node: &GrammarASTNode) -> Result<SetExpr, Diagnostics> {
        let mut parts = nodes(node);
        let Some(first) = parts.next() else {
            return self.broken(node);
        };
        let first = self.set_atom(first)?;
        let mut rest = Vec::new();
        while let Some(op) = parts.next() {
            let op = if has_word(op, "or") {
                SetOp::Or
            } else {
                SetOp::Except
            };
            let Some(atom) = parts.next() else {
                return self.broken(node);
            };
            rest.push((op, self.set_atom(atom)?));
        }
        Ok(SetExpr { first, rest })
    }

    fn core_inner(&self, node: &GrammarASTNode) -> Result<Step, Diagnostics> {
        let span = self.span(node);
        let child = |i: usize| match nodes(node).nth(i) {
            Some(n) => Ok(n),
            None => self.broken(node),
        };
        let literal = |i: usize| match self.texts(node)?.into_iter().nth(i) {
            Some(t) => Ok::<String, Diagnostics>(t),
            None => self.broken(node),
        };
        let kind = match node.rule_name.as_str() {
            "capture" => {
                let body = child(1)?;
                let inner = self.only(body)?;
                let (count, body) = if inner.rule_name == "count_capture" {
                    (true, self.core(self.only(inner)?)?)
                } else if inner.rule_name == "inline_either" {
                    // `body` is shaped like a step: one child to unwrap.
                    (false, self.step(body)?)
                } else {
                    (false, self.suffixed(inner)?)
                };
                StepKind::Capture {
                    name: self.name_of(node)?,
                    count,
                    body: Box::new(body),
                    trimmed: has_word(node, "trimmed"),
                }
            }
            "context" => StepKind::Context {
                behind: has_word(node, "after"),
                negated: has_word(node, "not"),
                child: Box::new(self.core(child(0)?)?),
            },
            "run_same" => StepKind::RunSame(self.number(node, 0)?),
            "wrapped" => StepKind::Wrapped {
                open: literal(0)?,
                close: literal(1)?,
                item: Box::new(self.core(child(0)?)?),
            },
            "optional" => StepKind::Optional(Box::new(self.core(child(0)?)?)),
            "same_count" | "at_least_as_many" => StepKind::SameCount {
                counted: Box::new(self.core(child(0)?)?),
                name: self.reference(node)?,
                at_least: node.rule_name == "at_least_as_many",
            },
            "same_text" => StepKind::SameText(self.reference(node)?),
            "same_name" => StepKind::SameName(self.reference(node)?),
            "use_step" => StepKind::Use {
                target: self.reference(node)?,
                args: nodes(node)
                    .filter(|n| n.rule_name == "step")
                    .map(|s| self.step(s))
                    .collect::<Result<_, _>>()?,
            },
            "param_text" => StepKind::Param(self.name_of(node)?),
            "repeat" => StepKind::Repeat {
                count: self.count(child(0)?)?,
                item: Box::new(self.core(child(1)?)?),
                separator: nodes(node)
                    .nth(2)
                    .map(|s| self.core(s).map(Box::new))
                    .transpose()?,
            },
            "nested" => StepKind::Nested {
                open: literal(0)?,
                close: literal(1)?,
                depth: self.number(node, 0)?,
                inner: Box::new(self.core(child(0)?)?),
            },
            "text_up_to" => {
                let stops = child(0)?;
                let stops = match nodes(stops).next() {
                    None => Stops::One(self.text(self.token(stops, "TEXT")?)?),
                    Some(n) if n.rule_name == "one_of" => Stops::OneOf(self.texts(n)?),
                    Some(n) => Stops::LineStartingWith(self.text(self.token(n, "TEXT")?)?),
                };
                StepKind::UpTo {
                    include: has_word(node, "including"),
                    stops,
                }
            }
            "group" => StepKind::Group(
                nodes(node)
                    .map(|s| self.step(s))
                    .collect::<Result<_, _>>()?,
            ),
            "position" => StepKind::Position(match phrase(node).as_str() {
                "start of line" => Anchor::StartOfLine,
                "end of line" => Anchor::EndOfLine,
                "start of text" => Anchor::StartOfText,
                _ => Anchor::EndOfText,
            }),
            "line_break" => StepKind::LineBreak {
                unicode: has_word(node, "unicode"),
            },
            "rest" => {
                if has_word(node, "line") {
                    StepKind::RestOfLine
                } else {
                    StepKind::RestOfText
                }
            }
            "plural" => {
                let words = phrase(node);
                match ast::Plural::ALL.iter().find(|p| p.words() == words) {
                    Some(&p) => StepKind::Plural(p),
                    None => return self.broken(node),
                }
            }
            "set" => {
                let set = self.set(node)?;
                if set.rest.is_empty() {
                    return Ok(self.atom_step(set.first, span));
                }
                StepKind::Set(set)
            }
            _ => return self.broken(node),
        };
        Ok(Step { span, kind })
    }
}
