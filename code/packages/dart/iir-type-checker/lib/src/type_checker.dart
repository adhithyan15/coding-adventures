/// Optional-typing pipeline entry point.
///
/// The Dart lane of the reference crate root: [inferAndCheck] runs
/// type inference followed by type checking over a whole module.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'check.dart';
import 'infer.dart';
import 'report.dart';

/// Run type inference followed by type checking.
///
/// 1. **Inference** — [inferTypesMut] populates `type_hint` for
///    instructions that are currently `"any"` but whose type can be
///    determined.
/// 2. **Checking** — [checkModule] validates the enriched module.
///
/// The report's `inferredTypes` maps destination variable names to the
/// types that were **newly inferred** (instructions that were `"any"`
/// before this call).
TypeCheckReport inferAndCheck(iir.IIRModule module) {
  // Pass 1: infer types and annotate the module in place.
  final newlyInferred = inferTypesMut(module);

  // Pass 2: validate the now-enriched annotations.
  final report = checkModule(module);

  // Attach the inferred-types map so callers know what was deduced.
  report.inferredTypes = newlyInferred;
  return report;
}
