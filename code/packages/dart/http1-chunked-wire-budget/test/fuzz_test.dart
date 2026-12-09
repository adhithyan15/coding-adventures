/// Fuzz campaign for `coding_adventures_http1_chunked_wire_budget`,
/// using the in-lane `fuzz` package: hostile bytes frame limits
/// and advance segments, and the model asserts folding only ever
/// throws [Http1ChunkedWireBudgetError], stays deterministic, and
/// matches the sequential accounting model. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_http1_chunked_wire_budget/http1_chunked_wire_budget.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  final limit = input.length < 2 ? 0 : (input[0] << 8) | input[1];
  try {
    var budget = Http1ChunkedWireBudget(Http1ChunkedWireLimit(limit));
    for (var index = 2; index < input.length; index++) {
      budget = budget.advance(input[index]);
    }
    return budget;
  } on Http1ChunkedWireBudgetError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is Http1ChunkedWireBudget ? 80 : 81);
    final b = _run(input);
    if (a != b) {
      return OutcomeCrash('flaky-fold', ['determinism']);
    }
    if (a is Http1ChunkedWireBudget) {
      // Accepted folds conserve the limit exactly.
      if (a.accountedWireBytes < 0 ||
          a.remainingWireBytes < 0 ||
          a.accountedWireBytes + a.remainingWireBytes !=
              a.limit.maximumWireBytes) {
        return OutcomeCrash('bad-fold', ['decode']);
      }
    } else if (a is Http1ChunkedWireBudgetError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on Http1ChunkedWireBudgetError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x00, 0x0c, 0x05, 0x07]),
      Uint8List.fromList([0x00, 0x00, 0x01]),
      Uint8List.fromList([0x00, 0x01, 0x00]),
      Uint8List.fromList([0x00, 0x05, 0x03, 0x03]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 693); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(693)),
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
