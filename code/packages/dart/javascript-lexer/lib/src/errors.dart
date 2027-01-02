import 'messages.dart';

/// Closed enumeration of JavaScript lexer error codes.
enum JavascriptLexerErrorCode {
  invalidVersion(errorIdInvalidVersion),
  invalidSource(errorIdInvalidSource),
  lexicalError(errorIdLexicalError);

  const JavascriptLexerErrorCode(this.errorId);

  /// Stable machine-readable identifier for the error.
  final String errorId;
}

/// Sealed base exception for all JavaScript lexer operations.
///
/// Ensures Standing Rule #20 compliance: no caller-injected strings and no
/// payload reflection.
sealed class JavascriptLexerException implements Exception {
  const JavascriptLexerException(
    this.errorCode,
    this.message, {
    this.line,
    this.column,
  });

  /// The error code category.
  final JavascriptLexerErrorCode errorCode;

  /// The static, payload-blind explanation of the error.
  final String message;

  /// Optional 1-based line offset where the error occurred.
  final int? line;

  /// Optional 1-based column offset where the error occurred.
  final int? column;

  /// Stable machine-readable identifier matching [errorCode.errorId].
  String get errorId => errorCode.errorId;

  @override
  String toString() => formatLocation(message, line, column);
}

/// Thrown when an unknown or unsupported JavaScript version string is provided.
final class InvalidJavascriptVersionException extends JavascriptLexerException {
  const InvalidJavascriptVersionException()
      : super(
          JavascriptLexerErrorCode.invalidVersion,
          messageInvalidVersion,
        );
}

/// Thrown when source code violates bounds or encoding invariants.
final class InvalidJavascriptSourceException extends JavascriptLexerException {
  const InvalidJavascriptSourceException._(String message)
      : super(JavascriptLexerErrorCode.invalidSource, message);

  /// Thrown when JavaScript source length exceeds the 1 MB ceiling.
  const InvalidJavascriptSourceException.sourceTooLarge()
      : this._(messageSourceTooLarge);

  /// Thrown when JavaScript source contains lone or reversed UTF-16 surrogates.
  const InvalidJavascriptSourceException.invalidSurrogates()
      : this._(messageInvalidSurrogates);
}

/// Thrown when tokenization encounters an unrecognized character or syntax violation.
final class JavascriptLexicalException extends JavascriptLexerException {
  const JavascriptLexicalException({int? line, int? column})
      : super(
          JavascriptLexerErrorCode.lexicalError,
          messageLexicalError,
          line: line,
          column: column,
        );
}
