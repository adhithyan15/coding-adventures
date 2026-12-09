/// Fuzz campaign for
/// `coding_adventures_tls13_supported_versions` over the
/// in-lane `fuzz` package: hostile offers, capacities, and
/// selections must only fail in declared channels and must
/// be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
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
    var count = b() % 8;
    if (b() % 8 == 0) count = 120 + (b() % 16);
    const universe = [0x0302, 0x0303, 0x0304, 0x0305, 0x7a7a, 0xffff, 0];
    final versions = <int>[];
    for (var i = 0; i < count; i++) {
      var v = universe[b() % universe.length];
      if (b() % 16 == 0) v = (b() << 8) | b();
      if (b() % 32 == 0) v = -1 - b();
      versions.add(v);
    }
    final capacity = b() % 300;
    final selLen = b() % 5;
    final selection =
        Uint8List.fromList([for (var i = 0; i < selLen; i++) b()]);

    String run() {
      try {
        final offer = ClientVersionOffer(versions);
        final output = Uint8List(capacity);
        try {
          final encoded = offer.encode(output);
          try {
            final selected = offer.validateServerSelection(selection);
            return 'ok:$encoded:${selected.wireId}';
          } on VersionError catch (e) {
            return 'select:${e.debugName}';
          }
        } on VersionError catch (e) {
          return 'encode:${e.debugName}';
        }
      } on VersionError catch (e) {
        return 'construct:${e.debugName}';
      } on ArgumentError {
        return 'range';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-offer', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([3, 4]),
      Uint8List.fromList([1, 0x03, 0x04]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1636); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1636)),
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
