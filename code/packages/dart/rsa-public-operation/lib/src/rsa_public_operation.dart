// SPDX-License-Identifier: Apache-2.0
//
// Bounded RSA public operation.
//
// RFC 8017 signature verification first applies RSAVP1 to a
// signature representative and then interprets the recovered
// modulus-width octets with a scheme such as EMSA-PKCS1-v1_5.
// This library owns only the first job.
//
// Every operand is public verification data. This
// implementation therefore does not claim constant-time
// behavior and must never be used for private RSA
// exponentiation, signing, or decryption.

import 'dart:typed_data';

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';

/// Stable invalid-limit categories that retain no caller-provided values.
enum RsaPublicOperationLimitsErrorKind {
  zeroMaximumModulusBytes;

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug => switch (this) {
        RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes =>
          'ZeroMaximumModulusBytes',
      };
}

/// A redacted operational-limit construction error.
final class RsaPublicOperationLimitsError implements Exception {
  const RsaPublicOperationLimitsError(this.kind);

  final RsaPublicOperationLimitsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPublicOperationLimitsError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA public-operation limits error ${kind._debug}';
}

/// One validated allocation ceiling for RSA public arithmetic.
final class RsaPublicOperationLimits {
  const RsaPublicOperationLimits._(this._maximumModulusBytes);

  /// Validate a nonzero allocation ceiling. Zero and negative
  /// ceilings are unrepresentable as the reference nonzero
  /// `usize`, so they share the single channel.
  factory RsaPublicOperationLimits(int maximumModulusBytes) {
    if (maximumModulusBytes <= 0) {
      throw const RsaPublicOperationLimitsError(
        RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
      );
    }
    return RsaPublicOperationLimits._(maximumModulusBytes);
  }

  final int _maximumModulusBytes;

  int get maximumModulusBytes => _maximumModulusBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPublicOperationLimits &&
      other._maximumModulusBytes == _maximumModulusBytes;

  @override
  int get hashCode => _maximumModulusBytes;

  @override
  String toString() =>
      'RsaPublicOperationLimits { maximum_modulus_bytes: $_maximumModulusBytes }';
}

/// Stable operation-failure categories that retain no verification bytes.
enum RsaPublicOperationErrorKind {
  modulusTooLong,
  signatureLengthMismatch,
  signatureRepresentativeOutOfRange;

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug => switch (this) {
        RsaPublicOperationErrorKind.modulusTooLong => 'ModulusTooLong',
        RsaPublicOperationErrorKind.signatureLengthMismatch =>
          'SignatureLengthMismatch',
        RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange =>
          'SignatureRepresentativeOutOfRange',
      };
}

/// A redacted RSA public-operation failure.
final class RsaPublicOperationError implements Exception {
  const RsaPublicOperationError(this.kind);

  final RsaPublicOperationErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPublicOperationError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA public-operation error ${kind._debug}';
}

/// Recover one exact modulus-width encoded message with RFC 8017 RSAVP1.
///
/// The key is accepted only after `x509-rsa-public-key` has
/// validated its structure and caller-owned strength policy.
/// The signature must be exactly `k` octets for a `k`-octet
/// modulus, and its integer representative must be less than
/// the modulus. Passing this arithmetic boundary alone does
/// not prove that the returned bytes contain any accepted
/// signature encoding or digest.
Uint8List recoverEncodedMessage(
  ValidatedRsaPublicKey publicKey,
  Uint8List signature,
  RsaPublicOperationLimits limits,
) {
  final modulusBytes = publicKey.modulus;
  if (modulusBytes.length > limits.maximumModulusBytes) {
    throw const RsaPublicOperationError(
      RsaPublicOperationErrorKind.modulusTooLong,
    );
  }
  if (signature.length != modulusBytes.length) {
    throw const RsaPublicOperationError(
      RsaPublicOperationErrorKind.signatureLengthMismatch,
    );
  }

  final modulus = _unsignedFromBeBytes(modulusBytes);
  final signatureRepresentative = _unsignedFromBeBytes(signature);
  if (signatureRepresentative >= modulus) {
    throw const RsaPublicOperationError(
      RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
    );
  }

  final recovered = _modularPower(
    signatureRepresentative,
    publicKey.publicExponent,
    modulus,
  );
  return _unsignedToFixedBeBytes(recovered, modulusBytes.length);
}

/// Convert public big-endian octets without asking the generic
/// integer package to acquire a cryptography-specific byte
/// API. Each step is the paper recurrence
/// `value = value * 256 + octet`, so allocations grow only
/// with the input that already passed the caller's byte
/// ceiling.
BigInteger _unsignedFromBeBytes(Uint8List bytes) {
  final radix = BigInteger.fromInt(256);
  var value = BigInteger.zero();
  for (final octet in bytes) {
    value = value.mul(radix).add(BigInteger.fromInt(octet));
  }
  return value;
}

/// Square-and-multiply with reduction after every public
/// multiplication.
///
/// The exponent is a validated public `u64`, so the loop has
/// at most 64 iterations. Reducing the base once and each
/// product immediately keeps the multiplication inputs below
/// the public modulus and intermediates near twice its
/// caller-bounded width.
BigInteger _modularPower(
  BigInteger base,
  BigInt exponent,
  BigInteger modulus,
) {
  var result = BigInteger.one();
  var factor = base.rem(modulus);

  while (exponent != BigInt.zero) {
    if ((exponent & BigInt.one) == BigInt.one) {
      result = result.mul(factor).rem(modulus);
    }
    exponent >>= 1;
    if (exponent != BigInt.zero) {
      factor = factor.mul(factor).rem(modulus);
    }
  }
  return result;
}

/// Restore the minimal nonnegative integer representation to
/// the exact RSA modulus width. `BigInteger` already owns a
/// reviewed radix formatter; walking its lowercase
/// hexadecimal digits from least significant to most
/// significant avoids a second arbitrary-precision division
/// implementation here.
Uint8List _unsignedToFixedBeBytes(BigInteger value, int width) {
  final hexadecimal = value.toStringRadix(16);
  assert(hexadecimal.length <= width * 2);

  final output = Uint8List(width);
  for (var digitIndex = 0; digitIndex < hexadecimal.length; digitIndex++) {
    final digit = hexadecimal[hexadecimal.length - 1 - digitIndex];
    // The reviewed formatter emits lowercase hexadecimal, so
    // parsing cannot fail; `int.parse` keeps the mapping
    // branch-free.
    final nibble = int.parse(digit, radix: 16);
    final outputIndex = width - 1 - digitIndex ~/ 2;
    output[outputIndex] |= nibble << ((digitIndex % 2) * 4);
  }
  return output;
}
