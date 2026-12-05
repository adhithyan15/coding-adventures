/// `LinkError` — all failure modes the static linker can produce.
///
/// The Dart lane of the reference `error` module.
///
/// A linker that guesses is worse than one that refuses: every
/// variant carries enough context for an actionable diagnostic, and
/// bad input is reported, never crashed on.
library;

/// All failure modes that `link` can produce.
sealed class LinkError implements Exception {
  const LinkError();
}

/// An import could not be resolved to any exported function.
final class Unresolved extends LinkError {
  /// Create the error.
  const Unresolved({
    required this.importingModule,
    required this.importModule,
    required this.importFunction,
  });

  /// The module that declared the unsatisfied import.
  final String importingModule;

  /// The module name the import expected to find the function in.
  final String importModule;

  /// The function name (public name) that was not found.
  final String importFunction;

  @override
  bool operator ==(Object other) =>
      other is Unresolved &&
      other.importingModule == importingModule &&
      other.importModule == importModule &&
      other.importFunction == importFunction;

  @override
  int get hashCode =>
      Object.hash(runtimeType, importingModule, importModule, importFunction);

  @override
  String toString() =>
      'LinkError::Unresolved: module ${_q(importingModule)} requires '
      '${_q(importModule)}::${_q(importFunction)} but no matching export '
      'was found';
}

/// An import was resolved but the type signatures don't match.
final class TypeMismatch extends LinkError {
  /// Create the error.
  TypeMismatch({
    required this.importingModule,
    required this.exportingModule,
    required this.function,
    required List<String> expected,
    required List<String> actual,
  })  : expected = List.of(expected),
        actual = List.of(actual);

  /// The module that declared the import with mismatched types.
  final String importingModule;

  /// The module that exports the function.
  final String exportingModule;

  /// The function name (public name).
  final String function;

  /// What the importer expected (`import.param_types`).
  final List<String> expected;

  /// What the exporter actually has.
  final List<String> actual;

  @override
  bool operator ==(Object other) =>
      other is TypeMismatch &&
      other.importingModule == importingModule &&
      other.exportingModule == exportingModule &&
      other.function == function &&
      _listsEqual(other.expected, expected) &&
      _listsEqual(other.actual, actual);

  @override
  int get hashCode => Object.hash(runtimeType, importingModule, exportingModule,
      function, Object.hashAll(expected), Object.hashAll(actual));

  @override
  String toString() =>
      'LinkError::TypeMismatch: ${_q(importingModule)} imports '
      '${_q(exportingModule)}::${_q(function)} with params '
      '${_qList(expected)} but exporter has ${_qList(actual)}';
}

/// The same `(module_name, public_name)` key is exported twice.
final class DuplicateExport extends LinkError {
  /// Create the error.
  const DuplicateExport({
    required this.moduleName,
    required this.functionName,
  });

  /// The module name in question.
  final String moduleName;

  /// The public function name in question.
  final String functionName;

  @override
  bool operator ==(Object other) =>
      other is DuplicateExport &&
      other.moduleName == moduleName &&
      other.functionName == functionName;

  @override
  int get hashCode => Object.hash(runtimeType, moduleName, functionName);

  @override
  String toString() => 'LinkError::DuplicateExport: multiple modules export '
      '${_q(moduleName)}::${_q(functionName)}';
}

/// Two *different* modules export the same public name.
final class ConflictingExport extends LinkError {
  /// Create the error.
  const ConflictingExport({
    required this.functionName,
    required this.firstModule,
    required this.secondModule,
  });

  /// The public name both modules claim.
  final String functionName;

  /// The module that claimed it first (input order).
  final String firstModule;

  /// The module that tried to claim it again.
  final String secondModule;

  @override
  bool operator ==(Object other) =>
      other is ConflictingExport &&
      other.functionName == functionName &&
      other.firstModule == firstModule &&
      other.secondModule == secondModule;

