/// Fuzz campaign for
/// `coding_adventures_tls13_named_group_policy`, using the
/// in-lane `fuzz` package: hostile bytes choose groups, wire
/// identifiers, and lengths, and the model asserts the policy
/// only ever throws [PolicyError], stays deterministic, and
/// keeps selection bound to authorization. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';
import 'dart:typed_data';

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
    final groups = [
      for (var i = 0, n = b() % 5; i < n; i++)
        NamedGroup.values[b() % NamedGroup.values.length]
    ];
    final wireId = (b() << 8) | b();
    final kxLength = b() % 100;
    final ssLength = b() % 100;
    cov.recordEdge(32 + (groups.length % 32));
    cov.recordEdge(64 + (wireId % 32));

    String run() {
      try {
        final policy = NamedGroupPolicy(groups);
        try {
          final selected = policy.select(wireId);
          if (!policy.allows(selected.parameters.group)) {
            throw StateError('selection drift');
          }
          String lengths() {
            final kx = (() {
              try {
                selected.validateKeyExchangeLength(kxLength);
                return 'kx-ok';
              } on PolicyError catch (e) {
                return 'kx:$e';
              }
            })();
            final ss = (() {
              try {
                selected.validateSharedSecretLength(ssLength);
                return 'ss-ok';
              } on PolicyError catch (e) {
                return 'ss:$e';
              }
            })();
            return '$kx/$ss';
          }

          return 'ok:$policy:$selected:${lengths()}';
        } on PolicyError catch (e) {
          return 'sel:$e';
        }
      } on PolicyError catch (e) {
        return 'def:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-policy', ['determinism']);
    }
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 1, 0x00, 0x1d, 32, 32]),
      Uint8List.fromList([2, 0, 1, 0x00, 0x17, 65, 32]),
      Uint8List.fromList(List<int>.filled(12, 0x01)),
      Uint8List.fromList(List<int>.generate(16, (i) => i * 7)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1276); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1276)),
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
