/// Fuzz campaign for
/// `coding_adventures_tls13_cipher_suite_policy`, using the
/// in-lane `fuzz` package: hostile bytes choose entries and a
/// wire id, and the model asserts only [PolicyError] ever
/// escapes, verdicts stay deterministic, and accepted
/// selections carry bound parameters. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

int _at(List<int> input, int k) => input[k % input.length];

FuzzOutcome _target(List<int> input, CoverageBitmap cov) {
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

  BigInt limit() {
    final pick = b() % 10;
    if (pick < 3) {
      return BigInt.from((b() << 8) | b());
    }
    if (pick < 5) {
      // Boundary cluster around the AES ceiling.
      return aesGcmMaxRecordsPerKey + BigInt.from(b() % 3) - BigInt.one;
    }
    if (pick < 7) {
      // Full u64 range from hostile bytes.
      var v = BigInt.zero;
      for (var i = 0; i < 8; i++) {
        v = (v << 8) | BigInt.from(b());
      }
      return v;
    }
    if (pick < 8) {
      return BigInt.parse('18446744073709551615');
    }
    if (pick < 9) {
      return BigInt.zero;
    }
    // Above u64::MAX.
    return BigInt.parse('18446744073709551615') + BigInt.from(b());
  }

  try {
    final count = b() % 5;
    cov.recordEdge(32 + count);
    final entries = <CipherSuitePolicyEntry>[];
    for (var i = 0; i < count; i++) {
      final suite = CipherSuite.values[b() % 3];
      try {
        entries.add(CipherSuitePolicyEntry(suite, limit()));
      } on PolicyError {
        // Entry failure: the scenario ends here.
        return const OutcomePass();
      }
    }
    final wire = (b() << 8) | b();
    cov.recordEdge(64 + (wire % 32));

    String run() {
      try {
        final policy = CipherSuitePolicy(entries);
        final allows = CipherSuite.values.map(policy.allows).join(',');
        try {
          final selected = policy.select(wire);
          return 'ok:$allows:${selected.parameters.suite}:'
              '${selected.recordLimit}';
        } on PolicyError catch (e) {
          return 'sel:$allows:$e';
        }
      } on PolicyError catch (e) {
        return 'pol:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-policy', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted selections carry the entered limit: rebuild
      // and compare field by field.
      final policy = CipherSuitePolicy(entries);
      final selected = policy.select(wire);
      final wanted = entries
          .where((e) => e.suite.wireId == wire)
          .map((e) => e.recordLimit)
          .single;
      if (selected.recordLimit != wanted ||
          selected.parameters != CipherSuite.fromWireId(wire).parameters) {
        return OutcomeCrash('selection-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<List<int>> get _corpus => [
      [],
      [1, 0, 0, 1, 0x13, 0x01],
      [3, 0, 0, 5, 1, 0, 6, 2, 0, 7, 0x13, 0x03],
      List<int>.filled(20, 0xff),
      List<int>.generate(32, (i) => i * 5),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1326); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus.map((c) => Uint8List.fromList(c)).toList(),
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1326)),
      (input, cov) => _target(input, cov),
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
