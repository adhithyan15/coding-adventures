/// Fuzz campaign for
/// `coding_adventures_http1_chunked_body_budget`, using the in-lane
/// `fuzz` package: hostile bytes choose limits and chunk-size
/// sequences, and the model asserts the budget only ever throws
/// [Http1ChunkedBodyBudgetError], stays deterministic, and keeps
/// its counters exact. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_chunked_body_budget/http1_chunked_body_budget.dart';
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
    final byteLimit = b() % 4 == 0 ? 9223372036854775807 : b() * 3;
    final countLimit = b() % 4 == 0 ? 9223372036854775807 : b() % 17;
    final sizes = [for (var i = 0; i < b() % 9; i++) b() % 64];
    if (b() % 3 == 0) {
      sizes.add(9223372036854775807);
    }
    cov.recordEdge(40 + (byteLimit + countLimit + sizes.length) % 32);

    String run() {
      var budget =
          Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(byteLimit, countLimit));
      var total = 0;
      var count = 0;
      for (final size in sizes) {
        try {
          budget = budget.advance(size);
        } on Http1ChunkedBodyBudgetError catch (e) {
          return 'ERR $e';
        }
        total += size;
        count++;
        // Counters stay exact mid-run (sizes are small here, so
        // no overflow is possible before the assertions).
        if (budget.decodedBodyBytes != total ||
            budget.nonTerminalChunkCount != count) {
          return 'DRIFT $total $count';
        }
      }
      return 'OK $budget';
    }

    final a = run();
    cov.recordEdge(a.startsWith('OK') ? 80 : 81);
    if (run() != a) {
      return OutcomeCrash('flaky-advance', ['determinism']);
    }
    if (a.startsWith('DRIFT')) {
      return OutcomeCrash('counter-drift', ['accounting']);
    }
    return const OutcomePass();
  } on Http1ChunkedBodyBudgetError {
    // Unreachable: run() catches every lane error. Any escape is
    // a real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([10, 2, 4, 6]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 667); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(667)),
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
