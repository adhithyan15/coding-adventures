/// Wall-clock — injectable time for deterministic spreadsheet recalc.
///
/// The Dart lane of the Rust `wall-clock` crate. Every datetime
/// function that needs "now" receives a [Clock] instead of
/// touching the system clock directly: tests inject a
/// [FixedClock] at a known instant, production wires a
/// [SystemClock] at the binary boundary.
library;

/// A point in time expressed as seconds since the Unix epoch
/// (1970-01-01T00:00:00Z).
///
/// Stored as `double` because that is the smallest representation
/// that round-trips through Excel's date serial, R's POSIXct, and
/// most JSON date encodings. There is no leap-second
/// representation; POSIX time is followed.
final class Instant implements Comparable<Instant> {
  /// Construct from raw seconds.
  const Instant.fromSecs(this.secondsSinceEpoch);

  /// The Unix epoch itself.
  static const Instant epoch = Instant.fromSecs(0.0);

  /// Construct from whole microseconds since the epoch.
  ///
  /// Negative inputs (a pre-epoch system clock: a real hardware
  /// fault, not a logic error) map to [epoch], mirroring the
  /// reference's `unwrap_or_default`. This factory is the testable
  /// seam for that rule: [SystemClock.now] delegates to it.
  factory Instant.fromMicros(int microsecondsSinceEpoch) =>
      microsecondsSinceEpoch < 0
          ? Instant.epoch
          : Instant.fromSecs(microsecondsSinceEpoch / 1000000.0);

  /// Seconds since 1970-01-01T00:00:00Z. Negative for dates before
  /// the Unix epoch.
  final double secondsSinceEpoch;

  /// Add a number of seconds. Returns a new [Instant].
  Instant addSecs(double secs) => Instant.fromSecs(secondsSinceEpoch + secs);

  /// Difference in seconds between two instants (`this - other`).
  double durationSince(Instant other) =>
      secondsSinceEpoch - other.secondsSinceEpoch;

  /// Total ordering by seconds. Equal values — including `-0.0`
  /// versus `+0.0` — compare `Equal`, exactly like the reference's
  /// `partial_cmp`. The reference returns `None` for NaN; Dart's
  /// [Comparable] requires a total order, so NaN sorts after every
  /// other value (Dart's [double.compareTo] semantics) — a
  /// documented platform adaptation.
  @override
  int compareTo(Instant other) {
    // `==` first: IEEE equality treats the signed zeros as equal
    // (Rust `partial_cmp` agrees), while Dart's `compareTo`
    // orders `-0.0` below `+0.0`.
    if (secondsSinceEpoch == other.secondsSinceEpoch) {
      return 0;
    }
    return secondsSinceEpoch.compareTo(other.secondsSinceEpoch);
  }

  @override
  bool operator ==(Object other) =>
      other is Instant && other.secondsSinceEpoch == secondsSinceEpoch;

  @override
  int get hashCode => secondsSinceEpoch.hashCode;

  /// The reference's `Debug` rendering. Floats agree with Rust's
  /// `{:?}` on ordinary values; extreme exponents and non-finite
  /// spellings are a documented boundary (`1e+300` vs `1e300`,
  /// `Infinity` vs `inf`).
  @override
  String toString() => 'Instant { seconds_since_epoch: $secondsSinceEpoch }';
}

/// A source of "now" that every datetime/spreadsheet function
/// calls into instead of touching the system clock directly.
abstract interface class Clock {
  /// Return the current instant according to this clock.
  Instant now();
}

/// A clock pinned at a single instant. Use in tests for
/// reproducible recalc results.
final class FixedClock implements Clock {
  /// Create a clock that always returns the given instant.
  const FixedClock(this._instant);

  /// Convenience: pin at the Unix epoch.
  const FixedClock.epoch() : _instant = Instant.epoch;

  final Instant _instant;

  @override
  Instant now() => _instant;
}

/// A clock that ticks forward by a fixed step on every [now] call.
/// Useful for tests that verify ordering or differential behavior
/// under time progression without depending on real wall-clock time.
final class AdvancingClock implements Clock {
  /// Create a clock starting at [start] and advancing [step]
  /// seconds per call. Negative steps are permitted (clock runs
  /// backward).
  AdvancingClock(Instant start, this.step) : _state = start.secondsSinceEpoch;

  double _state;

  /// The per-call step in seconds.
  final double step;

  @override
  Instant now() {
    final current = _state;
    _state = current + step;
    return Instant.fromSecs(current);
  }
}

/// A clock that reads the host system's real wall-clock time.
///
/// This is the only impure member of the library (see
/// `required_capabilities.json`).
final class SystemClock implements Clock {
  /// Construct a [SystemClock]. Reads the host clock on every call.
  const SystemClock();

  @override
  Instant now() => Instant.fromMicros(DateTime.now().microsecondsSinceEpoch);
}
