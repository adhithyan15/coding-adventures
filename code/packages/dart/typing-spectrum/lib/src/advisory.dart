/// Compilation advisory — per-module and per-function strategy.
///
/// The Dart lane of the reference `advisory` module: [advise]
/// combines type-tier information with the strategy tables
/// ([CompilationMode] + [JitPromotionThreshold]) into a
/// human- and machine-readable compilation plan. Pure data
/// transformation — the module is not mutated.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';

import 'mode.dart';
import 'threshold.dart';

/// Compilation strategy for a single function.
///
/// Computed from the function's `FunctionTypeStatus` (already set
/// by `inferAndCheck`). Read-only data — nothing is mutated.
class FunctionAdvisory {
  /// Create an advisory record.
  const FunctionAdvisory({
    required this.name,
    required this.tier,
    required this.mode,
    required this.jitThreshold,
    required this.typedFraction,
  });

  /// The function name.
  final String name;

  /// The typing tier derived from this function's `type_hint`s.
  final TypingTier tier;

  /// The recommended compilation mode for this function in isolation.
  final CompilationMode mode;

  /// JIT promotion threshold for this function.
  final JitPromotionThreshold jitThreshold;

  /// Fraction of data-flow instructions with a concrete `type_hint`.
  final double typedFraction;

  /// Short human-readable summary for CLI / log output.
  String summary() =>
      '${_padRight(name, 30)}  tier=${_padRight(tier.toString(), 18)}  '
      'mode=${_padRight(mode.toString(), 18)}  jit=${jitThreshold.label()}  '
      'typed=${_formatWhole(typedFraction * 100.0)}%';

  @override
  bool operator ==(Object other) =>
      other is FunctionAdvisory &&
      other.name == name &&
      other.tier == tier &&
      other.mode == mode &&
      other.jitThreshold == jitThreshold &&
      other.typedFraction == typedFraction;

  @override
  int get hashCode =>
      Object.hash(name, tier, mode, jitThreshold, typedFraction);
}

/// Module-level compilation advisory.
///
/// Obtain via [advise].
class CompilationAdvisory {
  /// Create an advisory record.
  CompilationAdvisory({
    required this.moduleName,
    required this.moduleTier,
    required this.recommendedMode,
    required this.warningCount,
    required List<FunctionAdvisory> functions,
  }) : functions = List.of(functions);

  /// Name of the IIRModule this advisory covers.
  final String moduleName;

  /// Overall typing tier for the module: the average `typed_fraction`
  /// across all functions, classified with [TypingTier.fromFraction].
  final TypingTier moduleTier;

  /// Recommended compilation mode for the module as a whole.
  final CompilationMode recommendedMode;

  /// The number of warnings the type checker found in the module.
  final int warningCount;

  /// Per-function advisories, in `IIRModule.functions` order.
  final List<FunctionAdvisory> functions;

  /// Human-readable multi-line summary for CLI output. Stable format.
  String summary() {
    final lines = [
      'Module: $moduleName  tier=$moduleTier  mode=$recommendedMode  '
          'warnings=$warningCount',
    ];
    for (final fa in functions) {
      lines.add('  fn  ${fa.summary()}');
    }
    return lines.join('\n');
  }

  /// Functions whose typing tier is `Untyped`.
  List<FunctionAdvisory> fullyUntypedFunctions() => [
    for (final fa in functions)
      if (fa.tier.isUntyped()) fa,
  ];

  /// Functions that are `FullyTyped`.
  List<FunctionAdvisory> fullyTypedFunctions() => [
    for (final fa in functions)
      if (fa.tier.isFullyTyped()) fa,
  ];

  /// Whether the module requires the deopt mechanism.
  bool requiresDeopt() => recommendedMode.requiresDeopt();

  @override
  bool operator ==(Object other) =>
      other is CompilationAdvisory &&
      other.moduleName == moduleName &&
      other.moduleTier == moduleTier &&
      other.recommendedMode == recommendedMode &&
      other.warningCount == warningCount &&
      _advisoriesEqual(other.functions, functions);

  @override
  int get hashCode => Object.hash(
    moduleName,
    moduleTier,
    recommendedMode,
    warningCount,
    Object.hashAll(functions),
  );
}

bool _advisoriesEqual(List<FunctionAdvisory> a, List<FunctionAdvisory> b) {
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

/// Compute a [CompilationAdvisory] for [module].
///
/// The module **must have been preprocessed** by `inferAndCheck`
/// (or `inferTypesMut`) first. [advise] reads the
/// `FunctionTypeStatus` that inference set; it does not run
/// inference itself.
CompilationAdvisory advise(iir.IIRModule module) {
  // ── Run type checker to count warnings (read-only) ───────────────
  final report = checkModule(module);

  // ── Build per-function advisories ────────────────────────────────
  final functions = <FunctionAdvisory>[];
  var totalTyped = 0.0;
  var totalDataFlow = 0;

  for (final func in module.functions) {
    // Count data-flow instructions (those with a dest register).
    var dataFlow = 0;
    var typedCount = 0;
    for (final instr in func.instructions) {
      if (instr.dest != null) {
        dataFlow++;
        if (instr.typeHint != 'any') {
          typedCount++;
        }
      }
    }

    final typedFraction = dataFlow == 0 ? 1.0 : typedCount / dataFlow;

    totalTyped += typedCount;
    totalDataFlow += dataFlow;

    // Derive per-function tier from the FunctionTypeStatus already set.
    final tier = _functionStatusToTier(func.typeStatus, typedFraction);
    final mode = CompilationMode.recommendedFor(tier);
    final jitThreshold = JitPromotionThreshold.forTier(tier);

    functions.add(
      FunctionAdvisory(
        name: func.name,
        tier: tier,
        mode: mode,
        jitThreshold: jitThreshold,
        typedFraction: typedFraction,
      ),
    );
  }

  // ── Module-level tier (average typed fraction) ────────────────────
  final moduleFraction = totalDataFlow == 0 ? 1.0 : totalTyped / totalDataFlow;
  final moduleTier = TypingTier.fromFraction(moduleFraction);
  final recommendedMode = CompilationMode.recommendedFor(moduleTier);

  return CompilationAdvisory(
    moduleName: module.name,
    moduleTier: moduleTier,
    recommendedMode: recommendedMode,
    warningCount: report.warnings.length,
    functions: functions,
  );
}

/// Convert a `FunctionTypeStatus` (set by the type checker) + a
/// measured [typedFraction] to the [TypingTier] used here.
///
/// `PartiallyTyped` carries no fraction, so the precisely measured
/// one is used for smooth threshold interpolation.
TypingTier _functionStatusToTier(
  iir.FunctionTypeStatus status,
  double typedFraction,
) {
  switch (status) {
    case iir.FunctionTypeStatus.FullyTyped:
      return const FullyTyped();
    case iir.FunctionTypeStatus.Untyped:
      return const Untyped();
    case iir.FunctionTypeStatus.PartiallyTyped:
      return TypingTier.fromFraction(typedFraction);
  }
}

/// Pad [s] on the right to [width] characters (counted as Unicode
/// scalar values, like Rust's `format!` width — not UTF-16 units).
String _padRight(String s, int width) {
  final len = s.runes.length;
  if (len >= width) {
    return s;
  }
  return '$s${' ' * (width - len)}';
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