  @override
  int get hashCode =>
      Object.hash(runtimeType, functionName, firstModule, secondModule);

  @override
  String toString() =>
      'LinkError::ConflictingExport: modules ${_q(firstModule)} and '
      '${_q(secondModule)} both export ${_q(functionName)}';
}

/// Two input modules have the same `IIRModule.name`.
final class DuplicateModuleName extends LinkError {
  /// Create the error.
  const DuplicateModuleName(this.moduleName);

  /// The name that appears more than once.
  final String moduleName;

  @override
  bool operator ==(Object other) =>
      other is DuplicateModuleName && other.moduleName == moduleName;

  @override
  int get hashCode => Object.hash(runtimeType, moduleName);

  @override
  String toString() =>
      'LinkError::DuplicateModuleName: more than one input module is '
      'named ${_q(moduleName)}';
}

/// The entry module's `entry_point` does not resolve inside that module.
final class UnresolvedEntryPoint extends LinkError {
  /// Create the error.
  const UnresolvedEntryPoint({
    required this.moduleName,
    required this.entryPoint,
  });

  /// The module whose entry point was used.
  final String moduleName;

  /// The entry-point name that did not resolve.
  final String entryPoint;

  @override
  bool operator ==(Object other) =>
      other is UnresolvedEntryPoint &&
      other.moduleName == moduleName &&
      other.entryPoint == entryPoint;

  @override
  int get hashCode => Object.hash(runtimeType, moduleName, entryPoint);

  @override
  String toString() =>
      'LinkError::UnresolvedEntryPoint: module ${_q(moduleName)} names '
      'entry point ${_q(entryPoint)}, which it neither defines nor imports';
}

/// A function reference names something that is neither a function of
/// its module nor the local name of one of its imports.
final class UndeclaredCall extends LinkError {
  /// Create the error.
  const UndeclaredCall({
    required this.inModule,
    required this.inFunction,
    required this.callee,
  });

  /// The module containing the bad call instruction.
  final String inModule;

  /// The function containing the bad call instruction.
  final String inFunction;

  /// The callee name that was neither local nor imported.
  final String callee;

  @override
  bool operator ==(Object other) =>
      other is UndeclaredCall &&
      other.inModule == inModule &&
      other.inFunction == inFunction &&
      other.callee == callee;

  @override
  int get hashCode => Object.hash(runtimeType, inModule, inFunction, callee);

  @override
  String toString() =>
      'LinkError::UndeclaredCall: function ${_q(inFunction)} in module '
      '${_q(inModule)} calls ${_q(callee)} which is not a local function '
      'or declared import';
}

/// The batch of errors `link` throws when linking fails.
///
/// The reference returns `Result<_, Vec<LinkError>>`; Dart ports the
/// `Vec` as this carrier exception so no error is lost.
class LinkErrors implements Exception {
  /// Create the carrier. Never empty when thrown by `link`.
  const LinkErrors(this.errors);

  /// Every error found, in check order.
  final List<LinkError> errors;

  @override
  String toString() => errors.map((e) => e.toString()).join('\n');
}

bool _listsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Render a string like Rust's `{:?}`: double-quoted with escapes.
String _q(String s) {
  final out = StringBuffer('"');
  for (final c in s.runes) {
    switch (c) {
      case 0x09:
        out.write(r'\t');
      case 0x0A:
        out.write(r'\n');
      case 0x0D:
        out.write(r'\r');
      case 0x22:
        out.write(r'\"');
      case 0x5C:
        out.write(r'\\');
      case _ when c < 0x20 || c == 0x7F:
        out.write('\\u{${c.toRadixString(16)}}');
      default:
        out.writeCharCode(c);
    }
  }
  out.write('"');
  return out.toString();
}

/// Render a string list like Rust's `{:?}`: `["a", "b"]`.
String _qList(List<String> vs) => '[${vs.map(_q).join(', ')}]';
