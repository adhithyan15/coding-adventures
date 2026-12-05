/// Program-scope refinement checker (LANG23 PR 23-G).
///
/// The Dart lane of the reference `program_checker` module.
library;

import 'function_checker.dart';
import 'module_checker.dart';

// ---------------------------------------------------------------------------
// ViolationKind — what kind of annotation is missing
// ---------------------------------------------------------------------------

/// The kind of missing annotation that caused a violation.
sealed class ViolationKind {
  const ViolationKind();
}

/// A function parameter carries no refinement annotation.
final class UnrefinedParam extends ViolationKind {
  const UnrefinedParam({required this.paramIndex, required this.paramName});

  /// Zero-based index of the unrefined parameter.
  final int paramIndex;

  /// Name of the unrefined parameter (from the `FunctionSignature`).
  final String paramName;

  @override
  bool operator ==(Object other) =>
      other is UnrefinedParam &&
      other.paramIndex == paramIndex &&
      other.paramName == paramName;

  @override
  int get hashCode => Object.hash(paramIndex, paramName);
}

/// The function's return type carries no refinement annotation.
final class UnrefinedReturn extends ViolationKind {
  const UnrefinedReturn();

  @override
  bool operator ==(Object other) => other is UnrefinedReturn;

  @override
  int get hashCode => 0xe7;
}

// ---------------------------------------------------------------------------
// AnnotationViolation — one missing annotation
// ---------------------------------------------------------------------------

/// A single annotation violation in the program's public surface.
class AnnotationViolation {
  const AnnotationViolation(
      {required this.moduleName,
      required this.functionName,
      required this.kind,
      required this.description});

  /// Name of the module containing the violating function.
  final String moduleName;

  /// Name of the violating function.
  final String functionName;

  /// The kind of missing annotation.
  final ViolationKind kind;

  /// Human-readable description suitable for a compiler error message.
  final String description;
}

// ---------------------------------------------------------------------------
// ProgramCheckResult — aggregate outcome
// ---------------------------------------------------------------------------

/// The aggregate outcome of checking an entire program's public surface.
class ProgramCheckResult {
  ProgramCheckResult({required List<AnnotationViolation> violations})
      : violations = List.of(violations);

  /// All annotation violations found, in module-then-function order.
  final List<AnnotationViolation> violations;

  /// Returns `true` if no violations were found.
  bool isClean() => violations.isEmpty;

  /// Returns `true` if at least one violation was found.
  bool hasViolations() => violations.isNotEmpty;

  /// The total number of annotation violations.
  int violationCount() => violations.length;

  /// A multi-line human-readable error message listing all violations.
  ///
  /// Returns an empty string if [isClean].
  String errorMessage() {
    if (violations.isEmpty) {
      return '';
    }
    final out = StringBuffer(
        '${violations.length} refinement annotation violation(s) found:\n');
    for (final v in violations) {
      out.write('  ');
      out.write(v.description);
      out.write('\n');
    }
    return out.toString();
  }

  /// The names of modules that contain at least one violation.
  List<String> violatingModules() {
    final modules = [for (final v in violations) v.moduleName];
    // Rust `Vec::dedup` removes consecutive duplicates only.
    final out = <String>[];
    for (final m in modules) {
      if (out.isEmpty || out.last != m) {
        out.add(m);
      }
    }
    return out;
  }
}

// ---------------------------------------------------------------------------
// ProgramModule — a named module with its public scope
// ---------------------------------------------------------------------------

/// A named module with its public function-signature registry.
class ProgramModule {
  const ProgramModule({required this.name, required this.scope});

  /// Human-readable module name, used in violation descriptions.
  final String name;

  /// The module's public function-signature registry.
  final ModuleScope scope;
}

// ---------------------------------------------------------------------------
// ProgramChecker — the entry point
// ---------------------------------------------------------------------------

/// Program-scope (rung 4) refinement annotation checker.
///
/// Audits the public surface of every module in the program for missing
/// refinement annotations. Purely structural — never invokes the solver.
class ProgramChecker {
  /// Construct a program checker.
  ///
  /// By default only unrefined **parameters** are flagged. Use
  /// [withReturnTypeChecking] to opt into return-type enforcement.
  ProgramChecker() : checkReturnTypes = false;

  ProgramChecker._(this.checkReturnTypes);

  /// Whether to also flag unrefined return types as violations.
  final bool checkReturnTypes;

  /// Enable return-type annotation checking.
  ProgramChecker withReturnTypeChecking() => ProgramChecker._(true);

  /// Check the public surfaces of all modules in [modules].
  ProgramCheckResult checkProgram(List<ProgramModule> modules) {
    final violations = <AnnotationViolation>[];

    for (final module in modules) {
      for (final (fnName, sig) in module.scope.iter()) {
        _checkFunction(module.name, fnName, sig, violations);
      }
    }

    return ProgramCheckResult(violations: violations);
  }

  void _checkFunction(String moduleName, String functionName,
      FunctionSignature sig, List<AnnotationViolation> out) {
    // ── Parameter annotations ──────────────────────────────────────────
    for (var i = 0; i < sig.params.length; i++) {
      final (paramName, rt) = sig.params[i];
      if (rt.isUnrefined()) {
        out.add(AnnotationViolation(
            moduleName: moduleName,
            functionName: functionName,
            kind: UnrefinedParam(paramIndex: i, paramName: paramName),
            description: '[$moduleName] $functionName: '
                "parameter $i '$paramName' has no refinement "
                "annotation (': any')"));
      }
    }

    // ── Return type annotation ─────────────────────────────────────────
    if (checkReturnTypes && sig.returnType.isUnrefined()) {
      out.add(AnnotationViolation(
          moduleName: moduleName,
          functionName: functionName,
          kind: const UnrefinedReturn(),
          description: '[$moduleName] $functionName: '
              "return type has no refinement annotation (': any')"));
    }
  }
}
