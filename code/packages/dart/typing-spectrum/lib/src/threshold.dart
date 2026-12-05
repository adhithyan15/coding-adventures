/// Per-typing-tier JIT call-count thresholds.
///
/// The Dart lane of the reference `threshold` module: fully typed
/// functions compile before their first call (threshold 0),
/// untyped ones wait for 100 calls, and partial tiers interpolate
/// linearly between 10 and 100.
library;

import 'dart:typed_data';

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';

/// Call-count threshold for [FullyTyped] functions.
///
/// Zero means "compile before the first interpreted call".
const int thresholdFullyTyped = 0;

/// Call-count threshold for the anchor of the [Partial] range
/// (fraction = 1.0).
const int thresholdPartialHi = 10;

/// Call-count threshold for the anchor of the [Partial] range
/// (fraction = 0.0) and for [Untyped].
const int thresholdUntyped = 100;

/// The call count at which the JIT should promote a function from
/// the interpreter tier to native code.
///
/// Obtain via [JitPromotionThreshold.forTier]. Comparison is `>=`
/// (promote when the function has been called at least this many
/// times).
class JitPromotionThreshold {
  /// Create a threshold directly.
  const JitPromotionThreshold({required this.callCount});

  /// The minimum call count required before promotion.
  ///
  /// - `0` → promote immediately on first dispatch.
  /// - `N > 0` → wait until the interpreter ran the function `N` times.
  final int callCount;

  /// Compute the promotion threshold for the given [TypingTier].
  ///
  /// Partial tiers interpolate: `round(10 + 90 × (1.0 - fraction))`.
  /// The fraction is rounded to `f32` first, mirroring the
  /// reference's `f32` payload widened to `f64` — verified to agree
  /// bit-for-bit with the reference over a 302-case sweep
  /// (naive `f64` arithmetic disagrees 50 times near ties).
  factory JitPromotionThreshold.forTier(TypingTier tier) {
    switch (tier) {
      case FullyTyped():
        return const JitPromotionThreshold(callCount: thresholdFullyTyped);
      case Untyped():
        return const JitPromotionThreshold(callCount: thresholdUntyped);
      case Partial(:final fraction):
        // Linear interpolation: 10 at fraction=1.0, 100 at 0.0.
        // NaN first: Rust's clamp propagates NaN (which then rounds
        // and saturates to 0 via `as u32`), while Dart's clamp
        // returns the upper bound for NaN.
        final f32 = _toF32(fraction);
        if (f32.isNaN) {
          return const JitPromotionThreshold(callCount: 0);
        }
        final frac = f32.clamp(0.0, 1.0);
        final raw = thresholdPartialHi + 90.0 * (1.0 - frac);
        // Non-negative: half-away-from-zero, like `f64::round`.
        return JitPromotionThreshold(callCount: raw.round());
    }
  }

  /// Return `true` when [actualCallCount] has reached or exceeded
  /// the promotion threshold.
  bool shouldPromote(int actualCallCount) => actualCallCount >= callCount;

  /// Human-readable label for use in advisory reports.
  String label() =>
      callCount == 0 ? 'compile-before-first-call' : 'after-$callCount-calls';

  @override
  bool operator ==(Object other) =>
      other is JitPromotionThreshold && other.callCount == callCount;

  @override
  int get hashCode => Object.hash(runtimeType, callCount);

  @override
  String toString() => label();
}

/// Round [x] to `f32` precision (round-half-even, IEEE default),
/// mirroring the reference's `f32` tier payloads.
double _toF32(double x) {
  final buf = Float32List(1);
  buf[0] = x;
  return buf[0];
}
