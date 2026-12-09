/// `oct-semantic-tokens` — semantic-token extraction for Oct.
///
/// The Dart lane of the Rust `oct-semantic-tokens` crate. Walks
/// the oct-lexer token stream and emits a typed token stream
/// suitable for **LSP semantic-tokens**, syntax highlighters,
/// and editor extensions.
///
/// Oct is a typed 8-bit systems language that originated
/// targeting the Intel 8008. The lexer's keyword set includes
/// the 8008 hardware intrinsics, which get their own
/// [TokenKind.intrinsic] so editors can colour CPU ops
/// distinctly — useful when reading Oct kernel/driver code.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_oct_lexer/oct_lexer.dart';

/// Semantic-token classifications surfaced by this crate.
///
/// The reference marks this `#[non_exhaustive]`; Dart enums are
/// closed, so future kinds arrive as new enum values instead.
enum TokenKind {
  /// Reserved control-flow / declaration keyword: `fn`, `let`,
  /// `static`, `if`, `else`, `while`, `loop`, `break`, `return`.
  keyword,

  /// 8008 hardware intrinsic keyword: `in`, `out`, `adc`, `sbb`,
  /// `rlc`, `rrc`, `ral`, `rar`, `carry`, `parity`. Separated
  /// from [TokenKind.keyword] so editor themes can colour CPU
  /// ops distinctly.
  intrinsic,

  /// Boolean literal (`true`, `false`).
  boolean,

  /// Integer literal — decimal (`42`), hex (`0xFF`), or binary
  /// (`0b1010`).
  number,

  /// Built-in type name (`u8`, `bool`).
  type,

  /// User-defined identifier (function names, parameter names,
  /// `let`-bound names, variable references).
  variable,

  /// Arithmetic, relational, assignment, or bitwise operator.
  operator,

  /// Grouping / separation punctuation.
  punctuation,

  /// Line comment payload (`// …` to end of line).
  comment,
  ;

  /// Stable string mnemonic.
  String get mnemonic => switch (this) {
        TokenKind.keyword => 'keyword',
        TokenKind.intrinsic => 'macro',
        TokenKind.boolean => 'boolean',
        TokenKind.number => 'number',
        TokenKind.type => 'type',
        TokenKind.variable => 'variable',
        TokenKind.operator => 'operator',
        TokenKind.punctuation => 'punctuation',
        TokenKind.comment => 'comment',
      };

  @override
  String toString() => mnemonic;
}

/// One semantic token — a position + length + kind triple.
final class SemanticToken {
  const SemanticToken(
      {required this.line,
      required this.column,
      required this.length,
      required this.kind});

  /// 1-based source line.
  final int line;

  /// 1-based starting column.
  final int column;

  /// Token width in monospace cells.
  final int length;

  /// Classification.
  final TokenKind kind;

  @override
  bool operator ==(Object other) =>
      other is SemanticToken &&
      other.line == line &&
      other.column == column &&
      other.length == length &&
      other.kind == kind;

  @override
  int get hashCode => Object.hash(line, column, length, kind);
}

/// Control-flow / declaration keywords — get [TokenKind.keyword].
const _octKeywords = [
  'fn',
  'let',
  'static',
  'if',
  'else',
  'while',
  'loop',
  'break',
  'return',
];

/// 8008 hardware intrinsics — get [TokenKind.intrinsic]. Oct
/// classifies these as KEYWORD in the lexer (they're reserved
/// words), but semantically they're closer to CPU ops than to
/// control-flow keywords.
const _octIntrinsics = [
  'in',
  'out',
  'adc',
  'sbb',
  'rlc',
  'rrc',
  'ral',
  'rar',
  'carry',
  'parity',
];

/// Built-in Oct types — get [TokenKind.type]. Oct V1 has only
/// `u8` and `bool` at the source level; both come through as
/// NAME tokens.
const _octTypes = ['u8', 'bool'];

/// Tokenise [source] and return its semantic tokens in document
/// order.
List<SemanticToken> semanticTokens(String source) =>
    tokensFrom(tokenizeOct(source));

