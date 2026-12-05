/// `TypeCheckError` and `TypeCheckWarning` — diagnostics for IIR checking.
///
/// The Dart lane of the reference `errors` module.
///
/// Errors block specialised code-generation (the instruction must be
/// treated as generic); warnings are informational and compilation
/// proceeds.
library;

/// The category of a type-check error.
///
/// Variants are ordered from most severe to least ([InvalidType] first),
/// mirroring the reference's derived `Ord`.
enum ErrorKind implements Comparable<ErrorKind> {
  /// The `type_hint` string is not `"any"`, `"void"`, a concrete type,
  /// or a `ref<T>` string.
  InvalidType,

  /// Two source operands carry different concrete types and the
  /// operation requires they agree.
  TypeMismatch,

  /// A `jmp_if_true` or `jmp_if_false` has a source operand with a
  /// concrete type other than `"bool"`.
  ConditionNotBool;

  @override
  int compareTo(ErrorKind other) => index.compareTo(other.index);

  /// Severity order, mirroring the reference's derived `Ord`.
  bool operator <(ErrorKind other) => index < other.index;

  /// Severity order, mirroring the reference's derived `Ord`.
  bool operator <=(ErrorKind other) => index <= other.index;

  /// Severity order, mirroring the reference's derived `Ord`.
  bool operator >(ErrorKind other) => index > other.index;

  /// Severity order, mirroring the reference's derived `Ord`.
  bool operator >=(ErrorKind other) => index >= other.index;

  @override
  String toString() => name;
}

/// A fatal type-checking error attached to a specific instruction.
class TypeCheckError {
  /// Create an error record.
  TypeCheckError({
    required this.fnName,
    required this.instrIdx,
    required this.kind,
    required this.message,
  });

  /// Name of the function containing the faulty instruction.
  final String fnName;

  /// Zero-based index of the instruction within the function's list.
  final int instrIdx;

  /// The category of the error.
  final ErrorKind kind;

  /// Human-readable explanation suitable for printing to a developer.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is TypeCheckError &&
      other.fnName == fnName &&
      other.instrIdx == instrIdx &&
      other.kind == kind &&
      other.message == message;

  @override
  int get hashCode => Object.hash(fnName, instrIdx, kind, message);

  @override
  String toString() => '[$kind] $fnName:$instrIdx — $message';
}

/// A non-fatal type-check warning attached to a specific instruction.
///
/// Warnings do not block code generation.
class TypeCheckWarning {
  /// Create a warning record.
  TypeCheckWarning({
    required this.fnName,
    required this.instrIdx,
    required this.message,
  });

  /// Name of the function containing the instruction.
  final String fnName;

  /// Zero-based index within the function's instruction list.
  final int instrIdx;

  /// Human-readable description of the warning.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is TypeCheckWarning &&
      other.fnName == fnName &&
      other.instrIdx == instrIdx &&
      other.message == message;

  @override
  int get hashCode => Object.hash(fnName, instrIdx, message);

  @override
  String toString() => '[warn] $fnName:$instrIdx — $message';
}
