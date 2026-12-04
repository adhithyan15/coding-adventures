class Token {
  const Token({
    required this.type,
    required this.value,
    required this.line,
    required this.column,
    this.flags,
    this.typeName,
  });

  final String type;
  final String value;
  final int line;
  final int column;
  final int? flags;

  /// Optional string-based type name for grammar-driven tokens.
  ///
  /// When the grammar defines token names that don't map to a [TokenType]
  /// (e.g. `INT`, `FLOAT`, `ARROW`), the lexer stores the string name here.
  final String? typeName;

  /// The token's effective type name: [typeName] when the grammar set
  /// one, else the [TokenType] name itself. Mirrors the reference
  /// `Token::effective_type_name` exactly (every variant maps to its
  /// own upper-snake name, which is what [type] already carries).
  String get effectiveTypeName => typeName ?? type;

  @override
  bool operator ==(Object other) {
    return other is Token &&
        other.type == type &&
        other.value == value &&
        other.line == line &&
        other.column == column &&
        other.flags == flags &&
        other.typeName == typeName;
  }

  @override
  int get hashCode => Object.hash(type, value, line, column, flags, typeName);

  @override
  String toString() {
    return 'Token(type: $type, value: $value, line: $line, column: $column, flags: $flags, typeName: $typeName)';
  }
}

/// Token type names mirroring the reference `TokenType` variants (see
/// `string_to_token_type`). Grammar-driven lexers classify tokens with
/// these strings in [Token.type].
abstract final class TokenType {
  static const String name = 'NAME';
  static const String number = 'NUMBER';
  static const String string = 'STRING';
  static const String keyword = 'KEYWORD';
  static const String plus = 'PLUS';
  static const String minus = 'MINUS';
  static const String star = 'STAR';
  static const String slash = 'SLASH';
  static const String equals = 'EQUALS';
  static const String equalsEquals = 'EQUALS_EQUALS';
  static const String lparen = 'LPAREN';
  static const String rparen = 'RPAREN';
  static const String comma = 'COMMA';
  static const String colon = 'COLON';
  static const String semicolon = 'SEMICOLON';
  static const String lbrace = 'LBRACE';
  static const String rbrace = 'RBRACE';
  static const String lbracket = 'LBRACKET';
  static const String rbracket = 'RBRACKET';
  static const String dot = 'DOT';
  static const String bang = 'BANG';
  static const String newline = 'NEWLINE';
  static const String indent = 'INDENT';
  static const String dedent = 'DEDENT';
  static const String eof = 'EOF';
}

const int TOKEN_PRECEDED_BY_NEWLINE = 1;
const int TOKEN_CONTEXT_KEYWORD = 2;
const int TOKEN_PRECEDED_BY_SPACE = 4;
const int TOKEN_SYNTHETIC = 8;
