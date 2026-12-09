/// Exact PKCS #1 v1.5 SHA-512 encoded messages.
///
/// The Dart lane of the Rust `rsa-pkcs1-v1-5-sha512` crate. RSA
/// signature verification first recovers one modulus-width byte
/// string; EMSA-PKCS1-v1_5 then proves that the entire string is
/// the canonical encoding of the expected digest. This library
/// owns only that second, byte-level job:
///
/// ```text
/// 00 01 ff ... ff 00 30 51 30 0d 06 09 60 86 48 01 65 03 04 02 03
///                     05 00 04 40 <64-byte digest>
/// ```
///
/// The padding contains at least eight `ff` bytes. The fixed
/// trailer determines every boundary, so validation never
/// searches for a convenient separator.
library;

import 'dart:typed_data';

/// SHA-512 produces exactly 64 octets.
const int sha512DigestLength = 64;

/// Canonical SHA-512 `DigestInfo` is a 19-octet DER prefix plus the digest.
const int sha512DigestInfoLength = 83;

/// RFC 8017 requires at least eight `ff` padding octets.
const int minimumPaddingLength = 8;

/// Two header octets, padding, one separator, and the complete `DigestInfo`.
const int minimumEncodedMessageLength =
    2 + minimumPaddingLength + 1 + sha512DigestInfoLength;

// Exact matching rejects BER alternatives, omitted NULL parameters,
// non-canonical lengths, and algorithm substitution at this policy boundary.
const List<int> _sha512DigestInfoPrefix = [
  0x30, 0x51, // DigestInfo SEQUENCE, 81 content octets
  0x30, 0x0d, // AlgorithmIdentifier SEQUENCE, 13 content octets
  0x06, 0x09, // OBJECT IDENTIFIER, 9 content octets
  0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, // id-sha512
  0x05, 0x00, // canonical present NULL parameters
  0x04, 0x40, // OCTET STRING, 64 digest octets
];

/// Stable failure categories that retain no caller-provided bytes or offsets.
sealed class Sha512EncodedMessageErrorKind {
  const Sha512EncodedMessageErrorKind();
}

/// The input cannot contain the RFC-mandated minimum padding and trailer.
final class EncodedMessageTooShort extends Sha512EncodedMessageErrorKind {
  const EncodedMessageTooShort();

  @override
  bool operator ==(Object other) => other is EncodedMessageTooShort;

  @override
  int get hashCode => 0;
}

/// The encoded message did not begin with `00 01`.
final class InvalidBlockHeader extends Sha512EncodedMessageErrorKind {
  const InvalidBlockHeader();

  @override
  bool operator ==(Object other) => other is InvalidBlockHeader;

  @override
  int get hashCode => 1;
}

/// At least one byte in the deterministic padding range was not `ff`.
final class InvalidPadding extends Sha512EncodedMessageErrorKind {
  const InvalidPadding();

  @override
  bool operator ==(Object other) => other is InvalidPadding;

  @override
  int get hashCode => 2;
}

/// The byte immediately before `DigestInfo` was not the zero separator.
final class InvalidSeparator extends Sha512EncodedMessageErrorKind {
  const InvalidSeparator();

  @override
  bool operator ==(Object other) => other is InvalidSeparator;

  @override
  int get hashCode => 3;
}

/// The canonical SHA-512 `DigestInfo` prefix did not match exactly.
final class InvalidDigestInfo extends Sha512EncodedMessageErrorKind {
  const InvalidDigestInfo();

  @override
  bool operator ==(Object other) => other is InvalidDigestInfo;

  @override
  int get hashCode => 4;
}

/// The encoded digest differed from the caller's complete expected digest.
final class DigestMismatch extends Sha512EncodedMessageErrorKind {
  const DigestMismatch();

  @override
  bool operator ==(Object other) => other is DigestMismatch;

  @override
  int get hashCode => 5;
}

/// A redacted encoded-message validation failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Sha512EncodedMessageError>`.
final class Sha512EncodedMessageError implements Exception {
  const Sha512EncodedMessageError(this.kind);

  final Sha512EncodedMessageErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha512EncodedMessageError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() =>
      'PKCS #1 v1.5 SHA-512 encoded-message error ${_kindName(kind)}';

  static String _kindName(Sha512EncodedMessageErrorKind kind) => switch (kind) {
        EncodedMessageTooShort() => 'EncodedMessageTooShort',
        InvalidBlockHeader() => 'InvalidBlockHeader',
        InvalidPadding() => 'InvalidPadding',
        InvalidSeparator() => 'InvalidSeparator',
        InvalidDigestInfo() => 'InvalidDigestInfo',
        DigestMismatch() => 'DigestMismatch',
      };
}

/// Opaque evidence that one complete encoded message matched one digest.
///
/// This fieldless value retains no input. It proves neither that
/// RSA produced the supplied bytes nor that any key, certificate,
/// path, or peer is trusted.
final class ValidatedSha512EncodedMessage {
  const ValidatedSha512EncodedMessage();

  @override
  bool operator ==(Object other) => other is ValidatedSha512EncodedMessage;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'ValidatedSha512EncodedMessage';
}

/// Validate one exact RFC 8017 EMSA-PKCS1-v1_5 SHA-512 encoded message.
///
/// [encodedMessage] must be the complete fixed-width output of a
/// separate RSA public operation. [expectedDigest] must be the
/// complete 64-byte digest computed over the intended signed
/// bytes (a wrong length is an [ArgumentError]: the reference's
/// `[u8; 64]` type guarantees it statically). This function
/// performs neither operation and cannot establish signature or
/// certificate trust by itself.
ValidatedSha512EncodedMessage validateSha512EncodedMessage(
    Uint8List encodedMessage, Uint8List expectedDigest) {
  if (expectedDigest.length != sha512DigestLength) {
    throw ArgumentError.value(expectedDigest, 'expectedDigest',
        'must hold exactly $sha512DigestLength bytes');
  }
  if (encodedMessage.length < minimumEncodedMessageLength) {
    throw const Sha512EncodedMessageError(EncodedMessageTooShort());
  }

  if (encodedMessage[0] != 0x00 || encodedMessage[1] != 0x01) {
    throw const Sha512EncodedMessageError(InvalidBlockHeader());
  }

  // The minimum-length guard proves both subtractions. Deriving the
  // separator from the fixed trailer rejects earlier embedded zero bytes.
  final digestInfoStart = encodedMessage.length - sha512DigestInfoLength;
  final separatorIndex = digestInfoStart - 1;

  for (var i = 2; i < separatorIndex; i++) {
    if (encodedMessage[i] != 0xff) {
      throw const Sha512EncodedMessageError(InvalidPadding());
    }
  }

  if (encodedMessage[separatorIndex] != 0x00) {
    throw const Sha512EncodedMessageError(InvalidSeparator());
  }

  final prefixEnd = digestInfoStart + _sha512DigestInfoPrefix.length;
  for (var i = digestInfoStart; i < prefixEnd; i++) {
    if (encodedMessage[i] != _sha512DigestInfoPrefix[i - digestInfoStart]) {
      throw const Sha512EncodedMessageError(InvalidDigestInfo());
    }
  }

  // Digests are public verification data. Still, reduce all mismatch bits
  // before returning so no mismatch position becomes part of this API.
  var digestDifference = 0;
  for (var i = 0; i < sha512DigestLength; i++) {
    digestDifference |= encodedMessage[prefixEnd + i] ^ expectedDigest[i];
  }
  if (digestDifference != 0) {
    throw const Sha512EncodedMessageError(DigestMismatch());
  }

  return const ValidatedSha512EncodedMessage();
}
