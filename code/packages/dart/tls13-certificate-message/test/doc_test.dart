/// Documentation tests for
/// `coding_adventures_tls13_certificate_message`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_message/tls13_certificate_message.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final certBytes = Uint8List.fromList([
        0,
        0,
        0,
        7,
        0,
        0,
        1,
        0x30,
        0,
        1,
        0x05,
      ]);

      final limits = Tls13CertificateMessageLimits(1024, 32, 900, 4, 512, 128);
      final message = decodeTls13CertificateMessage(certBytes, limits);
      final entries = message.entries.toList();
      expect(entries.length, 1);
    });
  });
}
