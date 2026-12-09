/// Cumulative encoded-input policy for a future HTTP/1 chunked decoder.
///
/// The Dart lane of the Rust `http1-chunked-wire-budget` crate.
/// A decoded-body ceiling does not bound chunk-size lines,
/// delimiters, the terminal chunk, or trailer framing. This
/// library tracks the complete chunked transfer-coding's wire
/// length without seeing bytes, allocating buffers, or
/// performing transport effects.
library;

/// Caller-owned wire-byte ceiling for one complete chunked transfer-coding.
///
/// Zero is meaningful, so construction cannot fail within the
/// `usize` domain — and no integer value is overloaded to mean
/// "unlimited". Negative ceilings are outside that domain and
/// throw [ArgumentError].
final class Http1ChunkedWireLimit {
  const Http1ChunkedWireLimit._(this.maximumWireBytes);

  /// Retain the exact encoded-input ceiling.
  factory Http1ChunkedWireLimit(int maximumWireBytes) {
    if (maximumWireBytes < 0) {
      throw ArgumentError.value(
          maximumWireBytes, 'maximumWireBytes', 'must not be negative');
    }
    return Http1ChunkedWireLimit._(maximumWireBytes);
  }

  final int maximumWireBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkedWireLimit &&
      other.maximumWireBytes == maximumWireBytes;

  @override
  int get hashCode => maximumWireBytes.hashCode;

  @override
  String toString() =>
      'Http1ChunkedWireLimit { maximum_wire_bytes: $maximumWireBytes }';
}

/// Consumed-and-replaced cumulative state for one chunked transfer-coding.
///
/// The reference type implements neither `Clone` nor `Copy`:
/// advancing consumes the prior value and prevents accidental
/// direct branching. Dart cannot express move semantics, so this
/// class is immutable and [advance] returns the replacement —
/// callers must use the returned budget. It is not anti-replay or
/// stream-binding evidence: later composition must own exactly
/// one budget and account every consumed wire octet exactly once.
final class Http1ChunkedWireBudget {
  const Http1ChunkedWireBudget._({
    required this.limit,
    required this.accountedWireBytes,
  });

  /// Start an empty cumulative budget under the supplied exact limit.
  factory Http1ChunkedWireBudget(Http1ChunkedWireLimit limit) =>
      Http1ChunkedWireBudget._(limit: limit, accountedWireBytes: 0);

  final Http1ChunkedWireLimit limit;
  final int accountedWireBytes;

  int get remainingWireBytes => limit.maximumWireBytes - accountedWireBytes;

  /// Account for a strictly positive number of newly consumed wire bytes.
  ///
  /// A later decoder must cap each read or slice by
  /// [remainingWireBytes] before obtaining or allocating peer
  /// input, then call this method once for every consumed octet.
  /// Post-hoc accounting cannot undo an over-read. Throws
  /// [ArgumentError] for a negative [consumedWireBytes], which the
  /// reference's `usize` cannot represent.
  Http1ChunkedWireBudget advance(int consumedWireBytes) {
    if (consumedWireBytes < 0) {
      throw ArgumentError.value(
          consumedWireBytes, 'consumedWireBytes', 'must not be negative');
    }
    if (consumedWireBytes == 0) {
      throw const ZeroLengthAdvance();
    }

    // NOTE: the reference's `checked_add` overflow arm is
    // intentionally not mirrored. The arm fires only when
    // accounted + consumed exceeds 2^64 - 1, but the accounted
    // total never exceeds the caller limit (every advance
    // enforces it) and both the limit and the consumed count are
    // Dart `int`s, so their sum is at most 2 * (2^63 - 1) =
    // 2^64 - 2 < 2^64 - 1: provably unreachable in any executable
    // run (the lane-59/60 dead-arm precedent: remove
    // provably-dead checks with proof comments rather than
    // carrying untestable branches). The subtraction form below
    // therefore matches the reference exactly: with the overflow
    // arm dead, `next > limit` is `consumed > limit - accounted`
    // over non-negative values, and the addition cannot wrap.
    if (consumedWireBytes > limit.maximumWireBytes - accountedWireBytes) {
      throw const WireBudgetExceeded();
    }
    final nextWireBytes = accountedWireBytes + consumedWireBytes;

    return Http1ChunkedWireBudget._(
      limit: limit,
      accountedWireBytes: nextWireBytes,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkedWireBudget &&
      other.limit == limit &&
      other.accountedWireBytes == accountedWireBytes;

  @override
  int get hashCode => Object.hash(limit, accountedWireBytes);

  @override
  String toString() => 'Http1ChunkedWireBudget { limit: $limit, '
      'accounted_wire_bytes: $accountedWireBytes }';
}

/// Stable payload-free transition failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ChunkedWireBudgetError>`.
sealed class Http1ChunkedWireBudgetError implements Exception {
  const Http1ChunkedWireBudgetError();
}

final class ZeroLengthAdvance extends Http1ChunkedWireBudgetError {
  const ZeroLengthAdvance();

  @override
  bool operator ==(Object other) => other is ZeroLengthAdvance;

  @override
  int get hashCode => 0;

  @override
  String toString() =>
      'HTTP chunked wire accounting requires a positive length';
}

final class WireLengthOverflow extends Http1ChunkedWireBudgetError {
  const WireLengthOverflow();

  @override
  bool operator ==(Object other) => other is WireLengthOverflow;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP chunked wire length overflows the platform size';
}

final class WireBudgetExceeded extends Http1ChunkedWireBudgetError {
  const WireBudgetExceeded();

  @override
  bool operator ==(Object other) => other is WireBudgetExceeded;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP chunked transfer exceeds its wire-byte limit';
}
