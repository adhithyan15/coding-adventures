/// Documentation tests for
/// `coding_adventures_tls13_server_hello_selection`: the
/// README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final clientHello = decodeClientHello(
        Uint8List.fromList([
          0x03,
          0x03,
          ...List<int>.filled(32, 0x11),
          0,
          0,
          2,
          0x13,
          0x01,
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
        ]),
        ClientHelloLimits(8, ExtensionBlockLimits(64, 8)),
      );
      final offer = ClientCipherSuiteOffer(
        [0x1301],
        CipherSuitePolicy([
          CipherSuitePolicyEntry(
            CipherSuite.tlsAes128GcmSha256,
            BigInt.from(1000),
          ),
        ]),
      );
      final serverHello = decodeTls13ServerHello(
        Uint8List.fromList([
          0x03,
          0x03,
          ...List<int>.filled(32, 0x22),
          0,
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
        ]),
        Tls13ServerHelloLimits(256, 64, 8),
      );

      final bound = bindServerHelloSelection(clientHello, offer, serverHello);
      final suite = bound.cipherSuite;
      expect(suite.recordLimit, BigInt.from(1000));
    });
  });
}
