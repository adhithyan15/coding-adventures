/// Documentation tests for
/// `coding_adventures_tls13_server_hello_version_selection`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final client = decodeClientHello(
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
          9,
          0,
          43,
          0,
          5,
          4,
          0x03,
          0x04,
          0x03,
          0x03,
        ]),
        ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
      );
      final server = decodeTls13ServerHello(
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
        Tls13ServerHelloLimits(256, 128, 8),
      );
      final suiteOffer = ClientCipherSuiteOffer(
        [0x1301],
        CipherSuitePolicy([
          CipherSuitePolicyEntry(
            CipherSuite.tlsAes128GcmSha256,
            BigInt.from(1000),
          ),
        ]),
      );
      final selection = bindServerHelloSelection(client, suiteOffer, server);
      final versionOffer = ClientVersionOffer([0x0304, 0x0303]);
      final extensionPolicy =
          ExtensionContextPolicy(standardTls13ExtensionRules);

      final bound = bindServerHelloVersionSelection(
        selection,
        versionOffer,
        extensionPolicy,
      );
      final version = bound.version;
      expect(version.wireId, 0x0304);
    });
  });
}
