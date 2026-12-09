/// Fuzz campaign for
/// `coding_adventures_tls13_server_hello_selection` over the
/// in-lane `fuzz` package: hostile offers and echoes must
/// only fail in declared channels and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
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
    const universe = [0x1301, 0x1302, 0x1303, 0x0a0a, 0xffff];
    List<int> suites() {
      final count = b() % 5;
      final picked = <int>[];
      for (var i = 0; i < count; i++) {
        final s = universe[b() % universe.length];
        if (!picked.contains(s)) picked.add(s);
      }
      return picked;
    }

    final clientSuites = suites();
    final offerSuites = b() % 3 == 0 ? List<int>.of(clientSuites) : suites();
    final serverSuite = universe[b() % universe.length];
    final clientSid = [for (var i = 0, n = b() % 6; i < n; i++) b()];
    final serverSid = b() % 2 == 0 ? List<int>.of(clientSid) : [b(), b()];
    final policy = CipherSuitePolicy([
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1000),
      ),
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes256GcmSha384,
        BigInt.from(1000),
      ),
    ]);

    Uint8List clientBody() => Uint8List.fromList([
          0x03,
          0x03,
          ...List<int>.filled(32, 0x11),
          clientSid.length,
          ...clientSid,
          ((clientSuites.length * 2) >> 8) & 0xff,
          (clientSuites.length * 2) & 0xff,
          for (final s in clientSuites) ...[(s >> 8) & 0xff, s & 0xff],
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
    Uint8List serverBody() => Uint8List.fromList([
          0x03,
          0x03,
          ...List<int>.filled(32, 0x22),
          serverSid.length,
          ...serverSid,
          (serverSuite >> 8) & 0xff,
          serverSuite & 0xff,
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
        final client = decodeClientHello(
          clientBody(),
          ClientHelloLimits(8, ExtensionBlockLimits(64, 8)),
        );
        final server = decodeTls13ServerHello(
          serverBody(),
          Tls13ServerHelloLimits(256, 64, 8),
        );
        final offer = ClientCipherSuiteOffer(offerSuites, policy);
        final bound = bindServerHelloSelection(client, offer, server);
        // Touch every accessor so retention bugs crash
        // loudly instead of hiding.
        var checksum = bound.clientHello.cipherSuiteCount;
        checksum += bound.serverHello.sessionIdEcho.length;
        checksum += bound.clientOffer.length;
        checksum += bound.kind.index;
        checksum += bound.cipherSuite.recordLimit.toInt();
        return 'ok:$checksum';
      } on ServerHelloSelectionError catch (e) {
        return 'selection:${e.debugName}';
      } on CipherSuiteOfferError {
        return 'offer-construction';
      } on ClientHelloError catch (e) {
        return 'client:${e.debugName}';
      } on Tls13ServerHelloError catch (e) {
        return 'server:${e.debugName}';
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
/// 1626); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1626)),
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
