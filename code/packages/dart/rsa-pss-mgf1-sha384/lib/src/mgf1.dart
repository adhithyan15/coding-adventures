/// Bounded SHA-384 MGF1 for RSA-PSS verification.
///
/// The Dart lane of the Rust `rsa-pss-mgf1-sha384` crate.
/// RSA-PSS encoded-message verification uses MGF1 to expand the
/// 48-byte hash value `H` into a mask for the data block. RFC 8017
/// defines each block as `SHA-384(seed || I2OSP(counter, 4))`;
/// this library owns only that deterministic expansion, with a
/// caller-selected work ceiling and caller-owned output.
library;

import 'dart:typed_data';

import 'package:coding_adventures_sha384/sha384.dart';

/// SHA-384 produces exactly 48 octets.
const int sha384DigestLength = 48;

/// RFC 8017 encodes every MGF1 counter as four network-order octets.
const int mgf1CounterLength = 4;

const int _mgf1HashInputLength = sha384DigestLength + mgf1CounterLength;

/// RFC 8017 limits MGF1 output to `2^32 * hLen` octets.
const int maximumMgf1MaskLength = 206158430208;

/// Stable failures while constructing a caller-owned MGF1 work policy.
sealed class Mgf1Sha384LimitsErrorKind {
  const Mgf1Sha384LimitsErrorKind();
}

/// A zero ceiling admits no useful RSA-PSS mask operation.
final class ZeroMaximumMaskBytes extends Mgf1Sha384LimitsErrorKind {
  const ZeroMaximumMaskBytes();

  @override
  bool operator ==(Object other) => other is ZeroMaximumMaskBytes;

  @override
  int get hashCode => 0;
}

/// The ceiling exceeds the maximum representable by RFC 8017 MGF1.
final class MaximumMaskTooLong extends Mgf1Sha384LimitsErrorKind {
  const MaximumMaskTooLong();

  @override
  bool operator ==(Object other) => other is MaximumMaskTooLong;

  @override
  int get hashCode => 1;
}

/// A redacted MGF1 work-policy construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Mgf1Sha384LimitsError>`.
final class Mgf1Sha384LimitsError implements Exception {
  const Mgf1Sha384LimitsError(this.kind);

  final Mgf1Sha384LimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Mgf1Sha384LimitsError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'SHA-384 MGF1 limits error ${_kindName(kind)}';

  static String _kindName(Mgf1Sha384LimitsErrorKind kind) => switch (kind) {
        ZeroMaximumMaskBytes() => 'ZeroMaximumMaskBytes',
        MaximumMaskTooLong() => 'MaximumMaskTooLong',
      };
}

/// A validated caller-selected work ceiling for one mask operation.
final class Mgf1Sha384Limits {
  const Mgf1Sha384Limits._(this.maximumMaskBytes);

  /// Validate a nonzero ceiling that also fits the RFC 8017 MGF1 domain.
  ///
  /// Throws [ArgumentError] for a negative ceiling, which the
  /// reference's `usize` cannot represent.
  factory Mgf1Sha384Limits(int maximumMaskBytes) {
    if (maximumMaskBytes < 0) {
      throw ArgumentError.value(
          maximumMaskBytes, 'maximumMaskBytes', 'must not be negative');
    }
    if (maximumMaskBytes == 0) {
      throw const Mgf1Sha384LimitsError(ZeroMaximumMaskBytes());
    }
    if (maximumMaskBytes > maximumMgf1MaskLength) {
      throw const Mgf1Sha384LimitsError(MaximumMaskTooLong());
    }
    return Mgf1Sha384Limits._(maximumMaskBytes);
  }

  /// The maximum caller-authorized output length.
  final int maximumMaskBytes;

  @override
  bool operator ==(Object other) =>
      other is Mgf1Sha384Limits && other.maximumMaskBytes == maximumMaskBytes;

  @override
  int get hashCode => maximumMaskBytes.hashCode;

  @override
  String toString() =>
      'Mgf1Sha384Limits { maximum_mask_bytes: $maximumMaskBytes }';
}

/// Stable failures while expanding one SHA-384 MGF1 mask.
sealed class Mgf1Sha384ErrorKind {
  const Mgf1Sha384ErrorKind();
}

/// The caller-owned output exceeds the validated work ceiling.
final class MaskTooLongForPolicy extends Mgf1Sha384ErrorKind {
  const MaskTooLongForPolicy();

  @override
  bool operator ==(Object other) => other is MaskTooLongForPolicy;

  @override
  int get hashCode => 0;
}

/// A redacted SHA-384 MGF1 expansion failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Mgf1Sha384Error>`.
final class Mgf1Sha384Error implements Exception {
  const Mgf1Sha384Error(this.kind);

  final Mgf1Sha384ErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Mgf1Sha384Error && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (see
  /// [Mgf1Sha384LimitsError.toString] for the `Display`-over-`Debug`
  /// convention).
  @override
  String toString() => 'SHA-384 MGF1 error ${_kindName(kind)}';

  static String _kindName(Mgf1Sha384ErrorKind kind) => switch (kind) {
        MaskTooLongForPolicy() => 'MaskTooLongForPolicy',
      };
}

/// Expand one exact 48-byte RSA-PSS hash value into caller-owned
/// mask bytes.
///
/// The counter begins at zero and is encoded in four-byte network
/// order. Empty output is valid and performs no hashing. A policy
/// failure occurs before any output byte is changed. Throws
/// [ArgumentError] when [seed] is not exactly 48 bytes (the
/// reference's `[u8; 48]` type guarantees this statically). This
/// function performs no RSA arithmetic or signature verification.
void generateMgf1Sha384Mask(
    Uint8List seed, Uint8List output, Mgf1Sha384Limits limits) {
  if (seed.length != sha384DigestLength) {
    throw ArgumentError.value(
        seed, 'seed', 'must hold exactly $sha384DigestLength bytes');
  }
  if (output.length > limits.maximumMaskBytes) {
    throw const Mgf1Sha384Error(MaskTooLongForPolicy());
  }

  final hashInput = Uint8List(_mgf1HashInputLength);
  hashInput.setRange(0, sha384DigestLength, seed);

  var counter = 0;
  for (var start = 0; start < output.length; start += sha384DigestLength) {
    hashInput[sha384DigestLength] = (counter >> 24) & 0xFF;
    hashInput[sha384DigestLength + 1] = (counter >> 16) & 0xFF;
    hashInput[sha384DigestLength + 2] = (counter >> 8) & 0xFF;
    hashInput[sha384DigestLength + 3] = counter & 0xFF;
    final digest = sha384(hashInput);
    final end = (start + sha384DigestLength < output.length)
        ? start + sha384DigestLength
        : output.length;
    output.setRange(start, end, digest.sublist(0, end - start));
    counter++;
  }
}
