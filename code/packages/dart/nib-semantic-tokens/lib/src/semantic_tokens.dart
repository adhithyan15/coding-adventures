/// `nib-semantic-tokens` — semantic-token extraction for Nib.
///
/// The Dart lane of the Rust `nib-semantic-tokens` crate. Walks
/// the nib-lexer token stream and emits a typed token stream —
/// keywords / booleans / numbers / types / variables / operators
/// / punctuation — suitable for **LSP semantic-tokens**, syntax
/// highlighters, and editor extensions.
///
/// The lexer's `type` is grammar-internal — useful for the parser
/// but not what an editor's theme expects. This library maps
/// those grammar names to a small, stable [TokenKind] enum that
/// lines up with LSP semantic-token-type conventions where the
/// meanings coincide (`keyword`, `number`, `string`, …).
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_nib_lexer/nib_lexer.dart';

/// Semantic-token classifications surfaced by this library.
///
/// The reference marks this `#[non_exhaustive]`; Dart enums are
/// closed, so future kinds (e.g. `comment`) arrive as new enum
/// values instead.
enum TokenKind {
  /// Reserved Nib keyword: `fn`, `let`, `static`, `const`,
  /// `return`, `for`, `while`, `in`, `if`, `else`.
  keyword,

  /// Boolean literal (`true`, `false`).
  boolean,

  /// Integer literal (`INT_LIT` or `HEX_LIT`): `7`, `42`, `0xFF`.
  number,

  /// Built-in type name (`u4`, `u8`, `u16`, `u32`, `bool`).
  /// Distinguished from [TokenKind.variable] so themes can colour
  /// types specially.
  type,

  /// User-defined identifier (function names, parameter names,
  /// `let`-bound names, variable references) that is not one of
  /// the recognised Nib types.
  variable,

  /// Arithmetic, relational, or assignment operator (`+`, `-`,
  /// `*`, `/`, `=`, `<`, `>`, `==`, `!=`, …).
  operator,

  /// Grouping or separation punctuation (`,`, `;`, `:`, `(`, `)`,
  /// `{`, `}`).
  punctuation,
  ;

  /// Stable string mnemonic — matches LSP semantic-token-type
  /// names where the meanings line up, lowercase.
  String get mnemonic => switch (this) {
        TokenKind.keyword => 'keyword',
        TokenKind.boolean => 'boolean',
        TokenKind.number => 'number',
        TokenKind.type => 'type',
        TokenKind.variable => 'variable',
        TokenKind.operator => 'operator',
        TokenKind.punctuation => 'punctuation',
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

/// The 10 reserved Nib keywords — anything in this set classifies
/// as [TokenKind.keyword] (except `true`/`false`, which get
/// promoted to [TokenKind.boolean]).
const _nibKeywords = [
  'fn',
  'let',
  'static',
  'const',
  'return',
  'for',
  'while',
  'in',
  'if',
  'else',
];

/// Built-in Nib type names. Recognised in NAME-position so the
/// editor can colour them as types rather than variables.
const _nibTypes = ['u4', 'u8', 'u16', 'u32', 'bool'];

/// Tokenise [source] and return its semantic tokens in document
/// order. The common case.
List<SemanticToken> semanticTokens(String source) =>
    tokensFrom(tokenizeNib(source));

/// Walk an already-tokenised stream and return its semantic tokens
/// in document order. Skip the lex step when callers already have
/// a `List<Token>` in hand (e.g. an LSP server that also wants
/// diagnostic spans).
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
/// equal the reference's `effective_type_name()` on every token
/// of a full-grammar corpus — so the two-level match below is the
/// same decision keyed on that string:
///
/// - Step 1 mirrors the `TokenType` arms (`NEWLINE`/`EOF`/… →
///   skip; `PLUS`/…/`BANG` → operator; `COMMA`/… → punctuation).
/// - Step 2 mirrors the `type_name` table. Note `EQ_EQ`, `NEQ`,
///   `LEQ`, `GEQ` (and `LE`/`GE`/`NE`, which no grammar emits)
///   match nothing — exactly like the reference, whose `LE`/`GE`
///   /`EQ`/`NE`/`LT`/`GT` arms only ever see `EQ`, `LT`, `GT`.
TokenKind? classify(Token token) {
  // 1. Built-in operator / punctuation / trivia tokens.
  switch (token.type) {
    case 'NEWLINE' || 'EOF' || 'INDENT' || 'DEDENT':
      return null;
    case 'PLUS' || 'MINUS' || 'STAR' || 'SLASH' || 'EQUALS' || 'BANG':
      return TokenKind.operator;
    case 'COMMA' || 'SEMICOLON' || 'COLON':
      return TokenKind.punctuation;
    default:
      break;
  }

  // 2. Otherwise check the grammar-attached name. The nib-lexer
  // promotes keyword tokens' `type` to the literal keyword text
  // (e.g. "fn", "let"), so the keyword set is checked first.
  final etype = token.type;
  if (etype == 'true' || etype == 'false') {
    return TokenKind.boolean;
  }
  if (_nibKeywords.contains(etype)) {
    return TokenKind.keyword;
  }
  switch (etype) {
    case 'INT_LIT' || 'HEX_LIT':
      return TokenKind.number;
    case 'NAME':
      // Types (u4, u8, u16, u32, bool) come through as plain
      // NAMEs in the grammar but should be coloured as types.
      return _nibTypes.contains(token.value)
          ? TokenKind.type
          : TokenKind.variable;
    // Composite operator/punctuation tokens that the grammar
    // attaches custom names to (LE, GE, EQ, NE, LT, GT, ARROW,
    // LBRACE, RBRACE, LPAREN, RPAREN). Classified by family.
    case 'LE' || 'GE' || 'EQ' || 'NE' || 'LT' || 'GT':
      return TokenKind.operator;
    case 'ARROW' || 'LBRACE' || 'RBRACE' || 'LPAREN' || 'RPAREN':
      return TokenKind.punctuation;
    default:
      return null;
  }
}
