/// Bounded TLS 1.3 record sequence and per-record nonce derivation.
///
/// The Dart lane of the Rust `tls13-record-nonce` crate. RFC 8446
/// gives every traffic key and direction its own 64-bit record
/// sequence. The first record uses zero. For every record, TLS
/// encodes that sequence in network byte order, pads it on the
/// left to the AEAD nonce length, and XORs it with the traffic
/// key's static IV.
///
/// This library owns only that small state transition. It
/// deliberately does not store the static IV, select an AEAD,
/// encrypt, decrypt, or reset a sequence after a key update. A
/// caller creates separate [RecordNonceSequence] values for
/// reading and writing and creates fresh state whenever the
/// traffic key changes.
library;

import 'dart:typed_data';

/// RFC 8446 requires the TLS per-record nonce to be at least eight bytes.
const minIvLength = 8;

/// This package's explicit work bound for a caller-selected static IV.
///
/// The bound is a resource policy, not permission for an AEAD to
/// accept every length through 255. Cipher-suite policy must
/// choose the exact permitted length for the negotiated AEAD.
const maxIvLength = 255;

/// Stable, redacted failures for policy construction and nonce reservation.
///
/// Variants intentionally retain no IV bytes, nonce bytes,
/// sequence values, configured limits, or caller-provided
/// lengths. Thrown (rather than returned) following the lane
/// convention for the reference's `Result<_, Error>`.
sealed class NonceError implements Exception {
  const NonceError();
}

/// The configured IV length is outside [minIvLength] through
/// [maxIvLength].
final class InvalidIvLength extends NonceError {
  const InvalidIvLength();

  @override
  bool operator ==(Object other) => other is InvalidIvLength;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid TLS record IV length';
}

/// A zero-record policy was requested.
final class InvalidRecordLimit extends NonceError {
  const InvalidRecordLimit();

  @override
  bool operator ==(Object other) => other is InvalidRecordLimit;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'invalid TLS record limit';
}

/// The borrowed static IV does not match the policy's exact length.
final class StaticIvLengthMismatch extends NonceError {
  const StaticIvLengthMismatch();

  @override
  bool operator ==(Object other) => other is StaticIvLengthMismatch;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'TLS static IV length mismatch';
}

/// The caller-owned output does not match the policy's exact length.
final class OutputLengthMismatch extends NonceError {
  const OutputLengthMismatch();

  @override
  bool operator ==(Object other) => other is OutputLengthMismatch;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'TLS nonce output length mismatch';
}

/// The configured per-key record ceiling has been reached.
final class SequenceExhausted extends NonceError {
  const SequenceExhausted();

  @override
  bool operator ==(Object other) => other is SequenceExhausted;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'TLS record sequence exhausted';
}

/// Caller-selected bounds for one traffic key in one direction.
///
/// `recordLimit` is a count, not a final sequence number. A limit
/// of one permits only sequence zero.
final class NoncePolicy {
  const NoncePolicy._(this.ivLength, this.recordLimit);

  /// Validate an exact IV length and a nonzero per-key record ceiling.
  ///
  /// Throws [InvalidIvLength] when the length is outside
  /// `8..255` (negatives are unrepresentable as the reference
  /// `usize` and rejected here the same way) and
  /// [InvalidRecordLimit] for a zero record ceiling. The
  /// reference accepts record ceilings through `u64::MAX`;
  /// ceilings above Dart's `int` ceiling are unrepresentable
  /// here, and every behavior below that ceiling matches
  /// exactly.
  factory NoncePolicy(int ivLength, int recordLimit) {
    if (ivLength < minIvLength || ivLength > maxIvLength) {
      throw const InvalidIvLength();
    }
    if (recordLimit <= 0) {
      throw const InvalidRecordLimit();
    }
    return NoncePolicy._(ivLength, recordLimit);
  }

  /// The exact static-IV and output length selected by the caller.
  final int ivLength;

  /// The maximum number of records permitted under the traffic key.
  final int recordLimit;

  @override
  bool operator ==(Object other) =>
      other is NoncePolicy &&
      other.ivLength == ivLength &&
      other.recordLimit == recordLimit;

  @override
  int get hashCode => Object.hash(ivLength, recordLimit);

  @override
  String toString() =>
      'NoncePolicy { iv_length: $ivLength, record_limit: $recordLimit }';
}

/// Evidence that one sequence value was consumed for a per-record nonce.
final class ReservedNonce {
  const ReservedNonce._(this.sequenceNumber);

  /// Return the consumed record sequence number.
  final int sequenceNumber;

  @override
  bool operator ==(Object other) =>
      other is ReservedNonce && other.sequenceNumber == sequenceNumber;

  @override
  int get hashCode => sequenceNumber.hashCode;

  @override
  String toString() => 'ReservedNonce { sequence_number: $sequenceNumber }';
}

/// Monotonic nonce state for one TLS 1.3 traffic key and direction.
///
/// This class is mutable: [reserveNextNonce] consumes the next
/// sequence in place, like the reference's `&mut self`. There is
/// intentionally no reset operation; a TLS key update requires a
/// fresh value with a fresh static IV.
final class RecordNonceSequence {
  /// Create fresh state whose first successful reservation uses sequence 0.
  RecordNonceSequence(this.policy) : _nextSequence = 0;

  /// Return the immutable policy bound to this state.
  final NoncePolicy policy;

  var _nextSequence = 0;

  /// Return how many sequence values have been consumed.
  int get recordsUsed => _nextSequence;

  /// Return how many reservations remain before the caller must
  /// rekey or terminate the connection.
  int get remainingRecords => policy.recordLimit - _nextSequence;

  /// Reserve the next sequence and derive its nonce into caller-owned output.
  ///
  /// Validation is deliberately ordered before the exhaustion
  /// shortcut and before any mutation. On every error, both
  /// `output` and this state are unchanged. On success, the
  /// sequence is consumed before control returns to the caller,
  /// so a later AEAD failure cannot accidentally reuse it.
  ReservedNonce reserveNextNonce(Uint8List staticIv, Uint8List output) {
    final ivLength = policy.ivLength;
    if (staticIv.length != ivLength) {
      throw const StaticIvLengthMismatch();
    }
    if (output.length != ivLength) {
      throw const OutputLengthMismatch();
    }

    final sequenceNumber = _nextSequence;
    if (sequenceNumber >= policy.recordLimit) {
      throw const SequenceExhausted();
    }
    // NOTE: no checked-addition overflow arm. The reference's
    // `checked_add(1)` cannot fail there either: `sequence_number
    // < record_limit <= u64::MAX` proves the sum fits. Here the
    // limit is a Dart `int`, so `sequence_number + 1` stays
    // within range by the same argument (the lane-59/60 dead-arm
    // precedent).
    final nextSequence = sequenceNumber + 1;

    _writeNonce(staticIv, sequenceNumber, output);
    _nextSequence = nextSequence;

    return ReservedNonce._(sequenceNumber);
  }

  /// Redacted rendering, byte-exact with the reference's
  /// derived `Debug` impl.
  @override
  String toString() =>
      'RecordNonceSequence { policy: $policy, next_sequence: $_nextSequence }';
}

/// Apply RFC 8446's padded-network-order XOR after public preflight succeeds.
void _writeNonce(Uint8List staticIv, int sequenceNumber, Uint8List output) {
  output.setRange(0, output.length, staticIv);

  final sequenceOffset = output.length - 8;
  for (var index = 0; index < 8; index++) {
    final octet = (sequenceNumber >> (8 * (7 - index))) & 0xff;
    output[sequenceOffset + index] ^= octet;
  }
}
