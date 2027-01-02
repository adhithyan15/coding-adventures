//! # Pomsky: shared-grammar syntax and a checked CPU literal/ASCII-set profile
//!
//! P0a recognizes quoted-literal sequences; P0b lowers its nonempty literal
//! subset through the checked VM; P0c adds positive ASCII sets through a
//! separate CPU grammar. Broader Pomsky semantics remain separate.
//! The frontend never emits raw instructions or chooses a target backend.
//!
//! Source bytes are admitted before lexer ownership. The shared lexer's range
//! capture bounds descriptors/work before emitting pieces, including trivia and
//! EOF. Thus a piece budget also bounds tokens, conservatively: comments consume
//! pieces too. The flat grammar has a small fixed recursion bound. Literal
//! decoding happens only after full-input grammar recognition succeeds.
#[rustfmt::skip]
mod _grammar;
#[rustfmt::skip]
mod _tokens;

#[rustfmt::skip]
mod _cpu_grammar;
#[rustfmt::skip]
mod _cpu_tokens;
mod classes;
mod cpu;
#[rustfmt::skip]
mod _choice_grammar;
#[rustfmt::skip]
mod _choice_tokens;
mod choices;
pub use choices::{
    compile_choices, parse_choices, translate_choices, ChoiceCompileError, ChoiceExpression,
    ChoiceExpressionKind, ChoiceLimits, ChoiceOptions, ChoicePattern, ChoiceSyntax,
    CHOICE_MATCH_PROFILE,
};
pub use cpu::{
    compile, translate, CompileError, CompiledPattern, Options, Scope, Translation, MATCH_PROFILE,
};

use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{LexicalError, LexicalLimits, LexicalPieceKind};
use lexer::token::TokenType;
use parser::grammar_parser::GrammarParser;
use std::ops::Range;

/// Upstream identity and the narrower recognition profile are never implicit.
pub const PROFILE: &str = "pomsky-v0.12.0-p0a-syntax";
pub const UPSTREAM_COMMIT: &str = "7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3";
pub const MAX_SOURCE_BYTES: usize = 1 << 20;
pub const MAX_PIECES: usize = 1 << 16;

/// Independent caller limits, attenuated by hard ceilings. These are logical
/// admission bounds, not a promise to catch process allocator exhaustion.
#[derive(Clone, Copy, Debug)]
pub struct SourceLimits {
    pub max_source_bytes: usize,
    /// Includes every token, trivia piece and terminal EOF. Not just literals.
    pub max_pieces: usize,
    pub max_descriptor_bytes: usize,
    pub max_coordinate_work: usize,
    /// Total decoded UTF-8 bytes, across all literals in this one call.
    pub max_literal_bytes: usize,
    pub max_parser_depth: usize,
}
impl Default for SourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024,
            max_pieces: 16 * 1024,
            max_descriptor_bytes: 16 * 1024 * 1024,
            max_coordinate_work: 8 * 1024 * 1024,
            max_literal_bytes: 64 * 1024,
            max_parser_depth: 8,
        }
    }
}

/// Stable diagnostic categories; profile refusal never means a negative match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Syntax,
    UnsupportedSemantics,
    NotImplemented,
    AnalysisLimit,
    CoreRefusal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Lowering,
    Admission,
    Lexing,
    Parsing,
    Decoding,
}

/// Messages are static and do not quote untrusted source. Span is a half-open
/// UTF-8 byte range; a lexical budget refusal can conservatively name the source.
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

/// An inert syntax description. Public construction grants no execution rights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub value: String,
    /// Includes both original quotes; never measured from the decoded value.
    pub span: Range<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiteralSequence {
    pub profile: &'static str,
    pub literals: Vec<Literal>,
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

/// Parse only P0a quoted-literal syntax through the canonical shared grammar.
/// No host service, oracle process, resolver or external fallback is acquired.
///
/// ```
/// use safex_pomsky::{parse, SourceLimits};
/// let ast = parse("'hello'", &SourceLimits::default()).unwrap();
/// assert_eq!(ast.literals[0].value, "hello");
/// assert_eq!(ast.literals[0].span, 0..7);
/// ```
pub fn parse(source: &str, limits: &SourceLimits) -> Result<LiteralSequence, Diagnostic> {
    parse_rule(source, limits, Rule::Sound)
}

/// Faults are owned parameters, compiled out of the production choice set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    Sound,
    #[cfg(test)]
    CookRaw,
    #[cfg(test)]
    ShiftSpan,
    #[cfg(test)]
    DropTrailing,
    #[cfg(test)]
    BadOrdinal,
    #[cfg(test)]
    BadRange,
    #[cfg(test)]
    BadKind,
    #[cfg(test)]
    RefuseStorage,
}

