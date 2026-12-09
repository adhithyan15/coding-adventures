/// Fuzz campaign for `coding_adventures_tls13_retry_transcript_binding`
/// over the in-lane `fuzz` package: hostile retry evidence must
/// only fail in declared channels and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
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

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    final session = [for (var i = 0, n = b() % 6; i < n; i++) b()];
    final suite = b() % 2 == 0 ? 0x1301 : 0x1302;
    final ceiling = 100 + (b() % 900);

    Uint8List clientBody() => Uint8List.fromList([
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
    Uint8List serverBody(List<int> random) => Uint8List.fromList([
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

    String run() {
      try {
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
              [suite],
              CipherSuitePolicy([
                for (final s in CipherSuite.values)
                  CipherSuitePolicyEntry(s, BigInt.from(1000)),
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

        final both = bindServerHelloRetrySelection(
          proof(serverBody(List<int>.of(tls13HelloRetryRequestRandom))),
          proof(serverBody(List<int>.filled(32, 0x22))),
        );
        final bound = bindRetryTranscript(both, TranscriptPolicy(ceiling));
        // Touch every accessor so retention bugs crash
        // loudly instead of hiding.
        var checksum = bound.transcript.observedBytes;
        checksum += bound.messages.retry.selection.clientHello.cipherSuiteCount;
        checksum += bound.reconstructTranscript().observedBytes;
        return 'ok:$checksum';
      } on TranscriptError catch (e) {
        return 'transcript:${e.kind.debugName}';
      } on ServerHelloRetrySelectionError catch (e) {
        return 'retry:${e.debugName}';
      } on ServerHelloVersionSelectionError catch (e) {
        return 'version:${e.debugName}';
      } on ServerHelloSelectionError catch (e) {
        return 'selection:${e.debugName}';
      } on ClientHelloError catch (e) {
        return 'client:${e.debugName}';
      } on Tls13ServerHelloError catch (e) {
        return 'server:${e.debugName}';
      } on CipherSuiteOfferError {
        return 'offer-construction';
      } on VersionError catch (e) {
        return 'versions:${e.debugName}';
      } on ExtensionContextPolicyError catch (e) {
        return 'policy:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-bind', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 2, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1696); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1696)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
