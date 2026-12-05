/// Generic protocol wiring the refinement solver into any type checker.
///
/// The Dart lane of the reference `lang-refinement-protocol` crate
/// (LANG54): implement [RefinementBridge] once for a language to get
/// [checkCallSiteRefinements] (call-site proof obligations) and
/// [computeIfNarrowing] (flow-sensitive narrowing from `if` guards)
/// for free, backed by the refinement checker's solver infrastructure.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;

/// Whether `Unknown` proof obligations produce diagnostics.
///
/// The solver returns `Unknown` when it cannot determine at compile time
/// whether an annotation holds. The mode decides whether that is an error:
///
/// | Outcome | Lenient | Strict |
/// |---|---|---|
/// | ProvenSafe | silent | silent |
/// | ProvenUnsafe | error | error |
/// | Unknown | silent | error |
enum RefinementMode {
  /// `Unknown` outcomes are silent; only `ProvenUnsafe` is an error.
  Lenient,

  /// Both `Unknown` and `ProvenUnsafe` outcomes are errors.
  Strict,
}

/// A diagnostic produced by refinement checking at a source location.
///
/// Carries enough information for the caller to synthesise an error
/// struct in its own type system.
class RefinementDiagnostic {
  /// Create a diagnostic.
  RefinementDiagnostic({
    required this.message,
    required this.line,
    required this.column,
  });

  /// Human-readable error message, suitable for display to the user.
  final String message;

  /// Source line of the call site (1-indexed).
  final int line;

  /// Source column of the call site (1-indexed).
  final int column;

  @override
  bool operator ==(Object other) =>
      other is RefinementDiagnostic &&
      other.message == message &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(message, line, column);
}

/// The narrowed variable bindings for the two branches of an `if`.
///
/// After calling [computeIfNarrowing], the caller applies these bindings
/// to its scope before inferring each branch, then restores the scope.
class NarrowedBindings<Kind> {
  /// Create a bindings pair.
  NarrowedBindings({required this.trueBranch, required this.falseBranch});

  /// `(variable_name, narrowed_kind)` bindings for the true (then)
  /// branch: each kind narrowed by the guard predicate as-is.
  final List<(String, Kind)> trueBranch;

  /// `(variable_name, narrowed_kind)` bindings for the false (else)
  /// branch: each kind narrowed by the **negation** of the guard
  /// predicate.
  final List<(String, Kind)> falseBranch;
}

/// The bridge between a language's type checker and the generic
/// refinement logic.
///
/// Implement this once for a language to get
/// [checkCallSiteRefinements] and [computeIfNarrowing] for free.
///
/// ## Type parameters
///
/// - `Expr` — the language's AST expression type at call sites (for
///   evidence classification) and guard positions (for narrowing facts).
/// - `Kind` — the language's kind/type representation returned by its
///   type checker.
abstract class RefinementBridge<Expr, Kind> {
  /// Const constructor so implementations can be constant.
  const RefinementBridge();

  /// Classify a call-site argument expression as [lrc.Evidence].
  ///
  /// [inferredKind] is the kind the type checker already computed for
  /// this expression, or `null` if not pre-computed (the bridge may
  /// fall back to `Unconstrained`).
  lrc.Evidence evidenceFor(Expr expr, Kind? inferredKind);

  /// Extract narrowing facts from a guard expression.
  ///
  /// Returns `(variable_name, predicate)` pairs meaning "if this guard
  /// evaluates to true, the named variable satisfies this predicate".
  /// Return an empty list for unanalysable guards — conservative
  /// behaviour (no narrowing) is always safe.
  List<(String, rlt.Predicate)> narrowingFacts(Expr guard);

  /// Narrow a variable's kind by adding a guard predicate.
  ///
  /// Called once per narrowing fact: with the predicate as-is for the
  /// true branch, and with its negation for the false branch.
  Kind narrowKind(Kind base, rlt.Predicate pred);
}