/// The token an unclosed quote becomes. It holds the rest of the source.
fn unterminated(token: &lexer::token::Token) -> bool {
    token.type_name.as_deref() == Some("UNTERMINATED")
}

/// Report the unclosed quote itself, not everything it swallowed.
fn quote_span(span: Range<usize>) -> Range<usize> {
    span.start..span.end.min(span.start + 1)
}

/// A narrow pure boundary for typed shared-provider failures. Its messages do
/// not inherit arbitrary provider strings, which could contain raw source.
fn lexical_diagnostic(error: LexicalError, source_bytes: usize) -> Diagnostic {
    let (code, category, message) = match error {
        LexicalError::Limit(_) => (
            "SFX-POM-002",
            Category::AnalysisLimit,
            "lexical piece, descriptor or coordinate budget exceeded",
        ),
        LexicalError::Lex(_) => (
            "SFX-POM-005",
            Category::Syntax,
            "source could not be tokenized in P0a",
        ),
        _ => (
            "SFX-POM-008",
            Category::CoreRefusal,
            "shared lexer refused capture",
        ),
    };
    diagnostic(code, category, Phase::Lexing, 0..source_bytes, message)
}

fn parse_rule(
    source: &str,
    limits: &SourceLimits,
    _rule: Rule,
) -> Result<LiteralSequence, Diagnostic> {
    let source_bound = limits.max_source_bytes.min(MAX_SOURCE_BYTES);
    if source.len() > source_bound {
        let mut at = source_bound;
        while !source.is_char_boundary(at) {
            at -= 1;
        }
        return Err(diagnostic(
            "SFX-POM-001",
            Category::AnalysisLimit,
            Phase::Admission,
            at..at,
            "source byte limit exceeded",
        ));
    }
    let grammar = _tokens::token_grammar();
    let lexical = LexicalLimits {
        max_source_bytes: source_bound,
        max_pieces: limits.max_pieces.min(MAX_PIECES),
        max_retained_bytes: limits.max_descriptor_bytes.min(16 * 1024 * 1024),
        max_work: limits.max_coordinate_work.min(8 * 1024 * 1024),
    };
    let snapshot = GrammarLexer::tokenize_source_with_ranges(source, &grammar, lexical)
        .map_err(|error| lexical_diagnostic(error, source.len()))?;
    // The snapshot's private constructor binds intervals to this exact source.
    // Keep one range per original token ordinal; do not infer it from value,
    // line/column, or a reconstructed string (escapes/newlines change those).
    let mut spans = vec![0..0; snapshot.tokens().len()];
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(index) | LexicalPieceKind::Eof(index) = piece.kind {
            #[cfg(test)]
            let index = if _rule == Rule::BadOrdinal {
                usize::MAX
            } else {
                index
            };
            let span = spans.get_mut(index).ok_or_else(|| {
                diagnostic(
                    "SFX-POM-008",
                    Category::CoreRefusal,
                    Phase::Lexing,
                    0..0,
                    "shared lexer returned an inconsistent ordinal",
                )
            })?;
            *span = piece.range.start.byte_offset..piece.range.end.byte_offset;
        }
    }
    #[allow(unused_mut)] // Only owned test faults change this stream.
    let mut tokens = snapshot.into_tokens();
    #[cfg(test)]
    if _rule == Rule::DropTrailing && tokens.len() > 2 {
        let last = tokens.len() - 2;
        tokens.remove(last);
        spans.remove(last);
    }
    // A clone is bounded by the lexical piece ceiling; the original flat stream
    // remains available for exact ordinal-based decoding after recognition.
    let tree = GrammarParser::new(tokens.clone(), _grammar::parser_grammar())
        .with_max_depth(limits.max_parser_depth.min(16))
        .parse();
    if let Err(error) = tree {
        let index = tokens.iter().position(|token| *token == error.token);
        let span = index
            .and_then(|i| spans.get(i))
            .cloned()
            .unwrap_or(source.len()..source.len());
        let (code, category, message) = if error.is_depth_exceeded() {
            (
                "SFX-POM-007",
                Category::AnalysisLimit,
                "parser depth limit exceeded",
            )
        } else if error.token.type_ == TokenType::Eof || unterminated(&error.token) {
            (
                "SFX-POM-005",
                Category::Syntax,
                "quoted literal sequence expected",
            )
        } else {
            (
                "SFX-POM-003",
                Category::NotImplemented,
                "outside P0a syntax; upstream validity is not determined",
            )
        };
        let span = if unterminated(&error.token) {
            quote_span(span)
        } else {
            span
        };
        return Err(diagnostic(code, category, Phase::Parsing, span, message));
    }
    // The shared grammar has established that every non-EOF token is a literal.
    // This is semantic token decoding, not a second handwritten syntax parser.
    let mut literals = Vec::new();
    let mut total = 0_usize;
    #[allow(unused_mut)] // Only the span negative control changes this binding.
    for (token, mut span) in tokens.into_iter().zip(spans) {
        if token.type_ == TokenType::Eof {
            continue;
        }
        #[cfg(test)]
        if _rule == Rule::BadRange {
            span = usize::MAX..usize::MAX;
        }
        let raw = source.get(span.clone()).ok_or_else(|| {
            diagnostic(
                "SFX-POM-008",
                Category::CoreRefusal,
                Phase::Decoding,
                0..0,
                "literal range is inconsistent with source",
            )
        })?;
        let kind = token.type_name.as_deref();
        #[cfg(test)]
        let kind = if _rule == Rule::BadKind {
            Some("OTHER")
        } else {
            kind
        };
        let cooked = match kind {
            Some("RAW_TEXT") => false,
            Some("COOKED_TEXT") => true,
            _ => {
                return Err(diagnostic(
                    "SFX-POM-008",
                    Category::CoreRefusal,
                    Phase::Decoding,
                    span,
                    "unexpected token after grammar recognition",
                ))
            }
        };
        #[cfg(test)]
        let cooked = cooked || _rule == Rule::CookRaw;
        let value = decode(
            raw,
            cooked,
            &mut total,
            limits.max_literal_bytes.min(MAX_SOURCE_BYTES),
            &span,
            _rule,
        )?;
        #[cfg(test)]
        if _rule == Rule::ShiftSpan {
            span.start += 1;
        }
        literals.push(Literal { value, span });
    }
    Ok(LiteralSequence {
        profile: PROFILE,
        literals,
    })
}

