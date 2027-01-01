import 'messages.dart';

/// Closed enumeration of BF03 compiler IR error codes.
enum CompilerIrErrorCode {
  invalidProgram(errorIdInvalidProgram),
  invalidVersion(errorIdInvalidVersion),
  invalidIdentifier(errorIdInvalidIdentifier),
  invalidDataDecl(errorIdInvalidDataDecl),
  invalidOpcode(errorIdInvalidOpcode),
  invalidOperand(errorIdInvalidOperand),
  invalidInstructionId(errorIdInvalidInstructionId),
  duplicateLabel(errorIdDuplicateLabel),
  budgetExceeded(errorIdBudgetExceeded),
  invalidText(errorIdInvalidText),
  invalidIdSequence(errorIdInvalidIdSequence),
  invalidCorpus(errorIdInvalidCorpus);

  const CompilerIrErrorCode(this.errorId);

  /// Stable machine-readable identifier for this error category.
  final String errorId;
}

/// Closed sealed exception hierarchy for the BF03 compiler IR.
///
/// Standing Rule #20 compliant: static messages only, zero reflection of caller
/// labels, opcodes, comment payloads, source lines, or numeric values.
sealed class CompilerIrException implements Exception {
  const CompilerIrException._(this.errorCode, this.message);

  /// Creates an invalid-program exception.
  const factory CompilerIrException.invalidProgram() =
      _CompilerIrInvalidProgramException;

  /// Creates an invalid-version exception.
  const factory CompilerIrException.invalidVersion() =
      _CompilerIrInvalidVersionException;

  /// Creates an invalid-identifier exception.
  const factory CompilerIrException.invalidIdentifier() =
      _CompilerIrInvalidIdentifierException;

  /// Creates an invalid-data-declaration exception.
  const factory CompilerIrException.invalidDataDecl() =
      _CompilerIrInvalidDataDeclException;

  /// Creates an invalid-opcode exception.
  const factory CompilerIrException.invalidOpcode() =
      _CompilerIrInvalidOpcodeException;

  /// Creates an invalid-operand exception.
  const factory CompilerIrException.invalidOperand() =
      _CompilerIrInvalidOperandException;

  /// Creates an invalid-instruction-ID exception.
  const factory CompilerIrException.invalidInstructionId() =
      _CompilerIrInvalidInstructionIdException;

  /// Creates a duplicate-label exception.
  const factory CompilerIrException.duplicateLabel() =
      _CompilerIrDuplicateLabelException;

  /// Creates a budget-exceeded exception.
  const factory CompilerIrException.budgetExceeded() =
      _CompilerIrBudgetExceededException;

  /// Creates an invalid-text exception.
  const factory CompilerIrException.invalidText() =
      _CompilerIrInvalidTextException;

  /// Creates an invalid-ID-sequence exception.
  const factory CompilerIrException.invalidIdSequence() =
      _CompilerIrInvalidIdSequenceException;

  /// Creates an invalid-corpus exception.
  const factory CompilerIrException.invalidCorpus() =
      _CompilerIrInvalidCorpusException;

  /// The structured error code.
  final CompilerIrErrorCode errorCode;

  /// The static payload-blind diagnostic message.
  final String message;

  /// Stable machine-readable identifier matching [errorCode.errorId].
  String get errorId => errorCode.errorId;

  @override
  String toString() => message;
}

final class _CompilerIrInvalidProgramException extends CompilerIrException {
  const _CompilerIrInvalidProgramException()
      : super._(CompilerIrErrorCode.invalidProgram, messageInvalidProgram);
}

final class _CompilerIrInvalidVersionException extends CompilerIrException {
  const _CompilerIrInvalidVersionException()
      : super._(CompilerIrErrorCode.invalidVersion, messageInvalidVersion);
}

final class _CompilerIrInvalidIdentifierException extends CompilerIrException {
  const _CompilerIrInvalidIdentifierException()
      : super._(
            CompilerIrErrorCode.invalidIdentifier, messageInvalidIdentifier);
}

final class _CompilerIrInvalidDataDeclException extends CompilerIrException {
  const _CompilerIrInvalidDataDeclException()
      : super._(CompilerIrErrorCode.invalidDataDecl, messageInvalidDataDecl);
}

final class _CompilerIrInvalidOpcodeException extends CompilerIrException {
  const _CompilerIrInvalidOpcodeException()
      : super._(CompilerIrErrorCode.invalidOpcode, messageInvalidOpcode);
}

final class _CompilerIrInvalidOperandException extends CompilerIrException {
  const _CompilerIrInvalidOperandException()
      : super._(CompilerIrErrorCode.invalidOperand, messageInvalidOperand);
}

final class _CompilerIrInvalidInstructionIdException
    extends CompilerIrException {
  const _CompilerIrInvalidInstructionIdException()
      : super._(CompilerIrErrorCode.invalidInstructionId,
            messageInvalidInstructionId);
}

final class _CompilerIrDuplicateLabelException extends CompilerIrException {
  const _CompilerIrDuplicateLabelException()
      : super._(CompilerIrErrorCode.duplicateLabel, messageDuplicateLabel);
}

final class _CompilerIrBudgetExceededException extends CompilerIrException {
  const _CompilerIrBudgetExceededException()
      : super._(CompilerIrErrorCode.budgetExceeded, messageBudgetExceeded);
}

final class _CompilerIrInvalidTextException extends CompilerIrException {
  const _CompilerIrInvalidTextException()
      : super._(CompilerIrErrorCode.invalidText, messageInvalidText);
}

final class _CompilerIrInvalidIdSequenceException extends CompilerIrException {
  const _CompilerIrInvalidIdSequenceException()
      : super._(
            CompilerIrErrorCode.invalidIdSequence, messageInvalidIdSequence);
}

final class _CompilerIrInvalidCorpusException extends CompilerIrException {
  const _CompilerIrInvalidCorpusException()
      : super._(CompilerIrErrorCode.invalidCorpus, messageInvalidCorpus);
}
