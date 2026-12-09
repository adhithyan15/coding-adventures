/// Fuzz campaign for `coding_adventures_tls13_key_share_retry`
/// over the in-lane `fuzz` package: hostile retry evidence
/// must only fail in declared channels and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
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
    final policy = NamedGroupPolicy([
      NamedGroup.x25519,
      NamedGroup.secp256r1,
    ]);
    const wires = [0x001d, 0x0017, 0x0a0a];
    Uint8List supportedBytes() {
      final count = 1 + (b() % 2);
      final picked = <int>[];
      for (var i = 0; i < count; i++) {
        final w = wires[b() % wires.length];
        if (!picked.contains(w)) picked.add(w);
      }
      return Uint8List.fromList([
        0,
        picked.length * 2,
        for (final w in picked) ...[(w >> 8) & 0xff, w & 0xff],
      ]);
    }

    Uint8List sharesBytes() {
      final count = b() % 3;
      final body = <int>[];
      for (var i = 0; i < count; i++) {
        final w = wires[b() % wires.length];
        final keyLength = w == 0x001d
            ? 32
            : w == 0x0017
                ? 65
                : b() % 40;
        body.addAll([
          (w >> 8) & 0xff,
          w & 0xff,
          (keyLength >> 8) & 0xff,
          keyLength & 0xff,
          for (var k = 0; k < keyLength; k++) b(),
        ]);
      }
      return Uint8List.fromList([
        (body.length >> 8) & 0xff,
        body.length & 0xff,
        ...body,
      ]);
    }

    final retryBytes =
        Uint8List.fromList([for (var i = 0, n = b() % 4; i < n; i++) b()]);
    final supported = supportedBytes();
    final initial = sharesBytes();
    final retried = sharesBytes();
    final serverLength = b() % 70;
    final serverWire = wires[b() % wires.length];
    final serverBytes = Uint8List.fromList([
      (serverWire >> 8) & 0xff,
      serverWire & 0xff,
      (serverLength >> 8) & 0xff,
      serverLength & 0xff,
      for (var k = 0; k < serverLength; k++) b(),
    ]);

    String run() {
      try {
        final selection = bindRetrySelectedGroup(
          retryBytes,
          policy,
          decodeSupportedGroups(supported, NamedGroupListLimits(2)),
          decodeClientKeyShares(initial, policy, KeyShareLimits(2)),
        );
        final transition = bindRetriedClientKeyShare(
          selection,
          decodeClientKeyShares(retried, policy, KeyShareLimits(2)),
        );
        final bound = bindRetryServerKeyShare(transition, serverBytes, policy);
        // Touch every accessor so retention bugs crash
        // loudly instead of hiding.
        var checksum = bound.transition.retriedClientShares.length;
        checksum += bound.serverShare.keyExchange.length;
        checksum += bound.serverShare.selectedGroup.parameters.group.wireId;
        return 'ok:$checksum';
      } on RetryKeyShareError catch (e) {
        return 'retry:${e.debugName}';
      } on KeyShareError catch (e) {
        return 'share:${e.kind.debugName}';
      } on NamedGroupListError {
        return 'supported-list';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-retry', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0x1d]),
      Uint8List.fromList([0, 2, 0, 0x1d]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1676); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1676)),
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
