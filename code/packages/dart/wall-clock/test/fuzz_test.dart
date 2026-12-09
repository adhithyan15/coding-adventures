/// Fuzz campaign for `coding_adventures_wall_clock`, using the
/// in-lane `fuzz` package: hostile bytes build instants, steps,
/// and clock sequences, and the model asserts arithmetic
/// totality (no throws), determinism, and progression shape.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_wall_clock/wall_clock.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

double _num(int b1, int b2) => ((b1 - 128) * 257 + (b2 - 128)).toDouble() / 3.0;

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
    final base = _num(b(), b());
    final delta = _num(b(), b());
    final step = _num(b(), b());
    final n = 1 + b() % 10;
    cov.recordEdge(40 + (n + j) % 32);

    // Arithmetic round-trip (bitwise: same ops, same order).
    final a = Instant.fromSecs(base);
    if (a.addSecs(delta).durationSince(a) != (base + delta) - base) {
      return OutcomeCrash('arith-drift', ['instant']);
    }
    if (a.addSecs(delta).secondsSinceEpoch != base + delta) {
      return OutcomeCrash('add-drift', ['instant']);
    }

    // Advancing progression matches repeated addition exactly.
    final clock = AdvancingClock(a, step);
    final seq = [for (var i = 0; i < n; i++) clock.now()];
    var expected = base;
    for (var i = 0; i < n; i++) {
      if (seq[i].secondsSinceEpoch != expected) {
        return OutcomeCrash('progression-drift', ['advancing']);
      }
      expected += step;
    }

    // Fixed clock constant; ordering consistent.
    final fixed = FixedClock(a);
    for (var i = 0; i < n; i++) {
      if (fixed.now() != a) {
        return OutcomeCrash('fixed-drift', ['fixed']);
      }
    }
    final c = a.compareTo(Instant.fromSecs(base + delta));
    final d = base - (base + delta);
    if ((c < 0) != (d < 0) || (c == 0) != (d == 0)) {
      return OutcomeCrash('order-drift', ['compare']);
    }
    cov.recordEdge(80 + (c + 2) % 64);
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 674); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(674)),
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
