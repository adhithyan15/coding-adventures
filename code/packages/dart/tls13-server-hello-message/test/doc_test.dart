/// Documentation tests for
/// `coding_adventures_tls13_server_hello_message`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final helloBytes = Uint8List.fromList([
        0x03,
        0x03,
        ...List<int>.filled(32, 0x5a),
        2,
        0xaa,
        0xbb,
        0x13,
        0x01,
        0,
        0,
        6,
        0,
        43,
        0,
        2,
        0x03,
        0x04,
      ]);

      final limits = Tls13ServerHelloLimits(128, 16384, 64);
      final hello = decodeTls13ServerHello(helloBytes, limits);
      final suite = hello.cipherSuite.wireValue;
      expect(suite, 0x1301);
    });
  });
}