/// Check refinement annotations at a function call site.
///
/// For each annotated parameter position: classify the argument via
/// [RefinementBridge.evidenceFor], run the proof obligation, and map
/// the outcome to diagnostics per [mode] (`ProvenSafe` silent;
/// `ProvenUnsafe` always an error; `Unknown` an error only in
/// [RefinementMode.Strict]).
///
/// Only positions covered by both [argExprs] and [paramRefinements]
/// are checked; extra arguments are silently ignored. Missing
/// [argKinds] entries are passed as `null`.
List<RefinementDiagnostic> checkCallSiteRefinements<Expr, Kind>(
  RefinementBridge<Expr, Kind> bridge,
  String calleeName,
  int callSiteLine,
  int callSiteColumn,
  List<Expr> argExprs,
  List<Kind> argKinds,
  List<rlt.RefinedType?> paramRefinements,
  RefinementMode mode,
) {
  final checker = lrc.Checker();
  final diagnostics = <RefinementDiagnostic>[];

  // Walk argument positions up to the length of paramRefinements.
  // Extra arguments beyond paramRefinements (shouldn't happen after
  // arity checking, but be defensive) are silently ignored.
  final n = paramRefinements.length < argExprs.length
      ? paramRefinements.length
      : argExprs.length;

  for (var i = 0; i < n; i++) {
    // Skip positions with no annotation — no obligation to discharge.
    final rt = paramRefinements[i];
    if (rt == null) {
      continue;
    }

    final argExpr = argExprs[i];
    final argKind = i < argKinds.length ? argKinds[i] : null;

    // Classify the argument as Evidence.
    final evidence = bridge.evidenceFor(argExpr, argKind);

    // Run the proof obligation.
    final outcome = checker.check(rt, evidence);
    switch (outcome) {
      case lrc.ProvenSafe():
        // Annotation holds for all values consistent with evidence.
        // Silent — this is the happy path.
        break;
      case lrc.ProvenUnsafe():
        // Definite compile-time bug — error in all modes.
        final description = outcome.counterExample()!.description;
        diagnostics.add(RefinementDiagnostic(
          message: 'refinement error: argument $i to `$calleeName` '
              'violates annotation: $description',
          line: callSiteLine,
          column: callSiteColumn,
        ));
      case lrc.Unknown():
        // Strict mode treats solver give-up as an error; lenient
        // mode stays silent (the caller emits a runtime check).
        if (mode == RefinementMode.Strict) {
          diagnostics.add(RefinementDiagnostic(
            message: 'refinement error: argument $i to `$calleeName` '
                'cannot be proven to satisfy annotation (strict mode)',
            line: callSiteLine,
            column: callSiteColumn,
          ));
        }
    }
  }

  return diagnostics;
}

/// Compute narrowed bindings for both branches of an `if` expression.
///
/// Extracts `(variable, predicate)` facts from [guard], looks each
/// variable up via [scopeLookup] (skipping variables not in scope),
/// and narrows: predicate as-is for the true branch,
/// [rlt.Predicate.not] of it for the false branch.
NarrowedBindings<Kind> computeIfNarrowing<Expr, Kind>(
  RefinementBridge<Expr, Kind> bridge,
  Expr guard,
  Kind? Function(String) scopeLookup,
) {
  final facts = bridge.narrowingFacts(guard);

  final trueBranch = <(String, Kind)>[];
  final falseBranch = <(String, Kind)>[];

  for (final (variable, pred) in facts) {
    // Only narrow variables that are currently in scope.
    // Variables not found are silently skipped — conservative is safe.
    final baseKind = scopeLookup(variable);
    if (baseKind == null) {
      continue;
    }

    // True branch: narrow by the guard predicate as-is.
    trueBranch.add((variable, bridge.narrowKind(baseKind, pred)));

    // False branch: narrow by the logical negation of the guard
    // predicate.
    final negatedPred = rlt.Predicate.not(pred);
    falseBranch.add((variable, bridge.narrowKind(baseKind, negatedPred)));
  }

  return NarrowedBindings(trueBranch: trueBranch, falseBranch: falseBranch);
}
