/// `TypeCheckReport` — the result of a type-checking pass over a module.
///
/// The Dart lane of the reference `report` module.
///
/// A report answers "how typed is this module, and where are the
/// problems?": the [TypingTier] classification, any [TypeCheckError]s,
/// any [TypeCheckWarning]s, and the map of inferred type annotations.
library;

import 'errors.dart';
import 'tier.dart';

/// The complete type-check result for an `IIRModule`.
///
/// Returned by `checkModule` and `inferAndCheck`. All fields are public,
/// mirroring the reference struct (whose fields are all `pub`, so
/// construction is the struct literal this constructor ports).
class TypeCheckReport {
  /// Create a report. [tier] must agree with [typedFraction]:
  /// `0.0` → [Untyped], `1.0` → [FullyTyped], anything between →
  /// [Partial]. Prefer `checkModule`/`inferAndCheck`, which build
  /// consistent reports.
  TypeCheckReport({
    required this.tier,
    required this.typedFraction,
    required List<TypeCheckError> errors,
    required List<TypeCheckWarning> warnings,
    required Map<String, String> inferredTypes,
  })  : errors = List.of(errors),
        warnings = List.of(warnings),
        inferredTypes = Map.of(inferredTypes);

  /// The typing tier of the module.
  final TypingTier tier;

  /// The fraction of data-flow instructions (those with a `dest`
  /// register) that carry a **concrete** `type_hint`.
  final double typedFraction;

  /// Fatal errors detected. Each one degrades its instruction to a
  /// generic call-runtime operation.
  final List<TypeCheckError> errors;

  /// Non-fatal warnings detected (informational only).
  final List<TypeCheckWarning> warnings;

  /// Types inferred by the inference pass for destination registers:
  /// variable name → concrete type string. Empty when only
  /// `checkModule` ran (no inference pass).
  Map<String, String> inferredTypes;

  /// Return `true` if there are no fatal errors.
  bool ok() => errors.isEmpty;

  /// Return a short summary string suitable for log output.
  String summary() =>
      'tier=$tier typed=${_formatWhole(typedFraction * 100.0)}% '
      'errors=${errors.length} warnings=${warnings.length} '
      'inferred=${inferredTypes.length}';

  @override
  String toString() => summary();
}

/// Format a double exactly like Rust's `{:.0}`: round to the nearest
/// integer, ties to even, with `NaN`/`inf`/`-inf` for the specials.
String _formatWhole(double x) {
  if (x.isNaN) {
    return 'NaN';
  }
  if (x == double.infinity) {
    return 'inf';
  }
  if (x == double.negativeInfinity) {
    return '-inf';
  }
  // Beyond 2^53 no double has a fractional part, so any rounding agrees.
  if (x.abs() >= 9007199254740992.0) {
    return x.toStringAsFixed(0);
  }
  final negative = x < 0;
  final a = negative ? -x : x;
  final t = a.truncate();
  final f = a - t;
  final int r;
  if (f < 0.5) {
    r = t;
  } else if (f > 0.5) {
    r = t + 1;
  } else {
    r = t.isEven ? t : t + 1;
  }
  return '${negative ? '-' : ''}$r';
}
