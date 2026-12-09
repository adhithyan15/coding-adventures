/// Fuzz campaign for `coding_adventures_tls13_x25519_key_share_binding`
/// over the in-lane `fuzz` package: hostile scalars, peers, and
/// buffer lengths must only fail in declared channels (binding
/// failures or the documented fixed-array [ArgumentError]; a raw
/// error would be a crash) and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:coding_adventures_x25519/x25519.dart';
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
    final scalar = Uint8List.fromList(
      [for (var i = 0; i < 32; i++) b()],
    );
    final peerMode = b() % 4;
    final peer = Uint8List.fromList(
      [for (var i = 0; i < 32; i++) peerMode == 0 ? 0 : b()],
    );
    // Offered public: the scalar's own (success path), a fixed
    // RFC value, zeros, or hostile bytes.
    final offerMode = b() % 4;
    final offered = Uint8List.fromList(
      [for (var i = 0; i < 32; i++) b()],
    );
    final outLength = b() % 4 == 0 ? [0, 31, 33][b() % 3] : 32;

    String run() {
      try {
        final policy = NamedGroupPolicy(
          [NamedGroup.x25519, NamedGroup.secp256r1],
        );
        final offerBytes = Uint8List(38);
        offerBytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
        final offerPublic =
            offerMode == 0 ? x25519Base(Uint8List.fromList(scalar)) : offered;
        offerBytes.setRange(6, 38, offerPublic);
        final offer = decodeClientKeyShares(
          offerBytes,
          policy,
          KeyShareLimits(2),
        );
        final serverBytes = Uint8List(36);
        serverBytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
        serverBytes.setRange(4, 36, peer);
        final server = decodeServerKeyShare(
          serverBytes,
          policy,
          offer,
        );
        final output = Uint8List(outLength);
        final secret = deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(scalar),
          output,
        );
        final summary = 'ok:${secret.asBytes[0]}';
        secret.dispose();
        return summary;
      } on KeyShareBindingError catch (e) {
        return 'bind:${e.kind.debugName}';
      } on ArgumentError {
        return 'arg';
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
      Uint8List.fromList([1]),
      Uint8List.fromList(List<int>.filled(32, 0x42)),
      Uint8List.fromList(List<int>.filled(48, 0xff)),
      Uint8List.fromList(List<int>.generate(64, (i) => (i * 5) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1806); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1806)),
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
