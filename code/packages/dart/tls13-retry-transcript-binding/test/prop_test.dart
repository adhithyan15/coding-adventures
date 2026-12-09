/// Property tests for
/// `coding_adventures_tls13_retry_transcript_binding` over
/// the in-lane `pbt` package: a manual-replay model and
/// limit accounting. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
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

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _clientBody(List<int> session, int suite) => Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x11),
      session.length,
      ...session,
      0,
      2,
      (suite >> 8) & 0xff,
      suite & 0xff,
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

Uint8List _serverBody(List<int> random, List<int> session, int suite) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...random,
      session.length,
      ...session,
      (suite >> 8) & 0xff,
      suite & 0xff,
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

BoundServerHelloRetrySelection _selection(List<int> session, int suite) {
  BoundServerHelloVersionSelection proof(Uint8List serverBytes) {
    final client = decodeClientHello(
      _clientBody(session, suite),
      ClientHelloLimits(4, ExtensionBlockLimits(128, 4)),
    );
    final server = decodeTls13ServerHello(
      serverBytes,
      Tls13ServerHelloLimits(256, 128, 4),
    );
    final selection = bindServerHelloSelection(
      client,
      ClientCipherSuiteOffer(
        [suite],
        CipherSuitePolicy([
          CipherSuitePolicyEntry(
            suite == 0x1301
                ? CipherSuite.tlsAes128GcmSha256
                : CipherSuite.tlsAes256GcmSha384,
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
    proof(_serverBody(
      List<int>.of(tls13HelloRetryRequestRandom),
      session,
      suite,
    )),
    proof(_serverBody(List<int>.filled(32, 0x22), session, suite)),
  );
}

void _updateManual(
  SelectedTls13Transcript transcript,
  int messageType,
  Uint8List body,
) {
  transcript.update(
    Uint8List.fromList([
      messageType,
      (body.length >> 16) & 0xff,
      (body.length >> 8) & 0xff,
      body.length & 0xff,
    ]),
  );
  transcript.update(body);
}

void main() {
  group('properties', () {
    test('manual replay agrees over suites and sessions', () {
      // ((suiteBit, sidLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(8)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'manual replay',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(16901),
          PbtOptions(numTests: 200, seed: _b(16901)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = t.$1.$1.toInt() == 0 ? 0x1301 : 0x1302;
            var state = t.$2.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final session = [
              for (var i = 0, n = t.$1.$2.toInt(); i < n; i++) next() % 256,
            ];
            final selection = _selection(session, suite);
            final policy = TranscriptPolicy(100000);
            final bound = bindRetryTranscript(selection, policy);

            final retry = selection.retry.selection;
            final finalSelection = selection.serverHello.selection;
            final manualPending = PendingTls13Transcript(policy);
            _updateManualPending(
              manualPending,
              1,
              retry.clientHello.body,
            );
            final manual = manualPending.select(retry.cipherSuite);
            manual.applyHelloRetryRequest();
            _updateManual(manual, 2, retry.serverHello.encoded);
            _updateManual(manual, 1, finalSelection.clientHello.body);
            _updateManual(manual, 2, finalSelection.serverHello.encoded);

            if (bound.transcript.snapshot() != manual.snapshot()) {
              return false;
            }
            final total = retry.clientHello.body.length +
                retry.serverHello.encoded.length +
                finalSelection.clientHello.body.length +
                finalSelection.serverHello.encoded.length +
                16;
            if (bound.transcript.observedBytes != total) return false;
            if (bound.transcript.snapshot().algorithm !=
                manual.snapshot().algorithm) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('limit model admits exactly sufficient ceilings', () {
      // (slack, seed).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(99)),
      );
      _check(
        'limit model',
        checkProperty<(BigInt, BigInt)>(
          _b(16902),
          PbtOptions(numTests: 200, seed: _b(16902)),
          (rng) => gen.sample(rng),
          (t) {
            final session = [t.$2.toInt() % 256, (t.$2.toInt() + 1) % 256];
            final selection = _selection(session, 0x1301);
            final retry = selection.retry.selection;
            final finalSelection = selection.serverHello.selection;
            final total = retry.clientHello.body.length +
                retry.serverHello.encoded.length +
                finalSelection.clientHello.body.length +
                finalSelection.serverHello.encoded.length +
                16;
            // Slack 0: one short; 1: exact; 2: generous.
            final ceiling = [total - 1, total, total + 1000][t.$1.toInt() % 3];
            final expected =
                t.$1.toInt() % 3 == 0 ? 'TranscriptLimitExceeded' : 'ok';
            String outcome;
            try {
              bindRetryTranscript(selection, TranscriptPolicy(ceiling));
              outcome = 'ok';
            } on TranscriptError catch (error) {
              outcome = error.kind.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}

void _updateManualPending(
  PendingTls13Transcript transcript,
  int messageType,
  Uint8List body,
) {
  transcript.update(
    Uint8List.fromList([
      messageType,
      (body.length >> 16) & 0xff,
      (body.length >> 8) & 0xff,
      body.length & 0xff,
    ]),
  );
  transcript.update(body);
}
