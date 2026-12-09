/// Fuzz campaign for
/// `coding_adventures_tls13_server_hello_retry_selection`
/// over the in-lane `fuzz` package: hostile continuity
/// evidence must only fail in declared channels and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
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
    Uint8List clientBody(List<int> session, List<int> suites) =>
        Uint8List.fromList([
          0x03,
          0x03,
          ...List<int>.filled(32, 0x11),
          session.length,
          ...session,
          ((suites.length * 2) >> 8) & 0xff,
          (suites.length * 2) & 0xff,
          for (final s in suites) ...[(s >> 8) & 0xff, s & 0xff],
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
    Uint8List serverBody(List<int> random, List<int> session, int suite) =>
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

    final sessionA = [for (var i = 0, n = b() % 5; i < n; i++) b()];
    final sessionB = b() % 2 == 0 ? List<int>.of(sessionA) : [b()];
    const suiteUniverse = [0x1301, 0x1302, 0x1303];
    List<int> suites() {
      final out = <int>[];
      for (var i = 0, n = 1 + (b() % 3); i < n; i++) {
        final s = suiteUniverse[b() % suiteUniverse.length];
        if (!out.contains(s)) out.add(s);
      }
      return out;
    }

    final suitesA = suites();
    final suitesB = b() % 2 == 0 ? List<int>.of(suitesA) : suites();
    final retryRandom = b() % 4 == 0
        ? List<int>.filled(32, 0x22)
        : List<int>.of(tls13HelloRetryRequestRandom);
    final finalRandom = b() % 4 == 0
        ? List<int>.of(tls13HelloRetryRequestRandom)
        : List<int>.filled(32, 0x22);
    final policy = CipherSuitePolicy([
      for (final suite in CipherSuite.values)
        CipherSuitePolicyEntry(suite, BigInt.from(1000)),
    ]);

    BoundServerHelloVersionSelection proof(
      Uint8List clientBytes,
      List<int> suites,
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
        ClientCipherSuiteOffer(suites, policy),
        server,
      );
      return bindServerHelloVersionSelection(
        selection,
        ClientVersionOffer([0x0304]),
        ExtensionContextPolicy(standardTls13ExtensionRules),
      );
    }

    final retryClient = clientBody(sessionA, suitesA);
    final finalClient = clientBody(sessionB, suitesB);
    final retryServer = serverBody(retryRandom, sessionA, suitesA[0]);
    // The final server echoes the final session and selects
    // from the final offer.
    final finalServer = serverBody(
      finalRandom,
      sessionB,
      suitesB[b() % suitesB.length],
    );

    String run() {
      try {
        final retry = proof(retryClient, suitesA, retryServer);
        final finalProof = proof(finalClient, suitesB, finalServer);
        final bound = bindServerHelloRetrySelection(retry, finalProof);
        var checksum = bound.retry.selection.clientHello.cipherSuiteCount;
        checksum += bound.serverHello.selection.clientHello.cipherSuiteCount;
        return 'ok:$checksum';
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
/// 1686); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1686)),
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
