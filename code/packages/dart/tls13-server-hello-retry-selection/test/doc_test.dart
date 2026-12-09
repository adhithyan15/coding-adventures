/// Documentation tests for
/// `coding_adventures_tls13_server_hello_retry_selection`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final cipherPolicy = CipherSuitePolicy([
        CipherSuitePolicyEntry(
          CipherSuite.tlsAes128GcmSha256,
          BigInt.from(1000),
        ),
      ]);
      BoundServerHelloVersionSelection proof(
        Uint8List clientBytes,
        Uint8List serverBytes,
      ) {
        final client = decodeClientHello(
          clientBytes,
          ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
        );
        final server = decodeTls13ServerHello(
          serverBytes,
          Tls13ServerHelloLimits(256, 128, 8),
        );
        final selection = bindServerHelloSelection(
          client,
          ClientCipherSuiteOffer([0x1301], cipherPolicy),
          server,
        );
        return bindServerHelloVersionSelection(
          selection,
          ClientVersionOffer([0x0304]),
          ExtensionContextPolicy(standardTls13ExtensionRules),
        );
      }

      Uint8List frame(bool client, List<(int, List<int>)> exts) {
        final body = <int>[
          0x03,
          0x03,
          ...List<int>.filled(32, client ? 0x11 : 0x22),
          1,
          7,
        ];
        if (client) {
          body.addAll([0, 2, 0x13, 0x01, 1, 0]);
        } else {
          body.addAll([0x13, 0x01, 0]);
        }
        var payloadLength = 0;
        for (final (_, data) in exts) {
          payloadLength += 4 + data.length;
        }
        body.addAll([(payloadLength >> 8) & 0xff, payloadLength & 0xff]);
        for (final (type, data) in exts) {
          body.addAll([(type >> 8) & 0xff, type & 0xff]);
          body.addAll([(data.length >> 8) & 0xff, data.length & 0xff]);
          body.addAll(data);
        }
        return Uint8List.fromList(body);
      }

      final xKey = List<int>.filled(32, 0x42);
      final hrrServer = frame(false, [
        (43, [0x03, 0x04]),
        (51, [0x00, 0x1d]),
      ]);
      hrrServer.setRange(2, 34, tls13HelloRetryRequestRandom);
      final retryProof = proof(
        frame(true, [
          (43, [2, 0x03, 0x04]),
          (10, [0, 2, 0, 0x1d]),
          (51, [0, 0]),
        ]),
        hrrServer,
      );
      final finalProof = proof(
        frame(true, [
          (43, [2, 0x03, 0x04]),
          (51, [0, 36, 0, 0x1d, 0, 0x20, ...xKey]),
        ]),
        frame(false, [
          (43, [0x03, 0x04]),
          (51, [0x00, 0x1d, 0, 0x20, ...List<int>.filled(32, 0x53)]),
        ]),
      );
      final groups = NamedGroupPolicy([NamedGroup.x25519]);
      final groupLimits = NamedGroupListLimits(2);
      final shareLimits = KeyShareLimits(2);

      final retry = bindServerHelloRetrySelection(retryProof, finalProof);
      final messages = bindRetryKeyShareMessages(
        retry,
        groups,
        groupLimits,
        shareLimits,
      );
      final finalShare = bindFinalServerKeyShareMessage(messages);
      expect(finalShare.serverShare.serverShare.keyExchange.length, 32);
    });
  });
}
