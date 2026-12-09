/// Exact borrowed TLS 1.3 `CertificateVerify` message-body framing.
///
/// The Dart lane of the Rust `tls13-certificate-verify-message`
/// crate: only the two-byte signature-scheme field and the
/// following two-byte-length-prefixed signature vector from RFC
/// 8446 section 4.4.3. No policy, no signed-content
/// construction, no signature verification.
library;

import 'dart:typed_data';

/// Two-byte algorithm field plus two-byte signature length.
const int headerLength = 4;

/// Largest signature vector permitted by the RFC's 16-bit length field.
const int maximumSignatureLength = 65535;

/// Largest complete `CertificateVerify` body accepted by this package.
const int maximumMessageLength = headerLength + maximumSignatureLength;

/// Stable, redacted message framing failures.
///
/// Errors retain no algorithm identifier, signature bytes, or
/// caller lengths. Thrown (rather than returned) following the
/// lane convention for the reference's `Result<_, MessageError>`.
sealed class MessageError implements Exception {
  const MessageError();
}

/// Fewer than four bytes were available for the fixed fields.
final class TruncatedHeader extends MessageError {
  const TruncatedHeader();

  @override
  bool operator ==(Object other) => other is TruncatedHeader;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'truncated CertificateVerify header';
}

/// The declared signature length did not consume the exact
/// remaining body.
final class SignatureLengthMismatch extends MessageError {
  const SignatureLengthMismatch();

  @override
  bool operator ==(Object other) => other is SignatureLengthMismatch;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'CertificateVerify signature length mismatch';
}

/// An outbound signature exceeded the 16-bit vector limit.
final class SignatureTooLong extends MessageError {
  const SignatureTooLong();

  @override
  bool operator ==(Object other) => other is SignatureTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'CertificateVerify signature too long';
}

/// Caller-owned output could not hold the complete body.
final class OutputTooShort extends MessageError {
  const OutputTooShort();

  @override
  bool operator ==(Object other) => other is OutputTooShort;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'output buffer is too short';
}

/// One structurally valid borrowed TLS 1.3 `CertificateVerify`
/// message body.
///
/// The algorithm remains uninterpreted wire data. The signature
/// is held by reference (a view, never a copy), like the
/// reference's borrow; mutating the source bytes afterwards is a
/// caller bug in both lanes.
final class CertificateVerifyMessage {
  CertificateVerifyMessage._(this.algorithmWireId, this.signature);

  /// Validate outbound fields without interpreting signature policy.
  ///
  /// Throws [SignatureTooLong] when the signature exceeds the
  /// 16-bit vector limit.
  factory CertificateVerifyMessage(int algorithmWireId, Uint8List signature) {
    if (signature.length > maximumSignatureLength) {
      throw const SignatureTooLong();
    }
    return CertificateVerifyMessage._(algorithmWireId, signature);
  }

  /// Decode one exact message body, rejecting truncation and
  /// trailing bytes.
  ///
  /// Throws [TruncatedHeader] or [SignatureLengthMismatch].
  factory CertificateVerifyMessage.decode(Uint8List body) {
    if (body.length < headerLength) {
      throw const TruncatedHeader();
    }
    final algorithmWireId = (body[0] << 8) | body[1];
    final declaredLength = (body[2] << 8) | body[3];
    if (declaredLength != body.length - headerLength) {
      throw const SignatureLengthMismatch();
    }
    return CertificateVerifyMessage._(
        algorithmWireId,
        Uint8List.view(
            body.buffer, body.offsetInBytes + headerLength, declaredLength));
  }

  /// The uninterpreted signature-scheme wire identifier.
  final int algorithmWireId;

  /// The structurally framed signature bytes (borrowed view).
  final Uint8List signature;

  /// The complete encoded body length.
  int get encodedLength => headerLength + signature.length;

  /// Encode this exact body into caller-owned [output].
  ///
  /// Capacity is validated before [output] changes, so a short
  /// buffer throws [OutputTooShort] without touching a byte
  /// (failure-atomic, like the reference). Extra capacity is
  /// left untouched. Returns a view of the bytes written.
  Uint8List encode(Uint8List output) {
    final length = encodedLength;
    if (output.length < length) {
      throw const OutputTooShort();
    }
    output[0] = (algorithmWireId >> 8) & 0xFF;
    output[1] = algorithmWireId & 0xFF;
    output[2] = (signature.length >> 8) & 0xFF;
    output[3] = signature.length & 0xFF;
    output.setRange(headerLength, length, signature);
    return Uint8List.view(output.buffer, output.offsetInBytes, length);
  }

  @override
  bool operator ==(Object other) =>
      other is CertificateVerifyMessage &&
      other.algorithmWireId == algorithmWireId &&
      _bytesEqual(other.signature, signature);

  @override
  int get hashCode => Object.hash(algorithmWireId, Object.hashAll(signature));

  /// Redacted: deliberately omits the algorithm and the signature,
  /// exactly like the reference's `Debug` impl.
  @override
  String toString() => 'CertificateVerifyMessage { .. }';
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}
