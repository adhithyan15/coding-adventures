/// README example test for
/// `coding_adventures_tls13_certificate_verify_input`:
/// the documented snippet frames the server SHA-256 input.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet frames the input', () {
      final transcriptHash = Uint8List.fromList(List<int>.filled(32, 0x42));
      final output = Uint8List(maximumInputLength);
      final input = buildCertificateVerifyInput(
        CertificateVerifyRole.server,
        TranscriptHashAlgorithm.sha256,
        transcriptHash,
        output,
      );
      expect(input.asBytes.length, 130);
      expect(input.role, CertificateVerifyRole.server);
    });
  });
}
