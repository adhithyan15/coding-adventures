/// Fuzz campaign for
/// `coding_adventures_tls13_x25519_key_agreement`, using the
/// in-lane `fuzz` package: hostile bytes choose a group,
/// scalar, peer, and output, and the model asserts only the
/// documented errors ever escape, verdicts stay
/// deterministic, and accepted secrets wipe on disposal.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart';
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

  Uint8List chunk() {
    // Lengths cluster on 32 with hostile outliers.
    final pick = b() % 8;
    final length = [32, 32, 32, 0, 31, 33, 1, 64][pick];
    return Uint8List.fromList(
      [for (var i = 0; i < length; i++) b()],
    );
  }

  try {
    final group = b() % 2 == 0 ? NamedGroup.x25519 : NamedGroup.secp256r1;
    cov.recordEdge(32 + (group == NamedGroup.x25519 ? 0 : 1));
    final selectedGroup = NamedGroupPolicy([group]).select(group.wireId);
    final scalar = chunk();
    final peer = chunk();
    final outputLength = [32, 32, 0, 31, 33][b() % 5];
    cov.recordEdge(64 + (outputLength % 16));

    String run(Uint8List output) {
      try {
        final secret = deriveX25519SharedSecret(
          selectedGroup,
          scalar,
          peer,
          output,
        );
        final rendering = '$secret:${secret.selectedGroup == selectedGroup}';
        secret.dispose();
        if (!secret.isDisposed) {
          return 'model:not-disposed';
        }
        return 'ok:$rendering';
      } on KeyAgreementError catch (e) {
        return 'err:$e';
      } on ArgumentError {
        return 'err:argument';
      }
    }

    final first = Uint8List.fromList(List.filled(outputLength, 0xa5));
    final second = Uint8List.fromList(List.filled(outputLength, 0xa5));
    final a = run(first);
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run(second);
    if (a != c) {
      return OutcomeCrash('flaky-derive', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted runs wipe both outputs on disposal.
      if (first.any((byte) => byte != 0) || second.any((byte) => byte != 0)) {
        return OutcomeCrash('output-not-wiped', ['model']);
      }
      if (a != 'ok:X25519SharedSecret:true') {
        return OutcomeCrash('rendering-drift', ['model']);
      }
    } else {
      // Failures leave both outputs at the sentinel.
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
      Uint8List.fromList(List<int>.filled(32, 0x42)),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList([0, ...List<int>.filled(96, 0x77)]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1356); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1356)),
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
