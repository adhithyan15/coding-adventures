//! # Rosie R0c: bounded raw literals and explicit ASCII classes
//!
//! A Rosie sequence is normally tokenized: boundaries are inserted between its
//! elements. Braces explicitly request a raw sequence; parentheses do not. This
//! profile accepts a solitary literal/class or a raw brace group only.
//! Its AST retains braces so later lowering cannot forget this distinction.
//!
//! Admission → exact shared-lexer ranges → nesting guard → shared grammar →
//! typed conversion. Only the shared grammar recognizes syntax. The flat guard
//! counts brace tokens before recursion, and conversion checks the already
//! recognized tree rather than implementing another source parser.
#[rustfmt::skip]
mod _grammar;
#[rustfmt::skip]
mod _tokens;
#[rustfmt::skip]
mod _choice_grammar;
#[rustfmt::skip]
mod _choice_tokens;
pub mod choices;
pub use choices::{parse_choices, ChoiceLimits, CHOICE_PROFILE};

pub mod cpu;
pub use cpu::{
    compile, compile_choices, translate, translate_choices, ChoiceCompileError, ChoiceOptions,
    CompileError, CompiledPattern, Options, Scope, Translation, CHOICE_MATCH_PROFILE,
    MATCH_PROFILE,
};

use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{LexicalError, LexicalLimits, LexicalPieceKind};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode, GrammarParser};
use std::ops::Range;

pub const PROFILE: &str = "rosie-v1.4.1-r0c-syntax";
pub const UPSTREAM_COMMIT: &str = "24dd25e12e650595bb9d37e2d4d12eb45408487a";
pub const MAX_SOURCE_BYTES: usize = 1 << 20;
pub const MAX_PIECES: usize = 1 << 16;
pub const MAX_NESTING: usize = 32;
pub const MAX_CLASS_ITEMS: usize = 1 << 16;
const MAX_PARSER_DEPTH: usize = 128;
const MAX_DESCRIPTOR_BYTES: usize = 16 << 20;
const MAX_COORDINATE_WORK: usize = 8 << 20;
const MAX_CONVERSION_WORK: usize = 4 << 20;

/// Independent logical limits. Every caller value is attenuated by a hard cap.
/// They bound admitted work, not recovery from process allocator exhaustion in
/// shared providers. Pieces include trivia/EOF and conservatively bound tokens.
#[derive(Clone, Copy, Debug)]
pub struct SourceLimits {
    pub max_source_bytes: usize,
    pub max_pieces: usize,
    pub max_descriptor_bytes: usize,
    pub max_coordinate_work: usize,
    pub max_nesting: usize,
    pub max_parser_depth: usize,
    pub max_literal_bytes: usize,
    /// Aggregate list members plus range endpoints across all raw groups.
    pub max_class_items: usize,
    pub max_ast_nodes: usize,
    /// One unit per visited CST node/token and per decoded ASCII byte.
    /// The opt-in choice profile additionally admits child edges before storage.
    pub max_conversion_work: usize,
}
impl Default for SourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024,
            max_pieces: 16 * 1024,
            max_descriptor_bytes: MAX_DESCRIPTOR_BYTES,
            max_coordinate_work: MAX_COORDINATE_WORK,
            max_nesting: MAX_NESTING,
            max_parser_depth: MAX_PARSER_DEPTH,
            max_literal_bytes: 64 * 1024,
            max_class_items: 4096,
            max_ast_nodes: 16 * 1024,
            max_conversion_work: 256 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Syntax,
    UnsupportedProfile,
    AnalysisLimit,
    CoreRefusal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Admission,
    Lexing,
    Parsing,
    Conversion,
    Lowering,
}

/// Static messages and closed call-site identifiers never echo source/provider
/// errors. All spans are half-open UTF-8 byte ranges in this call's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub category: Category,
    pub phase: Phase,
    pub span: Range<usize>,
    pub message: &'static str,
    pub profile: &'static str,
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Diagnostic {}

