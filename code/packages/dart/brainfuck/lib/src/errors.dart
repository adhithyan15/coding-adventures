import 'dart:typed_data';

import 'messages.dart';

enum BrainfuckErrorKind {
  unmatchedBracket,
  nestingLimit,
  sourceTooLarge,
  invalidBudget,
  invalidByteInput,
  tapeBounds,
  stepLimitExceeded,
  outputLimitExceeded,
}

sealed class BrainfuckError implements Exception {
  const BrainfuckError._(this.kind, this.code, this.message);

  final BrainfuckErrorKind kind;
  final String code;
  final String message;

  @override
  String toString() => '$exceptionPrefix[$code]: $message';
}

final class UnmatchedBracketError extends BrainfuckError {
  const UnmatchedBracketError(this.line, this.column)
      : super._(
          BrainfuckErrorKind.unmatchedBracket,
          errorIdUnmatchedBracket,
          msgUnmatchedBracket,
        );

  final int line;
  final int column;
}

final class NestingLimitError extends BrainfuckError {
  const NestingLimitError()
      : super._(
          BrainfuckErrorKind.nestingLimit,
          errorIdNestingLimit,
          msgNestingLimit,
        );
}

final class SourceTooLargeError extends BrainfuckError {
  const SourceTooLargeError()
      : super._(
          BrainfuckErrorKind.sourceTooLarge,
          errorIdSourceTooLarge,
          msgSourceTooLarge,
        );
}

final class InvalidBudgetError extends BrainfuckError {
  const InvalidBudgetError()
      : super._(
          BrainfuckErrorKind.invalidBudget,
          errorIdInvalidBudget,
          msgInvalidBudget,
        );
}

final class InvalidByteInputError extends BrainfuckError {
  const InvalidByteInputError()
      : super._(
          BrainfuckErrorKind.invalidByteInput,
          errorIdInvalidByteInput,
          msgInvalidByteInput,
        );
}

final class TapeBoundsError extends BrainfuckError {
  TapeBoundsError(List<int> partialStdout)
      : _partialStdout = Uint8List.fromList(partialStdout),
        super._(
          BrainfuckErrorKind.tapeBounds,
          errorIdTapeBounds,
          msgTapeBounds,
        );

  final Uint8List _partialStdout;

  Uint8List get partialStdout => Uint8List.fromList(_partialStdout);
}

final class StepLimitExceededError extends BrainfuckError {
  StepLimitExceededError(List<int> partialStdout)
      : _partialStdout = Uint8List.fromList(partialStdout),
        super._(
          BrainfuckErrorKind.stepLimitExceeded,
          errorIdStepLimitExceeded,
          msgStepLimitExceeded,
        );

  final Uint8List _partialStdout;

  Uint8List get partialStdout => Uint8List.fromList(_partialStdout);
}

final class OutputLimitExceededError extends BrainfuckError {
  OutputLimitExceededError(List<int> partialStdout)
      : _partialStdout = Uint8List.fromList(partialStdout),
        super._(
          BrainfuckErrorKind.outputLimitExceeded,
          errorIdOutputLimitExceeded,
          msgOutputLimitExceeded,
        );

  final Uint8List _partialStdout;

  Uint8List get partialStdout => Uint8List.fromList(_partialStdout);
}
