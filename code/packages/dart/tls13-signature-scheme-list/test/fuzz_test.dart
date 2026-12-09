/// Fuzz campaign for
/// `coding_adventures_tls13_signature_scheme_list`, using the
/// in-lane `fuzz` package: hostile bytes choose extension data,
/// ceilings, indices, and membership probes, and the model
/// asserts decoding only ever throws [SignatureSchemeListError],
/// stays deterministic, keeps accessors total, and keeps
/// iterators exact-size and fused. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_signature_scheme_list/tls13_signature_scheme_list.dart';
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
    final dataLen = b() % 70;
    final data = Uint8List.fromList([for (var i = 0; i < dataLen; i++) b()]);
    final max = switch (b() % 6) {
      0 => 0,
      1 => 1,
      2 => b() % 40,
      3 => maxSignatureSchemeCount,
      4 => maxSignatureSchemeCount + 1,
      _ => 1 + (b() % 64),
    };
    final probeIndex = (b() | (b() << 8)) % 80;
    final probeScheme = (b() << 8) | b();
    cov.recordEdge(32 + (dataLen % 32));
    cov.recordEdge(64 + (max % 32));

    String run() {
      try {
        final limits = SignatureSchemeListLimits(max);
        final list = decodeSignatureSchemeList(data, limits);
        final collected = <int>[];
        final schemes = list.iter();
        final lengths = <int>[schemes.length];
        while (schemes.moveNext()) {
          collected.add(schemes.current);
          lengths.add(schemes.length);
        }
        // Fused: further steps stay exhausted.
        if (schemes.moveNext()) {
          throw StateError('unfused iterator');
        }
        // Exact-size: lengths count down from the list length.
        for (var i = 0; i < lengths.length; i++) {
          if (lengths[i] != collected.length - i) {
            throw StateError('inexact iterator');
          }
        }
        // Accessors agree with the collected order.
        for (var i = 0; i < collected.length; i++) {
          if (list.get(i) != collected[i] || !list.contains(collected[i])) {
            throw StateError('accessor drift');
          }
        }
        if (list.get(collected.length) != null ||
            list.length != collected.length ||
            list.isEmpty) {
          throw StateError('length drift');
        }
        return 'ok:$collected:${list.get(probeIndex)}:'
            '${list.contains(probeScheme)}:$list:${list.iter()}';
      } on SignatureSchemeListError catch (e) {
        return e.toString();
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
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
      Uint8List.fromList(
          [0, 8, 0x08, 0x04, 0x7a, 0x7a, 0xfe, 0x00, 0x08, 0x07]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(16, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList([0, 4, 0xaa, 0xbb, 0xcc, 0xdd]),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1146); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1146)),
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