/// Public, inert syntax descriptions. Constructing one grants no checked-IR or
/// execution authority. RawGroup preserves its own braces and nested children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionKind {
    Literal(String),
    AsciiClass(AsciiClass),
    RawGroup(Vec<Expression>),
    /// Opt-in R0d only; legacy parsers never produce this variant.
    Choice(Vec<Expression>),
}
/// A class description is inert. Lists preserve source order; the lowering
/// boundary separately canonicalizes them for the checked VM's Set node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AsciiClass {
    List(Vec<u8>),
    Range { first: u8, last: u8 },
}
impl AsciiClass {
    fn item_count(&self) -> usize {
        match self {
            Self::List(items) => items.len(),
            Self::Range { .. } => 2,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expression {
    pub kind: ExpressionKind,
    pub span: Range<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syntax {
    pub profile: &'static str,
    pub root: Expression,
}

fn diagnostic(
    code: &'static str,
    category: Category,
    phase: Phase,
    span: Range<usize>,
    message: &'static str,
) -> Diagnostic {
    Diagnostic {
        code,
        category,
        phase,
        span,
        message,
        profile: PROFILE,
    }
}
fn core(phase: Phase, span: Range<usize>) -> Diagnostic {
    diagnostic(
        "SFX-ROS-010",
        Category::CoreRefusal,
        phase,
        span,
        "syntax provider or owned storage refused conversion",
    )
}
fn conversion_limit(span: Range<usize>) -> Diagnostic {
    diagnostic(
        "SFX-ROS-009",
        Category::AnalysisLimit,
        Phase::Conversion,
        span,
        "AST node or conversion work limit exceeded",
    )
}

/// Parse only the admitted syntax profile, with no host services or matcher.
///
/// ```
/// use safex_rosie::{parse, ExpressionKind, SourceLimits};
/// let syntax = parse("{\"hello\" \" world\"}", &SourceLimits::default()).unwrap();
/// assert!(matches!(syntax.root.kind, ExpressionKind::RawGroup(_)));
/// assert_eq!(syntax.root.span, 0..18);
/// ```
pub fn parse(source: &str, limits: &SourceLimits) -> Result<Syntax, Diagnostic> {
    parse_under(source, limits, Rule::Sound)
}

/// Owned test-only failures, not mutation of a shared provider or allocator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Sound,
    #[cfg(test)]
    ShiftSpan,
    #[cfg(test)]
    FlattenRaw,
    #[cfg(test)]
    DropTrailing,
    #[cfg(test)]
    WrongEscape,
    #[cfg(test)]
    IgnoreNesting,
    #[cfg(test)]
    BadOrdinal,
    #[cfg(test)]
    BadRange,
    #[cfg(test)]
    BadKind,
    #[cfg(test)]
    RefuseStorage,
    #[cfg(test)]
    OmitClassBudget,
    #[cfg(test)]
    WrongClassData,
    #[cfg(test)]
    RefuseClassStorage,
}

fn lexical_diagnostic(error: LexicalError, bytes: usize) -> Diagnostic {
    match error {
        LexicalError::Limit(_) => diagnostic(
            "SFX-ROS-002",
            Category::AnalysisLimit,
            Phase::Lexing,
            0..bytes,
            "lexical piece, descriptor or coordinate limit exceeded",
        ),
        LexicalError::Lex(_) => diagnostic(
            "SFX-ROS-005",
            Category::Syntax,
            Phase::Lexing,
            0..bytes,
            "source could not be tokenized in R0a",
        ),
        _ => core(Phase::Lexing, 0..bytes),
    }
}

/// Shared lexing uses enum kinds for familiar punctuation and custom names for
/// new tokens. A missing custom name therefore does not mean a missing brace.
fn has_kind(token: &Token, expected: &str) -> bool {
    match token.type_name.as_deref() {
        Some(name) => name == expected,
        None => matches!(
            (&token.type_, expected),
            (TokenType::LBrace, "LBRACE")
                | (TokenType::RBrace, "RBRACE")
                | (TokenType::Slash, "SLASH")
        ),
    }
}

/// Owned in-memory table/guard boundary shared by both syntax profiles.
#[derive(Clone, Copy)]
struct SyntaxTables {
    tokens: fn() -> grammar_tools::token_grammar::TokenGrammar,
    parser: fn() -> grammar_tools::parser_grammar::ParserGrammar,
}
struct Recognized {
    tokens: Vec<Token>,
    spans: Vec<Range<usize>>,
    tree: GrammarASTNode,
}
type AdmissionGuard<'a> = dyn Fn(&[Token], &[Range<usize>]) -> Result<(), Diagnostic> + 'a;
fn recognize(
    source: &str,
    limits: &SourceLimits,
    _rule: Rule,
    tables: SyntaxTables,
    extra_guard: &AdmissionGuard<'_>,
) -> Result<Recognized, Diagnostic> {
    let bound = limits.max_source_bytes.min(MAX_SOURCE_BYTES);
    if source.len() > bound {
        let mut at = bound;
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        return Err(diagnostic(
            "SFX-ROS-001",
            Category::AnalysisLimit,
            Phase::Admission,
            at..at,
            "source byte limit exceeded",
        ));
    }
    let grammar = (tables.tokens)();
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &grammar,
        LexicalLimits {
            max_source_bytes: bound,
            max_pieces: limits.max_pieces.min(MAX_PIECES),
            max_retained_bytes: limits.max_descriptor_bytes.min(MAX_DESCRIPTOR_BYTES),
            max_work: limits.max_coordinate_work.min(MAX_COORDINATE_WORK),
        },
    )
    .map_err(|error| lexical_diagnostic(error, source.len()))?;
    let mut intervals = Vec::new();
    intervals
        .try_reserve_exact(snapshot.tokens().len())
        .map_err(|_| core(Phase::Lexing, 0..0))?;
    intervals.resize(snapshot.tokens().len(), None);
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(index) | LexicalPieceKind::Eof(index) = piece.kind {
            #[cfg(test)]
            let index = if _rule == Rule::BadOrdinal {
                usize::MAX
            } else {
                index
            };
            let slot = intervals
                .get_mut(index)
                .ok_or_else(|| core(Phase::Lexing, 0..0))?;
            if slot.is_some() {
                return Err(core(Phase::Lexing, 0..0));
            }
            *slot = Some(piece.range.start.byte_offset..piece.range.end.byte_offset);
        }
    }
    let spans: Vec<_> = intervals
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| core(Phase::Lexing, 0..0))?;
    #[allow(unused_mut)]
    let mut tokens = snapshot.into_tokens();
    #[allow(unused_mut)]
    let mut spans = spans;
    #[cfg(test)]
    if _rule == Rule::DropTrailing && tokens.len() > 2 {
        tokens.remove(tokens.len() - 2);
        spans.remove(spans.len() - 2);
    }
    guard_nesting(&tokens, &spans, limits.max_nesting.min(MAX_NESTING), _rule)?;
    extra_guard(&tokens, &spans)?;
    let tree = GrammarParser::new(tokens.clone(), (tables.parser)())
        .with_max_depth(limits.max_parser_depth.min(MAX_PARSER_DEPTH))
        .parse()
        .map_err(|error| {
            let mut span = tokens
                .iter()
                .position(|t| *t == error.token)
                .and_then(|i| spans.get(i))
                .cloned()
                .unwrap_or(source.len()..source.len());
            // An unclosed quote or class holds everything it swallowed; report
            // the delimiter. A class is outside the profile either way, since
            // upstream classes can nest and span lines.
            let kind = error.token.type_name.as_deref();
            let open_quote = kind == Some("UNTERMINATED");
            if open_quote || kind == Some("UNTERMINATED_CLASS") {
                span.end = span.end.min(span.start + 1);
            }
            if error.is_depth_exceeded() {
                diagnostic(
                    "SFX-ROS-008",
                    Category::AnalysisLimit,
                    Phase::Parsing,
                    span,
                    "shared parser depth limit exceeded",
                )
            } else if error.token.type_ == TokenType::Eof
                || open_quote
                || matches!(error.token.value.as_str(), "{" | "}")
            {
                diagnostic(
                    "SFX-ROS-005",
                    Category::Syntax,
                    Phase::Parsing,
                    span,
                    "a complete literal or nonempty raw group was expected",
                )
            } else {
                diagnostic(
                    "SFX-ROS-003",
                    Category::UnsupportedProfile,
                    Phase::Parsing,
                    span,
                    "outside the raw profile; upstream validity is not determined",
                )
            }
        })?;
    Ok(Recognized {
        tokens,
        spans,
        tree,
    })
}

