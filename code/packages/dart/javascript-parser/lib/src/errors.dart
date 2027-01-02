import 'messages.dart';

/// Closed enumeration of JavaScript parser error codes.
enum JavascriptParserErrorCode {
  invalidVersion(errorIdInvalidVersion),
  tokenCountExceeded(errorIdTokenCountExceeded),
  nestingTooDeep(errorIdNestingTooDeep),
  syntaxError(errorIdSyntaxError);

  const JavascriptParserErrorCode(this.errorId);

  /// Stable machine-readable identifier for the error.
  final String errorId;
}

/// Sealed base exception for all JavaScript parser operations.
///
/// Ensures Standing Rule #20 compliance: no caller-injected strings and no
/// payload reflection.
sealed class JavascriptParserException implements Exception {
  const JavascriptParserException(
    this.errorCode,
    this.message, {
    this.line,
    this.column,
  });

  /// The error code category.
  final JavascriptParserErrorCode errorCode;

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
final class InvalidJavascriptParserVersionException
    extends JavascriptParserException {
  const InvalidJavascriptParserVersionException()
      : super(
          JavascriptParserErrorCode.invalidVersion,
          messageInvalidVersion,
        );
}

/// Thrown when parsing fails due to resource exhaustion or syntax violations.
final class JavascriptParseException extends JavascriptParserException {
  const JavascriptParseException._(
    JavascriptParserErrorCode code,
    String message, {
    int? line,
    int? column,
  }) : super(code, message, line: line, column: column);

  /// Thrown when source token stream exceeds [maxTokenCount].
  const JavascriptParseException.tokenCountExceeded()
      : this._(
          JavascriptParserErrorCode.tokenCountExceeded,
          messageTokenCountExceeded,
        );

  /// Thrown when delimiter nesting depth exceeds [maxNestingDepth].
  const JavascriptParseException.nestingTooDeep()
      : this._(
          JavascriptParserErrorCode.nestingTooDeep,
          messageNestingTooDeep,
        );

  /// Thrown when grammar parsing encounters an unexpected token or syntax violation.
  const JavascriptParseException.syntaxError({int? line, int? column})
      : this._(
          JavascriptParserErrorCode.syntaxError,
          messageSyntaxError,
          line: line,
          column: column,
        );
}
