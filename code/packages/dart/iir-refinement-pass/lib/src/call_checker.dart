/// Call-site refinement checker for the refinement pass.
///
/// The Dart lane of the reference `call_checker` module.
///
/// For every `call` instruction in a function, this module resolves the
/// callee name from `srcs[0]`, looks up the callee's [iir.IIRFunction] in
/// the module to find its `paramRefinements`, resolves evidence for each
/// argument `srcs[i + 1]` that has a corresponding annotation, and calls
/// [lrc.Checker.check].
///
/// Evidence resolution:
///
/// | Argument operand | Evidence |
/// |---|---|
/// | [iir.OpInt] | `Concrete(value)` |
/// | [iir.OpVar] in the [ConstMap] | `Concrete(map[name])` |
/// | [iir.OpVar] not in the [ConstMap] | `Unconstrained` |
/// | anything else | `Unconstrained` |
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;

import 'const_prop.dart';
import 'refinement_pass.dart';

/// Check every `call` instruction in [func] against the callee's
/// `paramRefinements`.
///
/// Results are appended to [errors]. [func] owns the caller context (used
/// in error messages), and [module] is needed to look up each callee.
void checkCalls(
  iir.IIRFunction func,
  iir.IIRModule module,
  ConstMap constMap,
  RefinementMode mode,
  List<RefinementError> errors,
) {
  final checker = lrc.Checker();

  for (final instr in func.instructions) {
    // Only `call` instructions carry argument evidence.
    if (instr.op != 'call') {
      continue;
    }

    // srcs[0] = callee name (Var). srcs[1..] = arguments.
    if (instr.srcs.isEmpty) {
      continue; // malformed call; skip gracefully
    }
    final first = instr.srcs.first;
    if (first is! iir.OpVar) {
      continue; // malformed call; skip gracefully
    }
    final calleeName = first.name;

    // Look up the callee function definition.
    final callee = module.getFunction(calleeName);
    if (callee == null) {
      continue; // external function; no annotation to check
    }

    // Nothing to check if the callee has no refinement annotations.
    if (callee.paramRefinements.isEmpty) {
      continue;
    }

    // Walk arguments (srcs[1..]) and check each annotated parameter.
    final args = instr.srcs.sublist(1);
    for (var i = 0; i < args.length; i++) {
      // Get the annotation for parameter i (if any).
      final refinements = callee.paramRefinements;
      final annotation = i < refinements.length ? refinements[i] : null;
      if (annotation == null) {
        continue; // no annotation for this parameter index
      }

      // Resolve compile-time evidence for this argument.
      final evidence = _resolveEvidence(args[i], constMap);

      // Ask the solver.
      final outcome = checker.check(annotation, evidence);

      switch (outcome) {
        case lrc.ProvenSafe():
          // No error — value provably satisfies the annotation.
          break;
        case lrc.ProvenUnsafe():
          final cx = outcome.counterExample()!;
          errors.add(RefinementError(
            function: func.name,
            site: 'call to `$calleeName`, argument $i',
            counterExample: cx.value,
            description: cx.description,
          ));
        case lrc.Unknown():
          if (mode == RefinementMode.Strict) {
            errors.add(RefinementError(
              function: func.name,
              site: 'call to `$calleeName`, argument $i '
                  '(UNKNOWN in strict mode)',
              counterExample: BigInt.zero,
              description: outcome.reason,
            ));
          }
        // In Lenient mode, UNKNOWN is silently ignored.
      }
    }
  }
}

/// Resolve compile-time evidence from a single `call` argument operand.
///
/// - [iir.OpInt] → `Concrete(value)` (literal in the call itself)
/// - [iir.OpVar] in [constMap] → `Concrete(map[name])`
/// - everything else → `Unconstrained`
lrc.Evidence _resolveEvidence(iir.Operand operand, ConstMap constMap) {
  if (operand is iir.OpInt) {
    return lrc.Concrete(BigInt.from(operand.value));
  }
  if (operand is iir.OpVar) {
    final v = constMap[operand.name];
    if (v != null) {
      return lrc.Concrete(v);
    }
    return const lrc.Unconstrained();
  }
  return const lrc.Unconstrained();
}