fn parse_under(source: &str, limits: &SourceLimits, _rule: Rule) -> Result<Syntax, Diagnostic> {
    let Recognized {
        tokens,
        spans,
        tree,
    } = recognize(
        source,
        limits,
        _rule,
        SyntaxTables {
            tokens: _tokens::token_grammar,
            parser: _grammar::parser_grammar,
        },
        &|_, _| Ok(()),
    )?;
    let mut converter = Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        total: 0,
        class_items: 0,
        nodes: 0,
        work: 0,
        limits,
        _rule,
    };
    let root = converter.convert(&tree)?;
    if converter.at + 1 != tokens.len() || tokens[converter.at].type_ != TokenType::Eof {
        return Err(core(Phase::Conversion, 0..0));
    }
    Ok(Syntax {
        profile: PROFILE,
        root,
    })
}

/// Count only emitted brace tokens, so braces inside strings do not affect the
/// guard. This is admission, not a second syntax recognizer: imbalance is left
/// to the shared grammar and an extra closing brace cannot increase depth.
fn guard_nesting(
    tokens: &[Token],
    spans: &[Range<usize>],
    bound: usize,
    _rule: Rule,
) -> Result<(), Diagnostic> {
    let mut depth = 0usize;
    for (token, span) in tokens.iter().zip(spans) {
        if has_kind(token, "LBRACE") {
            depth += 1;
            #[cfg(test)]
            if _rule == Rule::IgnoreNesting {
                continue;
            }
            if depth > bound {
                return Err(diagnostic(
                    "SFX-ROS-007",
                    Category::AnalysisLimit,
                    Phase::Admission,
                    span.clone(),
                    "raw-group nesting limit exceeded",
                ));
            }
        } else if has_kind(token, "RBRACE") {
            depth = depth.saturating_sub(1);
        }
    }
    Ok(())
}