/// Walk an already-tokenised stream and return its semantic tokens
/// in document order.
List<SemanticToken> tokensFrom(List<Token> tokens) {
  final out = <SemanticToken>[];
  for (final tok in tokens) {
    final kind = classify(tok);
    if (kind != null) {
      out.add(SemanticToken(
        // The reference casts `as u32`; masking keeps the
        // (untestable, >4G) wrap identical.
        line: tok.line & 0xFFFFFFFF,
        column: tok.column & 0xFFFFFFFF,
        length: tok.value.runes.length,
        kind: kind,
      ));
    }
  }
  return out;
}

/// Map a single lexer [Token] to a [TokenKind], or null if it
/// shouldn't be highlighted.
///
/// The reference matches first on the Rust `TokenType` enum, then
/// on the grammar-attached `type_name`. The Dart dep lane carries
/// a single string `type` per token, which was probe-verified to
/// equal the reference's `effective_type_name()` on a
/// full-grammar corpus — so the two-level decision keys on that
/// string identically:
///
/// - Step 1 mirrors the `TokenType` arms (`NEWLINE`/`EOF`/…
///   skipped; `PLUS`/…/`BANG` operators;
///   `COMMA`/`SEMICOLON`/`COLON` punctuation).
/// - Step 2 mirrors the grammar-name table, including the
///   compound spellings (`EQ_EQ`, `NEQ`, `LEQ`, `GEQ`) that this
///   crate — unlike its Nib sibling — classifies as operators.
TokenKind? classify(Token token) {
  // 1. Built-in trivia tokens are skipped.
  switch (token.type) {
    case 'NEWLINE' || 'EOF' || 'INDENT' || 'DEDENT':
      return null;
    // Built-in operators / punctuation that come through with a
    // standard TokenType (mostly fallbacks for the grammar's
    // custom-named variants — Oct's grammar attaches custom
    // names to almost every operator, so these rarely fire).
    case 'PLUS' || 'MINUS' || 'STAR' || 'SLASH' || 'EQUALS' || 'BANG':
      return TokenKind.operator;
    case 'COMMA' || 'SEMICOLON' || 'COLON':
      return TokenKind.punctuation;
    default:
      break;
  }

  // 2. Grammar-attached type names — the common path.
  final etype = token.type;

  // Booleans
  if (etype == 'true' || etype == 'false') {
    return TokenKind.boolean;
  }
  // Intrinsics (checked before Keyword because the intersection is
  // empty — there's no `in`/`out` in _octKeywords — but listing
  // intrinsics first makes the intent explicit).
  if (_octIntrinsics.contains(etype)) {
    return TokenKind.intrinsic;
  }
  if (_octKeywords.contains(etype)) {
    return TokenKind.keyword;
  }

  switch (etype) {
    case 'INT_LIT' || 'HEX_LIT' || 'BIN_LIT':
      return TokenKind.number;
    case 'NAME':
      return _octTypes.contains(token.value)
          ? TokenKind.type
          : TokenKind.variable;
    case 'LINE_COMMENT':
      return TokenKind.comment;
    // Custom-named operators
    case 'EQ' ||
          'EQ_EQ' ||
          'NEQ' ||
          'LEQ' ||
          'GEQ' ||
          'LT' ||
          'GT' ||
          'LAND' ||
          'LOR' ||
          'PLUS' ||
          'MINUS' ||
          'AMP' ||
          'PIPE' ||
          'CARET' ||
          'TILDE' ||
          'BANG':
      return TokenKind.operator;
    // Custom-named punctuation. (The reference also lists
    // COLON/SEMICOLON/COMMA here, but step 1 returns for those
    // strings first, so those patterns are provably dead and
    // omitted — removing them changes no outcome.)
    case 'ARROW' || 'LBRACE' || 'RBRACE' || 'LPAREN' || 'RPAREN':
      return TokenKind.punctuation;
    // Drop whitespace explicitly (it usually never reaches
    // tokens_from but be defensive).
    case 'WHITESPACE':
      return null;
    default:
      return null;
  }
}
