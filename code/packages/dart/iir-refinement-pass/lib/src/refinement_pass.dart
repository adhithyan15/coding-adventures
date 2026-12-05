/// The refinement obligation pass: mode, error, and entry point.
///
/// The Dart lane of the reference crate root (`lib.rs`): after the
/// compiler emits an [iir.IIRModule], this pass scans call sites and return
/// sites, resolves argument evidence via lightweight constant propagation,
/// and discharges proof obligations through the existing refinement
/// checker.
///
/// For each function in the module:
///
/// 1. Build a [ConstMap] by scanning `const` instructions for integer
///    literals ([buildConstMap]).
/// 2. Call [checkCalls] to scan `call` instructions against the callee's
///    `paramRefinements`.
/// 3. Call [checkReturns] to scan `ret` instructions against the function's
///    own `returnRefinement`.
///
/// The pass runs on the **original IIR before any lowering**, so variable
/// names still correspond to the annotations the compiler attached.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'call_checker.dart';
import 'const_prop.dart';
import 'ret_checker.dart';

/// How to handle `Unknown` outcomes from the constraint solver.
///
/// `ProvenUnsafe` always becomes a compile error regardless of mode.
///
/// The per-binding solver uses Cooper's LIA for integer ranges and DPLL for
/// membership sets. When the evidence is unconstrained (the value comes
/// from user input, a function parameter, or a heap load), the solver
/// cannot determine whether the annotation is satisfied — it returns
/// `Unknown`.
///
/// [Lenient] is the default, matching the reference's `#[default]`.
enum RefinementMode {
  /// `ProvenUnsafe` → error. `Unknown` → silent.
  ///
  /// Matches the behaviour of a type system that only *rejects* programs it
  /// can *prove* wrong.
  Lenient,

  /// `ProvenUnsafe` → error. `Unknown` → error.
  ///
  /// Used for `(typed strict)` modules and for pipelines where soundness is
  /// mandatory.
  Strict,
}

/// A refinement violation found during the pass.
///
/// One [RefinementError] is produced for each proof obligation that the
/// solver determines is `ProvenUnsafe`, or for `Unknown` outcomes when
/// running in [RefinementMode.Strict].
class RefinementError {
  /// Create a violation record.
  RefinementError({
    required this.function,
    required this.site,
    required this.counterExample,
    required this.description,
  });

  /// The function containing the violation (the *caller* for call-site
  /// errors, the *callee* for return-site errors).
  final String function;

  /// Human-readable label identifying which parameter or return site
  /// triggered the error.
  final String site;

  /// The concrete integer value that witnesses the violation
  /// ([BigInt.zero] for `Unknown`-promoted errors in strict mode).
  /// [BigInt] plays the reference's `i128`.
  final BigInt counterExample;

  /// A full sentence from the solver explaining the violation or the
  /// reason the outcome is unknown.
  final String description;

  @override
  String toString() => 'error[E0042]: refinement violation\n'
      '  → function `$function`, $site\n'
      '  counter-example: $counterExample\n'
      '  detail: $description';
}

/// Run the refinement obligation pass over all functions in [module].
///
/// Returns a (possibly empty) list of violations. The caller decides
/// whether to abort compilation or emit warnings.
List<RefinementError> checkModule(
  iir.IIRModule module,
  RefinementMode mode,
) {
  final errors = <RefinementError>[];

  for (final func in module.functions) {
    // Step 1: build the constant-propagation map for this function.
    final constMap = buildConstMap(func);

    // Step 2: check each call site against callee paramRefinements.
    checkCalls(func, module, constMap, mode, errors);

    // Step 3: check each return site against this function's
    // returnRefinement.
    checkReturns(func, constMap, mode, errors);
  }

  return errors;
}
