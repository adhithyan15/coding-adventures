/// Edge tests: constant pins, value semantics, borrow views,
/// boundary lengths, and failure atomicity.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:test/test.dart';

void main() {
  test('constants_pinned', () {
    expect(headerLength, 4);
    expect(maximumSignatureLength, 65535);
    expect(maximumMessageLength, 65539);
  });

  test('error_value_semantics', () {
    expect(const TruncatedHeader(), const TruncatedHeader());
    expect(const SignatureLengthMismatch(), const SignatureLengthMismatch());
    expect(const SignatureTooLong(), const SignatureTooLong());
    expect(const OutputTooShort(), const OutputTooShort());
    expect(const TruncatedHeader(), isNot(const SignatureLengthMismatch()));
    expect(const TruncatedHeader().hashCode, const TruncatedHeader().hashCode);
    expect(const SignatureLengthMismatch().hashCode,
        const SignatureLengthMismatch().hashCode);
    expect(
        const SignatureTooLong().hashCode, const SignatureTooLong().hashCode);
    expect(const OutputTooShort().hashCode, const OutputTooShort().hashCode);
  });

  test('message_value_semantics', () {
    final a = CertificateVerifyMessage(0x0804, Uint8List.fromList([1, 2, 3]));
    final b = CertificateVerifyMessage(0x0804, Uint8List.fromList([1, 2, 3]));
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a,
        isNot(CertificateVerifyMessage(0x0805, Uint8List.fromList([1, 2, 3]))));
    expect(a,
        isNot(CertificateVerifyMessage(0x0804, Uint8List.fromList([1, 2, 4]))));
    expect(
        a, isNot(CertificateVerifyMessage(0x0804, Uint8List.fromList([1, 2]))));
    expect(a, isNot('not a message'));
  });

  test('algorithm_sweep_round_trips', () {
    for (var alg = 0; alg < 0x10000; alg += 257) {
      final message = CertificateVerifyMessage(alg, Uint8List.fromList([0x55]));
      final output = Uint8List(message.encodedLength);
      final encoded = message.encode(output);
      expect(encoded[0], (alg >> 8) & 0xFF);
      expect(encoded[1], alg & 0xFF);
      expect(CertificateVerifyMessage.decode(encoded), message);
    }
  });

  test('signature_is_a_borrowed_view', () {
    final body = Uint8List.fromList([0x08, 0x04, 0x00, 0x02, 0xaa, 0xbb]);
    final message = CertificateVerifyMessage.decode(body);
    // No copy: mutating the source is visible, exactly like the
    // reference's borrow (a caller bug in both lanes, but the
    // aliasing proves the view).
    body[4] = 0x00;
    expect(message.signature, [0x00, 0xbb]);
  });

  test('decode_accepts_views_with_offsets', () {
    final padded =
        Uint8List.fromList([0xFF, 0xFF, 0x08, 0x04, 0x00, 0x01, 0x7E, 0xFF]);
    final body = Uint8List.view(padded.buffer, 2, 5);
    final message = CertificateVerifyMessage.decode(body);
    expect(message.algorithmWireId, 0x0804);
    expect(message.signature, [0x7E]);
  });

  test('encode_returns_view_of_bytes_written', () {
    final message =
        CertificateVerifyMessage(0x0804, Uint8List.fromList([0xaa]));
    final output = Uint8List.fromList(List.filled(8, 0xa5));
    final written = message.encode(output);
    expect(written.length, 5);
    expect(written, [0x08, 0x04, 0x00, 0x01, 0xaa]);
    expect(output.sublist(5), [0xa5, 0xa5, 0xa5]);
    // A view, not a copy: aliasing the caller's buffer.
    output[4] = 0x00;
    expect(written[4], 0x00);
  });

  test('exact_fit_output_succeeds', () {
    final message =
        CertificateVerifyMessage(0x0804, Uint8List.fromList([0xaa, 0xbb]));
    final output = Uint8List(message.encodedLength);
    expect(message.encode(output).length, message.encodedLength);
  });

  test('boundary_signature_lengths', () {
    // One below, at, and one above the limit.
    CertificateVerifyMessage(0, Uint8List(maximumSignatureLength - 1));
    CertificateVerifyMessage(0, Uint8List(maximumSignatureLength));
    expect(
        () =>
            CertificateVerifyMessage(0, Uint8List(maximumSignatureLength + 1)),
        throwsA(const SignatureTooLong()));
  });

  test('declared_length_corners', () {
    // Declared zero with trailing bytes, and declared huge with
    // a short body.
    expect(
        () => CertificateVerifyMessage.decode(
            Uint8List.fromList([0, 0, 0, 0, 1])),
        throwsA(const SignatureLengthMismatch()));
    expect(
        () => CertificateVerifyMessage.decode(
            Uint8List.fromList([0, 0, 0xFF, 0xFE, 1, 2])),
        throwsA(const SignatureLengthMismatch()));
  });

  test('empty_body_is_truncated', () {
    expect(() => CertificateVerifyMessage.decode(Uint8List(0)),
        throwsA(const TruncatedHeader()));
  });
}
