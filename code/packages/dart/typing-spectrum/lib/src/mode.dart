/// The five compilation modes of the LANG pipeline.
///
/// The Dart lane of the reference `mode` module: the enum plus query
/// methods so the pipeline reasons about modes uniformly.
///
/// The reference marks the enum `#[non_exhaustive]` for future
/// growth; Dart has no equivalent, so matching here is exhaustive.
library;

import 'dart:typed_data';

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';

/// The five compilation modes of the LANG pipeline.
///
/// Use [CompilationMode.recommendedFor] for a data-driven suggestion
/// from a [TypingTier].
enum CompilationMode {
  /// **Mode 1** — tree-walking interpretation of `IIRModule`.
  /// Baseline speed; the deopt target itself (no deopt needed).
  TreeWalking,

  /// **Mode 2** — ahead-of-time compilation without a profile.
  /// Typed instructions → native; untyped → runtime calls. No
  /// speculation, so no deopt required.
  AotNoProfile,

  /// **Mode 3** — ahead-of-time compilation with a PGO profile
  /// artefact. Speculative native code plus deopt anchors.
  AotWithPgo,

  /// **Mode 4** — JIT tier-up from the interpreter on call-count.
  Jit,

  /// **Mode 5** — compound JIT → profile → AOT-with-PGO.
  JitThenAotWithPgo;

  /// Recommend the best **initial** compilation mode for a module at
  /// the given typing tier.
  ///
  /// | Tier | Recommended mode |
  /// |------|-----------------|
  /// | `FullyTyped` | `AotNoProfile` |
  /// | `Partial` ≥ 70% | `AotNoProfile` |
  /// | `Partial` < 70% | `Jit` |
  /// | `Untyped` | `Jit` |
  static CompilationMode recommendedFor(TypingTier tier) => switch (tier) {
        FullyTyped() => CompilationMode.AotNoProfile,
        Partial(:final fraction) => _toF32(fraction) >= _f32Seventy
            ? CompilationMode.AotNoProfile
            : CompilationMode.Jit,
        Untyped() => CompilationMode.Jit,
      };

  /// Human-readable one-line description of this mode.
  String description() => switch (this) {
        CompilationMode.TreeWalking =>
          'Mode 1: Tree-walking interpretation (baseline)',
        CompilationMode.AotNoProfile =>
          'Mode 2: AOT-no-profile (typed → native, untyped → runtime calls)',
        CompilationMode.AotWithPgo =>
          'Mode 3: AOT-with-PGO (speculation + deopt anchors from .ldp profile)',
        CompilationMode.Jit =>
          'Mode 4: JIT tier-up (live type observations → native code in-process)',
        CompilationMode.JitThenAotWithPgo =>
          'Mode 5: JIT-then-AOT-PGO (run JIT, save .ldp, AOT-compile for release)',
      };

  /// Whether this mode requires the deopt mechanism.
  bool requiresDeopt() => switch (this) {
        CompilationMode.AotWithPgo ||
        CompilationMode.Jit ||
        CompilationMode.JitThenAotWithPgo =>
          true,
        _ => false,
      };

  /// Whether this mode needs a `.ldp` profile artefact as **input**.
  bool requiresProfileInput() => switch (this) {
        CompilationMode.AotWithPgo || CompilationMode.JitThenAotWithPgo => true,
        _ => false,
      };

  /// Whether this mode **writes** a `.ldp` artefact.
  bool writesProfile() => switch (this) {
        CompilationMode.Jit || CompilationMode.JitThenAotWithPgo => true,
        _ => false,
      };

  /// Approximate speedup range over tree-walking interpretation at
  /// the given typing tier (spec ballpark figures, not guarantees).
  (int, int) expectedSpeedupOverInterp(TypingTier tier) {
    final fullyTyped = tier is FullyTyped;
    final partial = tier is Partial;
    switch (this) {
      case CompilationMode.TreeWalking:
        return (1, 1);
      case CompilationMode.AotNoProfile:
        if (fullyTyped) {
          return (50, 100);
        }
        if (partial) {
          return (5, 30);
        }
        return (3, 10);
      case CompilationMode.AotWithPgo:
        return fullyTyped ? (50, 100) : (30, 50);
      case CompilationMode.Jit:
        // Modest when already typed: less to learn.
        return fullyTyped ? (10, 30) : (30, 50);
      case CompilationMode.JitThenAotWithPgo:
        return fullyTyped ? (50, 100) : (30, 50);
    }
  }

  @override
  String toString() => switch (this) {
        CompilationMode.TreeWalking => 'tree-walking',
        CompilationMode.AotNoProfile => 'aot-no-profile',
        CompilationMode.AotWithPgo => 'aot-with-pgo',
        CompilationMode.Jit => 'jit',
        CompilationMode.JitThenAotWithPgo => 'jit-then-aot-pgo',
      };
}

/// The 70% recommendation boundary at `f32` precision, mirroring the
/// reference's `f32` comparison.
final double _f32Seventy = _toF32(0.70);

/// Round [x] to `f32` precision (round-half-even, IEEE default),
/// mirroring the reference's `f32` tier payloads and comparisons.
double _toF32(double x) {
  final buf = Float32List(1);
  buf[0] = x;
  return buf[0];
}