fn decode(
    raw: &str,
    cooked: bool,
    total: &mut usize,
    bound: usize,
    span: &Range<usize>,
    _rule: Rule,
) -> Result<String, Diagnostic> {
    let inner = raw.get(1..raw.len().saturating_sub(1)).ok_or_else(|| {
        diagnostic(
            "SFX-POM-008",
            Category::CoreRefusal,
            Phase::Decoding,
            span.clone(),
            "invalid literal interval",
        )
    })?;
    let mut value = String::new();
    let mut chars = inner.char_indices();
    while let Some((offset, first)) = chars.next() {
        let c = if cooked && first == '\\' {
            match chars.next() {
                Some((_, c @ ('\\' | '"'))) => c,
                _ => {
                    return Err(diagnostic(
                        "SFX-POM-004",
                        Category::Syntax,
                        Phase::Decoding,
                        span.start + 1 + offset..span.start + 2 + offset,
                        "double quotes permit only escaped backslash and double quote",
                    ))
                }
            }
        } else {
            first
        };
        let next = total
            .checked_add(c.len_utf8())
            .filter(|n| *n <= bound)
            .ok_or_else(|| {
                diagnostic(
                    "SFX-POM-006",
                    Category::AnalysisLimit,
                    Phase::Decoding,
                    span.clone(),
                    "decoded literal byte limit exceeded",
                )
            })?;
        let reserve = c.len_utf8();
        // An owned capacity-overflow refusal exercises error handling without
        // changing the process allocator or attempting a huge allocation.
        #[cfg(test)]
        let reserve = if _rule == Rule::RefuseStorage {
            usize::MAX
        } else {
            reserve
        };
        value.try_reserve(reserve).map_err(|_| {
            diagnostic(
                "SFX-POM-008",
                Category::CoreRefusal,
                Phase::Decoding,
                span.clone(),
                "literal allocation refused",
            )
        })?;
        value.push(c);
        *total = next;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ascii_literal_and_representative_unicode_round_trips_with_exact_ranges() {
        let values = (0..=127).filter_map(char::from_u32).chain([
            'é',
            'λ',
            '\u{0085}',
            '\u{00a0}',
            '\u{2028}',
            '🙂',
            '\u{10ffff}',
        ]);
        for c in values {
            let escaped = match c {
                '\\' => "\\\\".to_owned(),
                '"' => "\\\"".to_owned(),
                _ => c.to_string(),
            };
            let source = format!("\"{escaped}\"");
            let ast = parse(&source, &SourceLimits::default()).unwrap();
            assert_eq!(
                ast.literals,
                vec![Literal {
                    value: c.to_string(),
                    span: 0..source.len()
                }]
            );
            if c != '\'' {
                let raw = format!("'{c}'");
                let ast = parse(&raw, &SourceLimits::default()).unwrap();
                assert_eq!(
                    ast.literals,
                    vec![Literal {
                        value: c.to_string(),
                        span: 0..raw.len()
                    }]
                );
            }
        }
    }

    #[test]
    fn upstream_whitespace_comments_and_multiline_literals_keep_their_roles() {
        for c in (0..=0x3000)
            .filter_map(char::from_u32)
            .filter(|c| c.is_whitespace())
        {
            let source = format!("'a'{c}'b'");
            let ast = parse(&source, &SourceLimits::default()).unwrap();
            assert_eq!(
                ast.literals
                    .iter()
                    .map(|l| l.value.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert_eq!(ast.literals[1].span, 3 + c.len_utf8()..6 + c.len_utf8());
        }
        let source = "#🙂\r ignored\n\"a\r\n🙂#b\"#tail";
        let ast = parse(source, &SourceLimits::default()).unwrap();
        assert_eq!(ast.literals[0].value, "a\r\n🙂#b");
        assert_eq!(&source[ast.literals[0].span.clone()], "\"a\r\n🙂#b\"");
    }

    #[test]
    fn unsupported_syntax_and_invalid_escapes_are_refused_without_approximation() {
        for source in [
            "'a' | 'b'",
            "('a')",
            "['a']",
            "'a'+",
            "let x = 'a'; x",
            "'a' garbage",
            "'a' # comment\n*",
        ] {
            let error = parse(source, &SourceLimits::default()).unwrap_err();
            assert_eq!(error.category, Category::NotImplemented, "{source:?}");
            assert_eq!(error.profile, PROFILE);
            assert!(
                source.is_char_boundary(error.span.start)
                    && source.is_char_boundary(error.span.end)
            );
        }
        for escape in ['n', 't', 'r', '0', 'u', '\'', '🙂', '\n'] {
            let source = format!("\"\\{escape}\"");
            let error = parse(&source, &SourceLimits::default()).unwrap_err();
            assert_eq!(error.code, "SFX-POM-004", "{source:?}");
            assert_eq!(error.span, 1..2);
        }
        for source in ["", "#nothing", "'open", "\"open", "\"escaped closing\\\""] {
            assert_eq!(
                parse(source, &SourceLimits::default())
                    .unwrap_err()
                    .category,
                Category::Syntax
            );
        }
    }

    #[test]
    fn caller_budgets_cover_admission_pieces_descriptors_work_decoding_and_depth() {
        let source = "'é' '🙂'";
        let default = SourceLimits::default();
        assert!(parse(
            source,
            &SourceLimits {
                max_source_bytes: source.len(),
                max_literal_bytes: 6,
                ..default
            }
        )
        .is_ok());
        for (limits, code) in [
            (
                SourceLimits {
                    max_source_bytes: source.len() - 1,
                    ..default
                },
                "SFX-POM-001",
            ),
            (
                SourceLimits {
                    max_pieces: 3,
                    ..default
                },
                "SFX-POM-002",
            ),
            (
                SourceLimits {
                    max_descriptor_bytes: 0,
                    ..default
                },
                "SFX-POM-002",
            ),
            (
                SourceLimits {
                    max_coordinate_work: source.len() - 1,
                    ..default
                },
                "SFX-POM-002",
            ),
            (
                SourceLimits {
                    max_literal_bytes: 5,
                    ..default
                },
                "SFX-POM-006",
            ),
            (
                SourceLimits {
                    max_parser_depth: 0,
                    ..default
                },
                "SFX-POM-007",
            ),
        ] {
            assert_eq!(parse(source, &limits).unwrap_err().code, code);
        }
        let descriptor_bytes = 4 * std::mem::size_of::<lexer::lexical::LexicalPiece>();
        assert!(parse(
            source,
            &SourceLimits {
                max_pieces: 4,
                max_descriptor_bytes: descriptor_bytes,
                ..default
            }
        )
        .is_ok());
        assert_eq!(
            parse(
                source,
                &SourceLimits {
                    max_pieces: 4,
                    max_descriptor_bytes: descriptor_bytes - 1,
                    ..default
                }
            )
            .unwrap_err()
            .code,
            "SFX-POM-002"
        );
        // A limit bisecting a multibyte scalar still emits a valid UTF-8 range.
        let error = parse(
            "🙂",
            &SourceLimits {
                max_source_bytes: 1,
                ..default
            },
        )
        .unwrap_err();
        assert_eq!(error.span, 0..0);
        assert_eq!(
            parse(
                "'a'",
                &SourceLimits {
                    max_literal_bytes: 0,
                    ..default
                }
            )
            .unwrap_err()
            .code,
            "SFX-POM-006"
        );
        assert!(parse(
            "''",
            &SourceLimits {
                max_literal_bytes: 0,
                ..default
            }
        )
        .is_ok());
    }

    #[test]
    fn raised_configuration_cannot_bypass_source_and_piece_ceilings() {
        let limits = SourceLimits {
            max_source_bytes: usize::MAX,
            max_pieces: usize::MAX,
            ..SourceLimits::default()
        };
        let source = "x".repeat(MAX_SOURCE_BYTES + 1);
        assert_eq!(parse(&source, &limits).unwrap_err().code, "SFX-POM-001");
        let source = "''".repeat(MAX_PIECES);
        assert_eq!(parse(&source, &limits).unwrap_err().code, "SFX-POM-002");
    }

    #[test]
    fn refusing_or_corrupted_stage_outputs_fail_closed_with_static_diagnostics() {
        let limits = SourceLimits::default();
        for fault in [
            Rule::BadOrdinal,
            Rule::BadRange,
            Rule::BadKind,
            Rule::RefuseStorage,
        ] {
            let error = parse_rule("'a'", &limits, fault).unwrap_err();
            assert_eq!(error.category, Category::CoreRefusal);
            assert_eq!(error.code, "SFX-POM-008");
            assert_eq!(error.profile, PROFILE);
            assert!(error.span.start <= error.span.end && error.span.end <= 3);
        }
        let mut total = 0;
        assert_eq!(
            decode("", false, &mut total, 8, &(0..0), Rule::Sound)
                .unwrap_err()
                .category,
            Category::CoreRefusal
        );
        assert_eq!(total, 0);
        let private = "private-source-never-echoed";
        for error in [
            LexicalError::Limit(private),
            LexicalError::Unsupported(private),
            LexicalError::Invalid(private),
            LexicalError::Allocation,
            LexicalError::Lex(lexer::token::LexerError {
                message: private.to_owned(),
                line: 1,
                column: 1,
            }),
        ] {
            let diagnostic = lexical_diagnostic(error, 3);
            assert_eq!(diagnostic.phase, Phase::Lexing);
            assert_eq!(diagnostic.span, 0..3);
            assert!(!diagnostic.to_string().contains(private));
            assert!(diagnostic.to_string().contains(diagnostic.code));
        }
    }

    #[test]
    fn owned_negative_controls_detect_raw_decoding_shifted_ranges_and_dropped_suffixes() {
        let limits = SourceLimits::default();
        assert_ne!(
            parse_rule("'\\n'", &limits, Rule::Sound),
            parse_rule("'\\n'", &limits, Rule::CookRaw)
        );
        assert_ne!(
            parse_rule("'a'", &limits, Rule::Sound),
            parse_rule("'a'", &limits, Rule::ShiftSpan)
        );
        assert!(parse_rule("'a' *", &limits, Rule::Sound).is_err());
        assert!(parse_rule("'a' *", &limits, Rule::DropTrailing).is_ok());
    }
}
