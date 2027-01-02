import 'messages.dart';

enum CompilerSourceMapErrorKind {
  invalidPosition,
  invalidIdentifier,
  invalidSpan,
  invalidPassName,
  conflictingMapping,
  budgetExceeded,
}

sealed class CompilerSourceMapException implements Exception {
  const CompilerSourceMapException._(this.kind, this.code, this.message);

  const factory CompilerSourceMapException.invalidPosition() =
      InvalidPositionException;

  const factory CompilerSourceMapException.invalidIdentifier() =
      InvalidIdentifierException;

  const factory CompilerSourceMapException.invalidSpan() = InvalidSpanException;

  const factory CompilerSourceMapException.invalidPassName() =
      InvalidPassNameException;

  const factory CompilerSourceMapException.conflictingMapping() =
      ConflictingMappingException;

  const factory CompilerSourceMapException.budgetExceeded() =
      BudgetExceededException;

  final CompilerSourceMapErrorKind kind;
  final String code;
  final String message;

  @override
  String toString() => '$exceptionPrefix[$code]: $message';
}

final class InvalidPositionException extends CompilerSourceMapException {
  const InvalidPositionException()
      : super._(
          CompilerSourceMapErrorKind.invalidPosition,
          errorIdInvalidPosition,
          msgInvalidPosition,
        );
}

final class InvalidIdentifierException extends CompilerSourceMapException {
  const InvalidIdentifierException()
      : super._(
          CompilerSourceMapErrorKind.invalidIdentifier,
          errorIdInvalidIdentifier,
          msgInvalidIdentifier,
        );
}

final class InvalidSpanException extends CompilerSourceMapException {
  const InvalidSpanException()
      : super._(
          CompilerSourceMapErrorKind.invalidSpan,
          errorIdInvalidSpan,
          msgInvalidSpan,
        );
}

final class InvalidPassNameException extends CompilerSourceMapException {
  const InvalidPassNameException()
      : super._(
          CompilerSourceMapErrorKind.invalidPassName,
          errorIdInvalidPassName,
          msgInvalidPassName,
        );
}

final class ConflictingMappingException extends CompilerSourceMapException {
  const ConflictingMappingException()
      : super._(
          CompilerSourceMapErrorKind.conflictingMapping,
          errorIdConflictingMapping,
          msgConflictingMapping,
        );
}

final class BudgetExceededException extends CompilerSourceMapException {
  const BudgetExceededException()
      : super._(
          CompilerSourceMapErrorKind.budgetExceeded,
          errorIdBudgetExceeded,
          msgBudgetExceeded,
        );
}
