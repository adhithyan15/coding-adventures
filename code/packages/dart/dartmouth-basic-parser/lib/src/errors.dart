import 'messages.dart';

enum DartmouthBasicParseErrorKind {
  sourceTooLarge,
  invalidSurrogates,
  lexicalError,
  tokenCountExceeded,
  nestingTooDeep,
  syntaxError,
}

sealed class DartmouthBasicParseException implements Exception {
  const DartmouthBasicParseException._(this.kind, this.code, this.message);

  const factory DartmouthBasicParseException.sourceTooLarge() =
      SourceTooLargeBasicException;

  const factory DartmouthBasicParseException.invalidSurrogates() =
      InvalidSurrogatesBasicException;

  const factory DartmouthBasicParseException.lexicalError() =
      LexicalErrorBasicException;

  const factory DartmouthBasicParseException.tokenCountExceeded() =
      TokenCountExceededBasicException;

  const factory DartmouthBasicParseException.nestingTooDeep() =
      NestingTooDeepBasicException;

  const factory DartmouthBasicParseException.syntaxError() =
      SyntaxErrorBasicException;

  final DartmouthBasicParseErrorKind kind;
  final String code;
  final String message;

  @override
  String toString() => '$exceptionPrefix[$code]: $message';
}

final class SourceTooLargeBasicException extends DartmouthBasicParseException {
  const SourceTooLargeBasicException()
      : super._(
          DartmouthBasicParseErrorKind.sourceTooLarge,
          errorIdSourceTooLarge,
          msgSourceTooLarge,
        );
}

final class InvalidSurrogatesBasicException
    extends DartmouthBasicParseException {
  const InvalidSurrogatesBasicException()
      : super._(
          DartmouthBasicParseErrorKind.invalidSurrogates,
          errorIdInvalidSurrogates,
          msgInvalidSurrogates,
        );
}

final class LexicalErrorBasicException extends DartmouthBasicParseException {
  const LexicalErrorBasicException()
      : super._(
          DartmouthBasicParseErrorKind.lexicalError,
          errorIdLexicalError,
          msgLexicalError,
        );
}

final class TokenCountExceededBasicException
    extends DartmouthBasicParseException {
  const TokenCountExceededBasicException()
      : super._(
          DartmouthBasicParseErrorKind.tokenCountExceeded,
          errorIdTokenCountExceeded,
          msgTokenCountExceeded,
        );
}

final class NestingTooDeepBasicException extends DartmouthBasicParseException {
  const NestingTooDeepBasicException()
      : super._(
          DartmouthBasicParseErrorKind.nestingTooDeep,
          errorIdNestingTooDeep,
          msgNestingTooDeep,
        );
}

final class SyntaxErrorBasicException extends DartmouthBasicParseException {
  const SyntaxErrorBasicException()
      : super._(
          DartmouthBasicParseErrorKind.syntaxError,
          errorIdSyntaxError,
          msgSyntaxError,
        );
}