struct Converter<'a> {
    source: &'a str,
    tokens: &'a [Token],
    spans: &'a [Range<usize>],
    at: usize,
    total: usize,
    class_items: usize,
    nodes: usize,
    work: usize,
    limits: &'a SourceLimits,
    _rule: Rule,
}
impl Converter<'_> {
    fn charge(&mut self, span: Range<usize>) -> Result<(), Diagnostic> {
        if self.work >= self.limits.max_conversion_work.min(MAX_CONVERSION_WORK) {
            return Err(conversion_limit(span));
        }
        self.work += 1;
        Ok(())
    }
    fn node(&mut self, span: Range<usize>) -> Result<(), Diagnostic> {
        if self.nodes >= self.limits.max_ast_nodes.min(MAX_PIECES) {
            return Err(conversion_limit(span));
        }
        self.nodes += 1;
        Ok(())
    }
    fn take(&mut self, child: &ASTNodeOrToken, expected: &str) -> Result<Range<usize>, Diagnostic> {
        let ASTNodeOrToken::Token(token) = child else {
            return Err(core(Phase::Conversion, 0..0));
        };
        #[allow(unused_mut)]
        let mut span = self
            .spans
            .get(self.at)
            .cloned()
            .ok_or_else(|| core(Phase::Conversion, 0..0))?;
        #[cfg(test)]
        if self._rule == Rule::BadRange {
            span = usize::MAX..usize::MAX;
        }
        let kind_matches = has_kind(token, expected);
        #[cfg(test)]
        let kind_matches = kind_matches && self._rule != Rule::BadKind;
        if self.tokens.get(self.at) != Some(token)
            || !kind_matches
            || self.source.get(span.clone()) != Some(token.value.as_str())
        {
            return Err(core(Phase::Conversion, 0..0));
        }
        self.charge(span.clone())?;
        self.at += 1;
        Ok(span)
    }
    fn convert(&mut self, tree: &GrammarASTNode) -> Result<Expression, Diagnostic> {
        self.charge(0..0)?;
        match tree.rule_name.as_str() {
            "source" | "item" if tree.children.len() == 1 => {
                let ASTNodeOrToken::Node(child) = &tree.children[0] else {
                    return Err(core(Phase::Conversion, 0..0));
                };
                self.convert(child)
            }
            "literal" if tree.children.len() == 1 => {
                #[allow(unused_mut)]
                let mut span = self.take(&tree.children[0], "TEXT")?;
                self.node(span.clone())?;
                let value = self.decode(&span)?;
                #[cfg(test)]
                if self._rule == Rule::ShiftSpan {
                    span.start += 1;
                }
                Ok(Expression {
                    kind: ExpressionKind::Literal(value),
                    span,
                })
            }
            "ascii_class" if tree.children.len() == 1 => {
                let span = self.take(&tree.children[0], "CLASS")?;
                self.node(span.clone())?;
                let class = self.decode_class(&span)?;
                Ok(Expression {
                    kind: ExpressionKind::AsciiClass(class),
                    span,
                })
            }
            "raw_group" if tree.children.len() >= 3 => {
                let open = self.take(&tree.children[0], "LBRACE")?;
                self.node(open.clone())?;
                let mut children = Vec::new();
                for child in &tree.children[1..tree.children.len() - 1] {
                    let ASTNodeOrToken::Node(item) = child else {
                        return Err(core(Phase::Conversion, open));
                    };
                    if item.rule_name != "item" {
                        return Err(core(Phase::Conversion, open));
                    }
                    children
                        .try_reserve(1)
                        .map_err(|_| core(Phase::Conversion, open.clone()))?;
                    children.push(self.convert(item)?);
                }
                let close = self.take(&tree.children[tree.children.len() - 1], "RBRACE")?;
                #[cfg(test)]
                if self._rule == Rule::FlattenRaw && children.len() == 1 {
                    return Ok(children.remove(0));
                }
                Ok(Expression {
                    kind: ExpressionKind::RawGroup(children),
                    span: open.start..close.end,
                })
            }
            _ => Err(core(Phase::Conversion, 0..0)),
        }
    }
    /// Recognition has already consumed one complete class token. This data
    /// check accepts only the R0c list/range payload, with no nested grammar,
    /// escapes, complement or named-set interpretation. A fixed stack bitset
    /// catches duplicates before any class-owned allocation is attempted.
    fn decode_class(&mut self, span: &Range<usize>) -> Result<AsciiClass, Diagnostic> {
        let refuse = || {
            diagnostic(
                "SFX-ROS-014",
                Category::UnsupportedProfile,
                Phase::Conversion,
                span.clone(),
                "outside the bounded ASCII list/range profile",
            )
        };
        let raw = self
            .source
            .get(span.clone())
            .ok_or_else(|| core(Phase::Conversion, span.clone()))?;
        let inner = raw
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or_else(|| core(Phase::Conversion, span.clone()))?
            .as_bytes();
        self.charge(span.clone())?;
        self.charge(span.clone())?; // The two bracket bytes.
        if inner.is_empty() {
            return Err(refuse());
        }
        let range = inner.len() == 3 && inner[1] == b'-';
        let mut seen = [false; 128];
        for (index, &byte) in inner.iter().enumerate() {
            self.charge(span.clone())?;
            if range && index == 1 {
                continue;
            }
            if !(byte.is_ascii_alphanumeric() || byte == b'_') {
                return Err(refuse());
            }
            if seen[usize::from(byte)] {
                return Err(refuse());
            }
            seen[usize::from(byte)] = true;
        }
        if range && inner[0] >= inner[2] {
            return Err(refuse());
        }
        let items = if range { 2 } else { inner.len() };
        let fits = items
            <= self
                .limits
                .max_class_items
                .min(MAX_CLASS_ITEMS)
                .saturating_sub(self.class_items);
        #[cfg(test)]
        let fits = fits || self._rule == Rule::OmitClassBudget;
        if !fits {
            return Err(diagnostic(
                "SFX-ROS-015",
                Category::AnalysisLimit,
                Phase::Conversion,
                span.clone(),
                "aggregate class item limit exceeded",
            ));
        }
        self.class_items += items;
        if range {
            let last = inner[2];
            #[cfg(test)]
            let last = if self._rule == Rule::WrongClassData {
                last - 1
            } else {
                last
            };
            Ok(AsciiClass::Range {
                first: inner[0],
                last,
            })
        } else {
            let reserve = items;
            #[cfg(test)]
            let reserve = if self._rule == Rule::RefuseClassStorage {
                usize::MAX
            } else {
                reserve
            };
            let mut values = Vec::new();
            values
                .try_reserve_exact(reserve)
                .map_err(|_| core(Phase::Conversion, span.clone()))?;
            values.extend_from_slice(inner);
            #[cfg(test)]
            if self._rule == Rule::WrongClassData {
                values[0] = b'!';
            }
            Ok(AsciiClass::List(values))
        }
    }
    fn decode(&mut self, span: &Range<usize>) -> Result<String, Diagnostic> {
        let raw = self
            .source
            .get(span.clone())
            .ok_or_else(|| core(Phase::Conversion, 0..0))?;
        let inner = raw
            .get(1..raw.len().saturating_sub(1))
            .ok_or_else(|| core(Phase::Conversion, span.clone()))?;
        let refuse = || {
            diagnostic(
                "SFX-ROS-004",
                Category::UnsupportedProfile,
                Phase::Conversion,
                span.clone(),
                "R0a needs nonempty printable ASCII and only escaped quote or backslash",
            )
        };
        if inner.is_empty() {
            return Err(refuse());
        }
        let mut value = String::new();
        let mut bytes = inner.bytes();
        while let Some(first) = bytes.next() {
            let byte = if first == b'\\' {
                match bytes.next() {
                    Some(c @ (b'\\' | b'"')) => c,
                    _ => return Err(refuse()),
                }
            } else {
                first
            };
            if !(b' '..=b'~').contains(&byte) {
                return Err(refuse());
            }
            self.charge(span.clone())?;
            if self.total >= self.limits.max_literal_bytes.min(MAX_SOURCE_BYTES) {
                return Err(diagnostic(
                    "SFX-ROS-006",
                    Category::AnalysisLimit,
                    Phase::Conversion,
                    span.clone(),
                    "decoded literal byte limit exceeded",
                ));
            }
            let reserve = 1;
            #[cfg(test)]
            let reserve = if self._rule == Rule::RefuseStorage {
                usize::MAX
            } else {
                reserve
            };
            value
                .try_reserve(reserve)
                .map_err(|_| core(Phase::Conversion, span.clone()))?;
            #[cfg(test)]
            let byte = if self._rule == Rule::WrongEscape && first == b'\\' {
                b'?'
            } else {
                byte
            };
            value.push(char::from(byte));
            self.total += 1;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod class_tests;
#[cfg(test)]
mod tests;
