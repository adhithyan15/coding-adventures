/// Fuzz campaign for
/// `coding_adventures_tls13_cipher_suite_offer`, using the
/// in-lane `fuzz` package: hostile bytes choose offers,
/// policies, buffers, and selections, and the model asserts
/// only [CipherSuiteOfferError] ever escapes, verdicts stay
/// deterministic, and failures preserve outputs. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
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

  int wire() {
    final pick = b() % 10;
    if (pick < 4) {
      return [0x1301, 0x1302, 0x1303, 0x0a0a][b() % 4];
    }
    return (b() << 8) | b();
  }

  try {
    final count = b() % 70;
    final wireIds = [for (var i = 0; i < count; i++) wire()];
    cov.recordEdge(32 + (count % 32));
    final suites = [
      for (var i = 0; i < 3; i++)
        if (b() % 2 == 0) CipherSuite.values[i]
    ];
    if (suites.isEmpty) {
      return const OutcomePass();
    }
    final policy = CipherSuitePolicy([
      for (final suite in suites)
        CipherSuitePolicyEntry(suite, BigInt.from(1 + (b() % 100))),
    ]);
    final bufSize = b() % 140;
    final selection = wire();
    cov.recordEdge(64 + (bufSize % 32));

    String run(Uint8List output) {
      try {
        final offer = ClientCipherSuiteOffer(wireIds, policy);
        final encoded = offer.encode(output);
        try {
          final selected = offer.validateServerSelection(selection);
          return 'ok:$encoded:${selected.parameters.suite}:${selected.recordLimit}';
        } on CipherSuiteOfferError catch (e) {
          return 'sel:$encoded:$e';
        }
      } on CipherSuiteOfferError catch (e) {
        return 'err:$e';
      }
    }

    final first = Uint8List.fromList(List.filled(bufSize, 0xa5));
    final second = Uint8List.fromList(List.filled(bufSize, 0xa5));
    final a = run(first);
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run(second);
    if (a != c) {
      return OutcomeCrash('flaky-offer', ['determinism']);
    }
    if (a.startsWith('err:')) {
      // Construction/encoding failures preserve the buffer.
      if (first.any((byte) => byte != 0xa5) ||
          second.any((byte) => byte != 0xa5)) {
        return OutcomeCrash('failure-mutated-output', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([3, 0x0a, 0x0a, 0x13, 0x02, 0x13, 0x01, 8]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([1, 0x13, 0x01, 4, 0x13, 0x01]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1396); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1396)),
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
