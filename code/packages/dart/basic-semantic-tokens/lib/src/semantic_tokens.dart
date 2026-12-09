/// `basic-semantic-tokens` — semantic-token extraction for
/// Dartmouth BASIC.
///
/// The Dart lane of the Rust `basic-semantic-tokens` crate.
/// Walks the [`dartmouth_basic_lexer`] token stream and emits a
/// typed token stream — line numbers / keywords / numbers /
/// strings / variables / built-in functions / user functions /
/// operators — suitable for **LSP semantic-tokens**, syntax
/// highlighters, and editor extensions.
library;

import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';

/// Semantic-token classifications surfaced by this library.
///
/// The reference marks this `#[non_exhaustive]`; Dart enums are
/// closed, so future kinds arrive as new enum values instead.
enum TokenKind {
  /// Leading integer on each BASIC line (`10`, `100`, …). The
  /// grammar tags this `LINE_NUM` rather than `NUMBER` so editors
  /// can colour line labels distinctly from arithmetic literals.
  lineNumber,

  /// Built-in keyword: `LET`, `PRINT`, `INPUT`, `IF`, `THEN`,
  /// `GOTO`, `FOR`, `TO`, `STEP`, `NEXT`, `END`, `STOP`, `REM`,
  /// `READ`, `DATA`, `RESTORE`, `DIM`, `DEF`, …
  keyword,

  /// Integer or floating-point literal in arithmetic position.
  number,

  /// Double-quoted string literal (`"HELLO"`).
  string,

  /// Variable name (`A`, `B7`, `X0`).
  variable,

  /// Built-in function (`SIN`, `COS`, `SQR`, `ABS`, `INT`, `RND`,
  /// `LOG`, `EXP`, `ATN`, `TAN`, `SGN`).
  builtinFn,

  /// User-defined function (`FNA` … `FNZ9`) declared via
  /// `DEF FNX = …`.
  userFn,

  /// Arithmetic, relational, or assignment operator (`+`, `-`,
  /// `*`, `/`, `=`, `<`, `>`, `<=`, `>=`, `<>`).
  operator,

  /// Grouping or separation punctuation (`,`, `;`, `:`, `(`, `)`).
  punctuation,
  ;

  /// Stable string mnemonic — matches LSP semantic-token-type
  /// names where the meanings line up, lowercase.
  String get mnemonic => switch (this) {
        TokenKind.lineNumber => 'label',
        TokenKind.keyword => 'keyword',
        TokenKind.number => 'number',
        TokenKind.string => 'string',
        TokenKind.variable => 'variable',
        TokenKind.builtinFn => 'function',
        TokenKind.userFn => 'function',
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

/// Tokenise [source] and return its semantic tokens in document
/// order. The common case.
List<SemanticToken> semanticTokens(String source) =>
    tokensFrom(tokenizeDartmouthBasic(source));

/// Walk an already-tokenised token stream and return its semantic
/// tokens in document order. Skip the lex step when callers
/// already have a `List<Token>` in hand (e.g. an LSP server that
/// also wants diagnostic spans).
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

/// Map a single lexer [Token] to a [TokenKind], or null if the
/// token shouldn't be highlighted (newlines, EOF).
///
/// The reference matches first on the Rust `TokenType` enum, then
/// on the grammar-attached `type_name`. The Dart dep lane carries
/// a single string `type` per token, which was probe-verified to
/// equal the reference's `effective_type_name()` on a
/// full-grammar corpus — so the two-level decision keys on that
/// string identically.
TokenKind? classify(Token token) {
  // Built-in operator / punctuation / EOF / newline tokens are
  // distinguished by `TokenType` rather than by the grammar's
  // string name — switch on the type string first.
  switch (token.type) {
    case 'NEWLINE' || 'EOF' || 'INDENT' || 'DEDENT':
      return null;
    case 'PLUS' || 'MINUS' || 'STAR' || 'SLASH' || 'EQUALS':
      return TokenKind.operator;
    case 'COMMA' || 'SEMICOLON' || 'COLON':
      return TokenKind.punctuation;
    default:
      break;
  }

  // Otherwise the grammar attaches a custom name via
  // `effective_type_name()` — this is how BASIC distinguishes
  // `LINE_NUM` from `NUMBER` and the FN families. Match on the
  // string mnemonic.
  switch (token.type) {
    case 'LINE_NUM':
      return TokenKind.lineNumber;
    case 'KEYWORD':
      return TokenKind.keyword;
    case 'NUMBER':
      return TokenKind.number;
    case 'STRING':
      return TokenKind.string;
    case 'NAME':
      return TokenKind.variable;
    case 'BUILTIN_FN':
      return TokenKind.builtinFn;
    case 'USER_FN':
      return TokenKind.userFn;
    // Relational composites (`<=`, `>=`, `<>`) and bare `<`/`>`
    // come through with custom type names in the BASIC grammar —
    // map any LT/GT family to Operator.
    case 'LE' || 'GE' || 'NE' || 'LT' || 'GT':
      return TokenKind.operator;
    // Grouping parens — the BASIC grammar uses custom names
    // `LPAREN` / `RPAREN`.
    case 'LPAREN' || 'RPAREN':
      return TokenKind.punctuation;
    default:
      return null;
  }
}
