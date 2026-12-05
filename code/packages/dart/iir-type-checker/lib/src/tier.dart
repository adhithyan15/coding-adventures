/// `TypingTier` — the three-way typing classification for an IIR module.
///
/// The Dart lane of the reference `tier` module.
///
/// A module's `type_hint`s span a spectrum from `Untyped` (all `"any"`)
/// to `FullyTyped` (every data-flow instruction concrete), with
/// [Partial] covering the middle. The tier drives compilation strategy:
/// untyped modules need profile-guided speculation while fully-typed
/// ones compile directly.
library;

/// The typing tier of an `IIRModule`.
///
/// Calculated by `checkModule` after scanning all instructions in a
/// module. Fractions are `double` (the reference uses `f32`); the
/// two-decimal rounding in [TypingTier.fromFraction] and the
/// whole-percent displays match the reference bit-for-bit on every
/// fraction a real module produces (see `_formatWhole`).
sealed class TypingTier {
  const TypingTier();

  /// Classify a pre-computed `typedFraction`.
  ///
  /// Fractions at or below zero become [Untyped]; fractions at or above
  /// one become [FullyTyped]; anything between becomes [Partial] with
  /// the fraction rounded to two decimal places (half away from zero,
  /// like the reference's `f32::round`) so tests comparing fractions
  /// are stable across floating-point arithmetic.
  factory TypingTier.fromFraction(double fraction) {
    if (fraction <= 0.0) {
      return const Untyped();
    }
    if (fraction >= 1.0) {
      return const FullyTyped();
    }
    // NaN fails both comparisons above; the reference then rounds it
    // to Partial(NaN) (float ops never throw), so do the same —
    // `.floor()` would throw on NaN.
    if (fraction.isNaN) {
      return const Partial(double.nan);
    }
    final rounded = ((fraction * 100.0) + 0.5).floor() / 100.0;
    return Partial(rounded);
  }

  /// Return `true` when AOT can compile every function without
  /// relying on the runtime interpreter as a fallback.
  bool isFullyTyped() => this is FullyTyped;

  /// Return `true` when no static type information is available at all.
  bool isUntyped() => this is Untyped;

  /// Return the typed fraction in `[0.0, 1.0]`.
  double typedFraction() => switch (this) {
        Untyped() => 0.0,
        FullyTyped() => 1.0,
        Partial(:final fraction) => fraction,
      };
}

/// All instructions carry `type_hint = "any"`.
///
/// Profile-guided speculation is the only path to specialised code.
final class Untyped extends TypingTier {
  const Untyped();

  @override
  bool operator ==(Object other) => other is Untyped;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'Untyped';
}

/// Some instructions carry concrete type hints.
///
/// The [fraction] payload is the fraction of **data-flow** instructions
/// (those with a destination register) that carry a concrete `type_hint`,
/// rounded to two decimal places.
final class Partial extends TypingTier {
  const Partial(this.fraction);

  /// The typed fraction, strictly between 0 and 1.
  final double fraction;

  @override
  bool operator ==(Object other) =>
      other is Partial && other.fraction == fraction;

  @override
  int get hashCode => Object.hash(runtimeType, fraction);

  @override
  String toString() => 'Partial(${_formatWhole(fraction * 100.0)}%)';
}

/// Every data-flow instruction carries a concrete `type_hint`.
///
/// No profiling is needed; AOT can compile the whole module without
/// linking the runtime.
final class FullyTyped extends TypingTier {
  const FullyTyped();

  @override
  bool operator ==(Object other) => other is FullyTyped;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'FullyTyped';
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
