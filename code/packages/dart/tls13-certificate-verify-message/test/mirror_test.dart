/// Mirror tests for
/// `coding_adventures_tls13_certificate_verify_message`: the
/// reference unit tests in
/// `tls13-certificate-verify-message/src/lib.rs`, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:test/test.dart';

void main() {
  test('decodes_and_reencodes_exact_body', () {
    final body = Uint8List.fromList([0x08, 0x04, 0x00, 0x03, 0xaa, 0xbb, 0xcc]);
    final message = CertificateVerifyMessage.decode(body);

    expect(message.algorithmWireId, 0x0804);
    expect(message.signature, [0xaa, 0xbb, 0xcc]);
    expect(message.encodedLength, body.length);

    final output = Uint8List.fromList(List.filled(10, 0xa5));
    expect(message.encode(output), body);
    expect(output.sublist(body.length), [0xa5, 0xa5, 0xa5]);
  });

  test('accepts_zero_length_vector_as_syntax_only', () {
    final body = Uint8List.fromList([0x08, 0x04, 0x00, 0x00]);
    final message = CertificateVerifyMessage.decode(body);
    expect(message.signature, isEmpty);

    final constructed = CertificateVerifyMessage(0x0804, Uint8List(0));
    final output = Uint8List.fromList(List.filled(4, 0xa5));
    expect(constructed.encode(output), body);
  });

  test('accepts_maximum_signature_vector', () {
    final signature =
        Uint8List.fromList(List.filled(maximumSignatureLength, 0x42));
    final message = CertificateVerifyMessage(0x0806, signature);
    final output = Uint8List(maximumMessageLength);

    final encoded = message.encode(output);
    expect(encoded.sublist(0, 4), [0x08, 0x06, 0xff, 0xff]);
    expect(encoded.sublist(4), signature);
    expect(CertificateVerifyMessage.decode(encoded), message);
  });

  test('rejects_every_truncated_header', () {
    for (var length = 0; length < headerLength; length++) {
      final body = Uint8List(headerLength).sublist(0, length);
      expect(() => CertificateVerifyMessage.decode(body),
          throwsA(const TruncatedHeader()));
    }
  });

  test('rejects_short_long_and_trailing_signature_lengths', () {
    final bodies = [
      [0x08, 0x04, 0x00, 0x02, 0xaa],
      [0x08, 0x04, 0x00, 0x01, 0xaa, 0xbb],
      [0x08, 0x04, 0xff, 0xff],
    ];
    for (final bytes in bodies) {
      expect(() => CertificateVerifyMessage.decode(Uint8List.fromList(bytes)),
          throwsA(const SignatureLengthMismatch()));
    }
  });

  test('rejects_oversized_signature', () {
    final signature = Uint8List(maximumSignatureLength + 1);
    expect(() => CertificateVerifyMessage(0x0804, signature),
        throwsA(const SignatureTooLong()));
  });

  test('short_output_is_failure_atomic', () {
    final message =
        CertificateVerifyMessage(0x0804, Uint8List.fromList([0xaa, 0xbb]));
    final output = Uint8List.fromList(List.filled(5, 0xa5));
    expect(() => message.encode(output), throwsA(const OutputTooShort()));
    expect(output, List.filled(5, 0xa5));
  });

  test('diagnostics_are_stable_and_redacted', () {
    final message =
        CertificateVerifyMessage(0x0804, Uint8List.fromList([0xaa, 0xbb]));
    expect(message.toString(), 'CertificateVerifyMessage { .. }');
    expect(const TruncatedHeader().toString(),
        'truncated CertificateVerify header');
    expect(const SignatureLengthMismatch().toString(),
        'CertificateVerify signature length mismatch');
    expect(const SignatureTooLong().toString(),
        'CertificateVerify signature too long');
    expect(const OutputTooShort().toString(), 'output buffer is too short');
  });
}
