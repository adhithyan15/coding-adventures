/// Exact PKCS #1 v1.5 SHA-384 encoded messages.
///
/// The Dart lane of the Rust `rsa-pkcs1-v1-5-sha384` crate. RSA
/// signature verification first recovers one modulus-width byte
/// string; EMSA-PKCS1-v1_5 then proves that the entire string is
/// the canonical encoding of the expected digest. This library
/// owns only that second, byte-level job:
///
/// ```text
/// 00 01 ff ... ff 00 30 41 30 0d 06 09 60 86 48 01 65 03 04 02 02
///                     05 00 04 30 <48-byte digest>
/// ```
///
/// The padding contains at least eight `ff` bytes. The fixed
/// trailer determines every boundary, so validation never
/// searches for a convenient separator.
library;

import 'dart:typed_data';

/// SHA-384 produces exactly 48 octets.
const int sha384DigestLength = 48;

/// Canonical SHA-384 `DigestInfo` is a 19-octet DER prefix plus the digest.
const int sha384DigestInfoLength = 67;

/// RFC 8017 requires at least eight `ff` padding octets.
const int minimumPaddingLength = 8;

/// Two header octets, padding, one separator, and the complete `DigestInfo`.
const int minimumEncodedMessageLength =
    2 + minimumPaddingLength + 1 + sha384DigestInfoLength;

// Exact matching rejects BER alternatives, omitted NULL parameters,
// non-canonical lengths, and algorithm substitution at this policy boundary.
const List<int> _sha384DigestInfoPrefix = [
  0x30, 0x41, // DigestInfo SEQUENCE, 65 content octets
  0x30, 0x0d, // AlgorithmIdentifier SEQUENCE, 13 content octets
  0x06, 0x09, // OBJECT IDENTIFIER, 9 content octets
  0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02, // id-sha384
  0x05, 0x00, // canonical present NULL parameters
  0x04, 0x30, // OCTET STRING, 48 digest octets
];

/// Stable failure categories that retain no caller-provided bytes or offsets.
sealed class Sha384EncodedMessageErrorKind {
  const Sha384EncodedMessageErrorKind();
}

/// The input cannot contain the RFC-mandated minimum padding and trailer.
final class EncodedMessageTooShort extends Sha384EncodedMessageErrorKind {
  const EncodedMessageTooShort();

  @override
  bool operator ==(Object other) => other is EncodedMessageTooShort;

  @override
  int get hashCode => 0;
}

/// The encoded message did not begin with `00 01`.
final class InvalidBlockHeader extends Sha384EncodedMessageErrorKind {
  const InvalidBlockHeader();

  @override
  bool operator ==(Object other) => other is InvalidBlockHeader;

  @override
  int get hashCode => 1;
}

/// At least one byte in the deterministic padding range was not `ff`.
final class InvalidPadding extends Sha384EncodedMessageErrorKind {
  const InvalidPadding();

  @override
  bool operator ==(Object other) => other is InvalidPadding;

  @override
  int get hashCode => 2;
}

/// The byte immediately before `DigestInfo` was not the zero separator.
final class InvalidSeparator extends Sha384EncodedMessageErrorKind {
  const InvalidSeparator();

  @override
  bool operator ==(Object other) => other is InvalidSeparator;

  @override
  int get hashCode => 3;
}

/// The canonical SHA-384 `DigestInfo` prefix did not match exactly.
final class InvalidDigestInfo extends Sha384EncodedMessageErrorKind {
  const InvalidDigestInfo();

  @override
  bool operator ==(Object other) => other is InvalidDigestInfo;

  @override
  int get hashCode => 4;
}

/// The encoded digest differed from the caller's complete expected digest.
final class DigestMismatch extends Sha384EncodedMessageErrorKind {
  const DigestMismatch();

  @override
  bool operator ==(Object other) => other is DigestMismatch;

  @override
  int get hashCode => 5;
}

/// A redacted encoded-message validation failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Sha384EncodedMessageError>`.
final class Sha384EncodedMessageError implements Exception {
  const Sha384EncodedMessageError(this.kind);

  final Sha384EncodedMessageErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Sha384EncodedMessageError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() =>
      'PKCS #1 v1.5 SHA-384 encoded-message error ${_kindName(kind)}';

  static String _kindName(Sha384EncodedMessageErrorKind kind) => switch (kind) {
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
final class ValidatedSha384EncodedMessage {
  const ValidatedSha384EncodedMessage();

  @override
  bool operator ==(Object other) => other is ValidatedSha384EncodedMessage;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'ValidatedSha384EncodedMessage';
}

/// Validate one exact RFC 8017 EMSA-PKCS1-v1_5 SHA-384 encoded message.
///
/// [encodedMessage] must be the complete fixed-width output of a
/// separate RSA public operation. [expectedDigest] must be the
/// complete 48-byte digest computed over the intended signed
/// bytes (a wrong length is an [ArgumentError]: the reference's
/// `[u8; 48]` type guarantees it statically). This function
/// performs neither operation and cannot establish signature or
/// certificate trust by itself.
ValidatedSha384EncodedMessage validateSha384EncodedMessage(
    Uint8List encodedMessage, Uint8List expectedDigest) {
  if (expectedDigest.length != sha384DigestLength) {
    throw ArgumentError.value(expectedDigest, 'expectedDigest',
        'must hold exactly $sha384DigestLength bytes');
  }
  if (encodedMessage.length < minimumEncodedMessageLength) {
    throw const Sha384EncodedMessageError(EncodedMessageTooShort());
  }

  if (encodedMessage[0] != 0x00 || encodedMessage[1] != 0x01) {
    throw const Sha384EncodedMessageError(InvalidBlockHeader());
  }

  // The minimum-length guard proves both subtractions. Deriving the
  // separator from the fixed trailer rejects earlier embedded zero bytes.
  final digestInfoStart = encodedMessage.length - sha384DigestInfoLength;
  final separatorIndex = digestInfoStart - 1;

  for (var i = 2; i < separatorIndex; i++) {
    if (encodedMessage[i] != 0xff) {
      throw const Sha384EncodedMessageError(InvalidPadding());
    }
  }

  if (encodedMessage[separatorIndex] != 0x00) {
    throw const Sha384EncodedMessageError(InvalidSeparator());
  }

  final prefixEnd = digestInfoStart + _sha384DigestInfoPrefix.length;
  for (var i = digestInfoStart; i < prefixEnd; i++) {
    if (encodedMessage[i] != _sha384DigestInfoPrefix[i - digestInfoStart]) {
      throw const Sha384EncodedMessageError(InvalidDigestInfo());
    }
  }

  // Digests are public verification data. Still, reduce all mismatch bits
  // before returning so no mismatch position becomes part of this API.
  var digestDifference = 0;
  for (var i = 0; i < sha384DigestLength; i++) {
    digestDifference |= encodedMessage[prefixEnd + i] ^ expectedDigest[i];
  }
  if (digestDifference != 0) {
    throw const Sha384EncodedMessageError(DigestMismatch());
  }

  return const ValidatedSha384EncodedMessage();
}
