import 'messages.dart';

/// Closed enumeration of D20 `json-value` error categories.
enum JsonValueErrorCode {
  invalidSyntax(errorIdInvalidSyntax),
  invalidAst(errorIdInvalidAst),
  invalidString(errorIdInvalidString),
  invalidNumber(errorIdInvalidNumber),
  nestingTooDeep(errorIdNestingTooDeep),
  budgetExceeded(errorIdBudgetExceeded),
  unsupportedNativeType(errorIdUnsupportedNativeType),
  nonStringObjectKey(errorIdNonStringObjectKey),
  cyclicStructure(errorIdCyclicStructure);

  const JsonValueErrorCode(this.errorId);

  /// Stable machine-readable identifier.
  final String errorId;
}

/// Closed sealed exception hierarchy for D20 `json-value`.
///
/// Standing Rule #20 compliant: static messages only, zero reflection of caller
/// JSON text, strings, keys, tokens, or numbers.
sealed class JsonValueException implements Exception {
  const JsonValueException._(this.errorCode, this.message);

  const factory JsonValueException.invalidSyntax() = _JsonInvalidSyntax;
  const factory JsonValueException.invalidAst() = _JsonInvalidAst;
  const factory JsonValueException.invalidString() = _JsonInvalidString;
  const factory JsonValueException.invalidNumber() = _JsonInvalidNumber;
  const factory JsonValueException.nestingTooDeep() = _JsonNestingTooDeep;
  const factory JsonValueException.budgetExceeded() = _JsonBudgetExceeded;
  const factory JsonValueException.unsupportedNativeType() =
      _JsonUnsupportedNativeType;
  const factory JsonValueException.nonStringObjectKey() =
      _JsonNonStringObjectKey;
  const factory JsonValueException.cyclicStructure() = _JsonCyclicStructure;

  final JsonValueErrorCode errorCode;
  final String message;

  String get errorId => errorCode.errorId;

  @override
  String toString() => message;
}

final class _JsonInvalidSyntax extends JsonValueException {
  const _JsonInvalidSyntax()
      : super._(JsonValueErrorCode.invalidSyntax, messageInvalidSyntax);
}

final class _JsonInvalidAst extends JsonValueException {
  const _JsonInvalidAst()
      : super._(JsonValueErrorCode.invalidAst, messageInvalidAst);
}

final class _JsonInvalidString extends JsonValueException {
  const _JsonInvalidString()
      : super._(JsonValueErrorCode.invalidString, messageInvalidString);
}

final class _JsonInvalidNumber extends JsonValueException {
  const _JsonInvalidNumber()
      : super._(JsonValueErrorCode.invalidNumber, messageInvalidNumber);
}

final class _JsonNestingTooDeep extends JsonValueException {
  const _JsonNestingTooDeep()
      : super._(JsonValueErrorCode.nestingTooDeep, messageNestingTooDeep);
}

final class _JsonBudgetExceeded extends JsonValueException {
  const _JsonBudgetExceeded()
      : super._(JsonValueErrorCode.budgetExceeded, messageBudgetExceeded);
}

final class _JsonUnsupportedNativeType extends JsonValueException {
  const _JsonUnsupportedNativeType()
      : super._(JsonValueErrorCode.unsupportedNativeType,
            messageUnsupportedNativeType);
}

final class _JsonNonStringObjectKey extends JsonValueException {
  const _JsonNonStringObjectKey()
      : super._(
            JsonValueErrorCode.nonStringObjectKey, messageNonStringObjectKey);
}

final class _JsonCyclicStructure extends JsonValueException {
  const _JsonCyclicStructure()
      : super._(JsonValueErrorCode.cyclicStructure, messageCyclicStructure);
}
