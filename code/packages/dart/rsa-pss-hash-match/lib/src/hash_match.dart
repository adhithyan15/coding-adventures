/// Bounded RSA-PSS hash-field matching.
///
/// The Dart lane of the Rust `rsa-pss-hash-match` crate. RFC 8017
/// EMSA-PSS verification compares the hash of canonical `M'` with
/// the encoded message's `H` field; this library performs only
/// that exact public-byte match under a caller-selected digest
/// length and work ceiling.
library;

import 'dart:typed_data';

/// Stable invalid-policy categories that retain no caller-supplied values.
sealed class RsaPssHashMatchPolicyErrorKind {
  const RsaPssHashMatchPolicyErrorKind();
}

/// A selected hash must produce at least one octet.
final class ZeroHashLength extends RsaPssHashMatchPolicyErrorKind {
  const ZeroHashLength();

  @override
  bool operator ==(Object other) => other is ZeroHashLength;

  @override
  int get hashCode => 0;
}

/// A zero ceiling admits no hash comparison.
final class ZeroMaximumHashBytes extends RsaPssHashMatchPolicyErrorKind {
  const ZeroMaximumHashBytes();

  @override
  bool operator ==(Object other) => other is ZeroMaximumHashBytes;

  @override
  int get hashCode => 1;
}

/// The selected hash length exceeds the caller-owned ceiling.
final class HashLengthExceedsMaximum extends RsaPssHashMatchPolicyErrorKind {
  const HashLengthExceedsMaximum();

  @override
  bool operator ==(Object other) => other is HashLengthExceedsMaximum;

  @override
  int get hashCode => 2;
}

/// A redacted hash-match policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssHashMatchPolicyError>`.
final class RsaPssHashMatchPolicyError implements Exception {
  const RsaPssHashMatchPolicyError(this.kind);

  final RsaPssHashMatchPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssHashMatchPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'RSA-PSS hash-match policy error ${_kindName(kind)}';

  static String _kindName(RsaPssHashMatchPolicyErrorKind kind) =>
      switch (kind) {
        ZeroHashLength() => 'ZeroHashLength',
        ZeroMaximumHashBytes() => 'ZeroMaximumHashBytes',
        HashLengthExceedsMaximum() => 'HashLengthExceedsMaximum',
      };
}

/// Validated public sizing policy for one selected RSA-PSS hash profile.
final class RsaPssHashMatchPolicy {
  const RsaPssHashMatchPolicy._(this.hashLength, this.maximumHashBytes);

  /// Validate a selected digest length and public comparison ceiling.
  ///
  /// Throws [ArgumentError] for negative inputs, which the
  /// reference's `usize` cannot represent.
  factory RsaPssHashMatchPolicy(int hashLength, int maximumHashBytes) {
    if (hashLength < 0 || maximumHashBytes < 0) {
      throw ArgumentError('policy lengths must not be negative');
    }
    if (hashLength == 0) {
      throw const RsaPssHashMatchPolicyError(ZeroHashLength());
    }
    if (maximumHashBytes == 0) {
      throw const RsaPssHashMatchPolicyError(ZeroMaximumHashBytes());
    }
    if (hashLength > maximumHashBytes) {
      throw const RsaPssHashMatchPolicyError(HashLengthExceedsMaximum());
    }
    return RsaPssHashMatchPolicy._(hashLength, maximumHashBytes);
  }

  /// The selected digest length.
  final int hashLength;

  /// The caller-owned comparison ceiling.
  final int maximumHashBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssHashMatchPolicy &&
      other.hashLength == hashLength &&
      other.maximumHashBytes == maximumHashBytes;

  @override
  int get hashCode => Object.hash(hashLength, maximumHashBytes);

  @override
  String toString() => 'RsaPssHashMatchPolicy { hash_length: $hashLength, '
      'maximum_hash_bytes: $maximumHashBytes }';
}

/// Stable hash-match failures that retain no caller bytes or lengths.
sealed class RsaPssHashMatchErrorKind {
  const RsaPssHashMatchErrorKind();
}

/// The recomputed `H'` length differs from the selected hash profile.
final class ComputedHashLengthMismatch extends RsaPssHashMatchErrorKind {
  const ComputedHashLengthMismatch();

  @override
  bool operator ==(Object other) => other is ComputedHashLengthMismatch;

  @override
  int get hashCode => 0;
}

/// The encoded message's `H` length differs from the selected profile.
final class EncodedHashLengthMismatch extends RsaPssHashMatchErrorKind {
  const EncodedHashLengthMismatch();

  @override
  bool operator ==(Object other) => other is EncodedHashLengthMismatch;

  @override
  int get hashCode => 1;
}

/// The complete selected-length `H'` and `H` values differ.
final class HashMismatch extends RsaPssHashMatchErrorKind {
  const HashMismatch();

  @override
  bool operator ==(Object other) => other is HashMismatch;

  @override
  int get hashCode => 2;
}

/// A redacted RSA-PSS hash-match failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssHashMatchError>`.
final class RsaPssHashMatchError implements Exception {
  const RsaPssHashMatchError(this.kind);

  final RsaPssHashMatchErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssHashMatchError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [RsaPssHashMatchPolicyError.toString] for the
  /// `Display`-over-`Debug` convention).
  @override
  String toString() => 'RSA-PSS hash-match error ${_kindName(kind)}';

  static String _kindName(RsaPssHashMatchErrorKind kind) => switch (kind) {
        ComputedHashLengthMismatch() => 'ComputedHashLengthMismatch',
        EncodedHashLengthMismatch() => 'EncodedHashLengthMismatch',
        HashMismatch() => 'HashMismatch',
      };
}

/// Borrowed evidence that one complete recomputed `H'` equals encoded `H`.
///
/// The two views borrow the validated inputs (never copied), like
/// the reference's borrows. It proves no RSA signature,
/// certificate, or trust verdict.
final class ValidatedRsaPssHashMatch {
  const ValidatedRsaPssHashMatch._({
    required this.computedHash,
    required this.encodedHash,
  });

  /// The complete recomputed `H'` bytes.
  final Uint8List computedHash;

  /// The complete encoded `H` bytes.
  final Uint8List encodedHash;

  /// The selected digest length proven equal on both sides.
  int get hashLength => computedHash.length;

  /// Redacted, exactly like the reference's `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssHashMatch';
}

/// Match one exact recomputed `H'` against one exact encoded `H` field.
///
/// Lengths are validated before comparison. The comparison consumes
/// every selected byte and does not report a mismatch position.
/// This API makes no constant-time guarantee; RSA-PSS verification
/// values are public.
ValidatedRsaPssHashMatch validateRsaPssHashMatch(Uint8List computedHash,
    Uint8List encodedHash, RsaPssHashMatchPolicy policy) {
  if (computedHash.length != policy.hashLength) {
    throw const RsaPssHashMatchError(ComputedHashLengthMismatch());
  }
  if (encodedHash.length != policy.hashLength) {
    throw const RsaPssHashMatchError(EncodedHashLengthMismatch());
  }

  var difference = 0;
  for (var i = 0; i < policy.hashLength; i++) {
    difference |= computedHash[i] ^ encodedHash[i];
  }
  if (difference != 0) {
    throw const RsaPssHashMatchError(HashMismatch());
  }

  return ValidatedRsaPssHashMatch._(
    computedHash: computedHash,
    encodedHash: encodedHash,
  );
}
