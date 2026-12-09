/// Documentation tests for
/// `coding_adventures_tls13_retry_transcript_binding`: the
/// README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      Uint8List clientBody() => Uint8List.fromList([
            0x03,
            0x03,
            ...List<int>.filled(32, 0x11),
            1,
            7,
            0,
            2,
            0x13,
            0x01,
            1,
            0,
            0,
            7,
            0,
            43,
            0,
            3,
            2,
            0x03,
            0x04,
          ]);
      Uint8List serverBody(List<int> random) => Uint8List.fromList([
            0x03,
            0x03,
            ...random,
            1,
            7,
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
      BoundServerHelloVersionSelection proof(Uint8List serverBytes) {
        final client = decodeClientHello(
          clientBody(),
          ClientHelloLimits(4, ExtensionBlockLimits(128, 4)),
        );
        final server = decodeTls13ServerHello(
          serverBytes,
          Tls13ServerHelloLimits(256, 128, 4),
        );
        final selection = bindServerHelloSelection(
          client,
          ClientCipherSuiteOffer(
            [0x1301],
            CipherSuitePolicy([
              CipherSuitePolicyEntry(
                CipherSuite.tlsAes128GcmSha256,
                BigInt.from(1000),
              ),
            ]),
          ),
          server,
        );
        return bindServerHelloVersionSelection(
          selection,
          ClientVersionOffer([0x0304]),
          ExtensionContextPolicy(standardTls13ExtensionRules),
        );
      }

      final selection = bindServerHelloRetrySelection(
        proof(serverBody(List<int>.of(tls13HelloRetryRequestRandom))),
        proof(serverBody(List<int>.filled(32, 0x22))),
      );
      final policy = TranscriptPolicy(4096);

      final bound = bindRetryTranscript(selection, policy);
      final snapshot = bound.transcript.snapshot();
      expect(snapshot.algorithm, HkdfHash.sha256);
    });
  });
}
