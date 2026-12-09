/// Fuzz campaign for `coding_adventures_tls13_key_share`
/// over the in-lane `fuzz` package: hostile shares and
/// capacities must only fail in declared channels and must
/// be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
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
    const wires = [0x001d, 0x0017, 0x0a0a, 0xffff];
    final entryCount = b() % 4;
    final entries = <ClientKeyShareEntry>[];
    var entryOutcome = 'ok';
    for (var i = 0; i < entryCount; i++) {
      final wire = wires[b() % wires.length];
      final keyLength = b() % 70;
      final key = Uint8List.fromList([for (var k = 0; k < keyLength; k++) b()]);
      try {
        entries.add(validateClientKeyShare(policy, wire, key));
      } on KeyShareError catch (e) {
        entryOutcome = 'entry:${e.kind.debugName}';
        break;
      }
    }
    final capacity = b() % 130;
    final output = Uint8List(capacity);
    // All stream reads happen here, never inside run(), so the
    // determinism check compares identical executions.
    final maxEntries = 1 + (b() % 2);
    final serverLength = b() % 70;
    final server = Uint8List.fromList([
      0x00,
      0x1d,
      (serverLength >> 8) & 0xff,
      serverLength & 0xff,
      for (var k = 0; k < serverLength; k++) b(),
    ]);

    String run() {
      if (entryOutcome != 'ok') return entryOutcome;
      try {
        final encoded = encodeClientKeyShares(entries, output);
        try {
          final decoded = decodeClientKeyShares(
            Uint8List.fromList(encoded.asBytes),
            policy,
            KeyShareLimits(maxEntries),
          );
          var checksum = decoded.length;
          for (final entry in decoded.entries) {
            checksum += entry.keyExchange.length;
            checksum += entry.selectedGroup.parameters.group.wireId;
          }
          // Server selection over the decoded offer.
          try {
            final selected = decodeServerKeyShare(server, policy, decoded);
            checksum += selected.keyExchange.length;
            return 'ok:$checksum';
          } on KeyShareError catch (e) {
            return 'server:${e.kind.debugName}';
          }
        } on KeyShareError catch (e) {
          return 'decode:${e.kind.debugName}';
        }
      } on KeyShareError catch (e) {
        return 'encode:${e.kind.debugName}';
      } on KeyShareLimitsError catch (e) {
        return 'limits:${e.kind.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-share', ['determinism']);
    }
    return const OutcomePass();
  } on PolicyError {
    return OutcomeCrash('raw-dep-error', ['wrapping']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0]),
      Uint8List.fromList([0, 0x24, 0, 0x1d]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1666); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1666)),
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
