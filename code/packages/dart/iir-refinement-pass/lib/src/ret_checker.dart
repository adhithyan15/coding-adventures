/// Return-site refinement checker for the refinement pass.
///
/// The Dart lane of the reference `ret_checker` module.
///
/// For each function that has a `returnRefinement`, this module scans the
/// function's instruction list for every `ret` instruction and checks
/// whether the returned value provably satisfies the declared return
/// annotation, using the function's [ConstMap] to turn constant-valued
/// variable references into concrete evidence.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;

import 'const_prop.dart';
import 'refinement_pass.dart';

/// Check every `ret` instruction in [func] against
/// `func.returnRefinement`.
///
/// If the function carries no `returnRefinement` this returns immediately
/// with no errors. Results are appended to [errors].
void checkReturns(
  iir.IIRFunction func,
  ConstMap constMap,
  RefinementMode mode,
  List<RefinementError> errors,
) {
  // Fast path: no return annotation means nothing to check.
  final annotation = func.returnRefinement;
  if (annotation == null) {
    return;
  }

  final checker = lrc.Checker();

  for (final instr in func.instructions) {
    if (instr.op != 'ret') {
      continue;
    }

    // Resolve the returned value's evidence.
    final first = instr.srcs.isEmpty ? null : instr.srcs.first;
    final lrc.Evidence evidence;
    if (first is iir.OpInt) {
      evidence = lrc.Concrete(BigInt.from(first.value));
    } else if (first is iir.OpVar) {
      final v = constMap[first.name];
      evidence = v != null ? lrc.Concrete(v) : const lrc.Unconstrained();
    } else {
      evidence = const lrc.Unconstrained();
    }

    final outcome = checker.check(annotation, evidence);

    switch (outcome) {
      case lrc.ProvenSafe():
        break;
      case lrc.ProvenUnsafe():
        final cx = outcome.counterExample()!;
        errors.add(RefinementError(
          function: func.name,
          site: 'return site',
          counterExample: cx.value,
          description: cx.description,
        ));
      case lrc.Unknown():
        if (mode == RefinementMode.Strict) {
          errors.add(RefinementError(
            function: func.name,
            site: 'return site (UNKNOWN in strict mode)',
            counterExample: BigInt.zero,
            description: outcome.reason,
          ));
        }
    }
  }
}
