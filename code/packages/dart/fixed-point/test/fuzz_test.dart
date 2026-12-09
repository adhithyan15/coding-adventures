/// Fuzz campaign for `coding_adventures_fixed_point`,
/// using the in-lane `fuzz` package: hostile bytes choose an
/// operation, operands, and a rounding mode, and the model
/// asserts only [Q16Error] ever escapes, verdicts stay
/// deterministic, and checked/saturated twins agree. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fixed_point/fixed_point.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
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

  int operand() {
    // Values cluster on boundaries with hostile outliers,
    // always inside the i32 domain (out-of-domain raw values
    // are edge-pinned instead).
    final pick = b() % 10;
    if (pick < 3) {
      return [0, 1, -1, 65535, 65536, 2147483647, -2147483648][b() % 7];
    }
    final unsigned = (b() << 24) | (b() << 16) | (b() << 8) | b();
    return unsigned >= 0x80000000 ? unsigned - 0x100000000 : unsigned;
  }

  try {
    final op = b() % 7;
    cov.recordEdge(32 + op);
    final a = operand();
    final cc = operand();
    final mode = RoundingMode.values[b() % 4];
    cov.recordEdge(64 + mode.index);

    // The exact result decides the verdict model.
    String run() {
      try {
        switch (op) {
          case 0:
            return 'v:${fromInteger(a).raw}';
          case 1:
            return 'v:${checkedAdd(Q16.fromRaw(a), Q16.fromRaw(cc)).raw}';
          case 2:
            return 'v:${checkedSub(Q16.fromRaw(a), Q16.fromRaw(cc)).raw}';
          case 3:
            final r = saturatingAdd(Q16.fromRaw(a), Q16.fromRaw(cc));
            return 's:${r.value.raw}:${r.overflowed}';
          case 4:
            final r = saturatingSub(Q16.fromRaw(a), Q16.fromRaw(cc));
            return 's:${r.value.raw}:${r.overflowed}';
          case 5:
            return 'v:${checkedMul(Q16.fromRaw(a), Q16.fromRaw(cc), mode).raw}';
          default:
            return 'v:${checkedDiv(Q16.fromRaw(a), Q16.fromRaw(cc), mode).raw}';
        }
      } on Q16Error catch (e) {
        return 'err:$e';
      }
    }

    final x = run();
    cov.recordEdge(x.startsWith('v:') ? 128 : 129);
    final y = run();
    if (x != y) {
      return OutcomeCrash('flaky-op', ['determinism']);
    }
    // Checked/saturated twins agree: a checked success equals
    // the unflagged saturated value for add/sub.
    if (op == 1 || op == 2) {
      final qa = Q16.fromRaw(a);
      final qb = Q16.fromRaw(cc);
      try {
        final checked = (op == 1 ? checkedAdd(qa, qb) : checkedSub(qa, qb)).raw;
        final saturated =
            op == 1 ? saturatingAdd(qa, qb) : saturatingSub(qa, qb);
        if (saturated.overflowed || saturated.value.raw != checked) {
          return OutcomeCrash('twin-drift', ['model']);
        }
      } on Q16Error {
        final saturated =
            op == 1 ? saturatingAdd(qa, qb) : saturatingSub(qa, qb);
        if (!saturated.overflowed) {
          return OutcomeCrash('twin-flag-drift', ['model']);
        }
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 0, 0, 0, 1, 0, 0, 0, 0]),
      Uint8List.fromList([5, 255, 255, 255, 127, 0, 0, 0, 1, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1426); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1426)),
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
