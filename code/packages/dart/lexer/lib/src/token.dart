class Token {
  const Token({
    required this.type,
    required this.value,
    required this.line,
    required this.column,
    this.flags,
    this.cv,
  });

  final String type;
  final String value;
  final int line;
  final int column;
  final int? flags;

  /// Optional correlation-vector id for this token (CLOC03 / CLOC27).
  ///
  /// The CV-aware tokenizer mints one id per token; it rides the
  /// token through the parser into the typed AST. `null` on the
  /// non-CV path (the common, zero-overhead case). A plain `String`
  /// so the low-level lexer needs no dependency on the
  /// correlation-vector package.
  final String? cv;

  @override
  bool operator ==(Object other) {
    return other is Token &&
        other.type == type &&
        other.value == value &&
        other.line == line &&
        other.column == column &&
        other.flags == flags &&
        other.cv == cv;
  }

  @override
  int get hashCode => Object.hash(type, value, line, column, flags, cv);

  // NOTE: toString deliberately omits cv: it is pinned by a dozen
  // lane suites, and all existing tokens carry null.
  @override
  String toString() {
    return 'Token(type: $type, value: $value, line: $line, column: $column, flags: $flags)';
  }
}

const int TOKEN_PRECEDED_BY_NEWLINE = 1;
const int TOKEN_CONTEXT_KEYWORD = 2;
const int TOKEN_PRECEDED_BY_SPACE = 4;
