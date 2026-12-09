/// Documentation tests for
/// `coding_adventures_tls13_client_hello_message`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final helloBytes = Uint8List.fromList([
        0x03,
        0x03,
        ...List<int>.filled(32, 0x11),
        0,
        0,
        4,
        0x13,
        0x01,
        0x7a,
        0x7a,
        1,
        0,
        0,
        8,
        0,
        43,
        0,
        4,
        0x03,
        0x04,
        0x03,
        0x03,
      ]);

      final limits = ClientHelloLimits(8, ExtensionBlockLimits(16384, 64));
      final message = decodeClientHello(helloBytes, limits);
      final suites = message.cipherSuites.toList();
      expect(suites, [0x1301, 0x7a7a]);
    });
  });
}
