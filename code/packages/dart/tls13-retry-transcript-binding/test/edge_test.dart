/// Edge tests for `coding_adventures_tls13_retry_transcript_binding`:
/// reconstruction, retention, limit boundaries, and exact
/// accounting.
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

final List<int> _sessionId = 'retry-transcript'.codeUnits;

Uint8List _clientBody() => Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x11),
      _sessionId.length,
      ..._sessionId,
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

Uint8List _serverBody(List<int> random) => Uint8List.fromList([
      0x03,
      0x03,
      ...random,
      _sessionId.length,
      ..._sessionId,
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

BoundServerHelloRetrySelection _selection() {
  BoundServerHelloVersionSelection proof(Uint8List serverBytes) {
    final client = decodeClientHello(
      _clientBody(),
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
          CipherSuitePolicyEntry(
            CipherSuite.tlsAes256GcmSha384,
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

  return bindServerHelloRetrySelection(
    proof(_serverBody(List<int>.of(tls13HelloRetryRequestRandom))),
    proof(_serverBody(List<int>.filled(32, 0x22))),
  );
}

void main() {
  group('edges', () {
    test('reconstruction replays without detached inputs', () {
      final selection = _selection();
      final bound = bindRetryTranscript(selection, TranscriptPolicy(4096));
      final rebuilt = bound.reconstructTranscript();
      expect(rebuilt.snapshot(), bound.transcript.snapshot());
      expect(rebuilt.observedBytes, bound.transcript.observedBytes);
      expect(rebuilt.policy, TranscriptPolicy(4096));
      // Rebuilding twice agrees.
      expect(
        bound.reconstructTranscript().snapshot(),
        rebuilt.snapshot(),
      );
      // The original state is untouched by reconstruction.
      expect(
        bound.transcript.snapshot(),
        bound.reconstructTranscript().snapshot(),
      );
    });

    test('retained inputs are identical', () {
      final selection = _selection();
      final bound = bindRetryTranscript(selection, TranscriptPolicy(4096));
      expect(identical(bound.messages, selection), isTrue);
    });

    test('limit boundary admits the exact total', () {
      final selection = _selection();
      final retry = selection.retry.selection;
      final finalSelection = selection.serverHello.selection;
      final total = retry.clientHello.body.length +
          retry.serverHello.encoded.length +
          finalSelection.clientHello.body.length +
          finalSelection.serverHello.encoded.length +
          16;
      final exact = bindRetryTranscript(selection, TranscriptPolicy(total));
      expect(exact.transcript.observedBytes, total);
      try {
        bindRetryTranscript(selection, TranscriptPolicy(total - 1));
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(error.kind, TranscriptErrorKind.transcriptLimitExceeded);
      }
    });

    test('diagnostics render exactly', () {
      final bound = bindRetryTranscript(_selection(), TranscriptPolicy(4096));
      expect(
        '$bound',
        'BoundRetryTranscript { messages: "[RETAINED]", transcript: "[RETAINED]" }',
      );
    });
  });
}
