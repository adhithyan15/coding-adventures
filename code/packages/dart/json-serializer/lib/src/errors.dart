import 'messages.dart';

/// Closed enumeration of D20 `json-serializer` error categories.
enum JsonSerializerErrorCode {
  invalidConfig(errorIdInvalidConfig),
  nonFiniteNumber(errorIdNonFiniteNumber),
  invalidString(errorIdInvalidString),
  nestingTooDeep(errorIdNestingTooDeep),
  outputTooLarge(errorIdOutputTooLarge);

  const JsonSerializerErrorCode(this.errorId);

  final String errorId;
}

/// Closed sealed exception hierarchy for D20 `json-serializer`.
///
/// Standing Rule #20 compliant: static messages only, zero reflection of caller
/// keys, strings, numbers, or configuration values.
sealed class JsonSerializerException implements Exception {
  const JsonSerializerException._(this.errorCode, this.message);

  const factory JsonSerializerException.invalidConfig() =
      _JsonInvalidConfigException;
  const factory JsonSerializerException.nonFiniteNumber() =
      _JsonNonFiniteNumberException;
  const factory JsonSerializerException.invalidString() =
      _JsonInvalidStringException;
  const factory JsonSerializerException.nestingTooDeep() =
      _JsonNestingTooDeepException;
  const factory JsonSerializerException.outputTooLarge() =
      _JsonOutputTooLargeException;

  final JsonSerializerErrorCode errorCode;
  final String message;

  String get errorId => errorCode.errorId;

  @override
  String toString() => message;
}

final class _JsonInvalidConfigException extends JsonSerializerException {
  const _JsonInvalidConfigException()
      : super._(JsonSerializerErrorCode.invalidConfig, messageInvalidConfig);
}

final class _JsonNonFiniteNumberException extends JsonSerializerException {
  const _JsonNonFiniteNumberException()
      : super._(
            JsonSerializerErrorCode.nonFiniteNumber, messageNonFiniteNumber);
}

final class _JsonInvalidStringException extends JsonSerializerException {
  const _JsonInvalidStringException()
      : super._(JsonSerializerErrorCode.invalidString, messageInvalidString);
}

final class _JsonNestingTooDeepException extends JsonSerializerException {
  const _JsonNestingTooDeepException()
      : super._(JsonSerializerErrorCode.nestingTooDeep, messageNestingTooDeep);
}

final class _JsonOutputTooLargeException extends JsonSerializerException {
  const _JsonOutputTooLargeException()
      : super._(JsonSerializerErrorCode.outputTooLarge, messageOutputTooLarge);
}
