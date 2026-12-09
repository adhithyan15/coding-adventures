/// Fuzz campaign for `coding_adventures_manchester_baby_simulator`
/// over the in-lane `fuzz` package: hostile programs, origins,
/// and bounds must only fail in declared channels (a raw error
/// would be a crash) and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';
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
    final programLength = b() % 140;
    final program = Uint8List.fromList(
      [for (var i = 0; i < programLength; i++) b()],
    );
    // Signed origins and bounds probe the unrepresentable
    // channels too.
    final origin = (b() % 40) - 4;
    final maxSteps = (b() % 300) - 10;
    final mode = b() % 3;

    String run() {
      try {
        final simulator = BabySimulator();
        if (mode == 0) {
          final loaded = simulator.load(
            Uint8List.fromList(program),
            origin,
          );
          return 'load:$loaded:${simulator.getState().accumulator}';
        }
        if (mode == 1) {
          simulator.load(Uint8List.fromList(program), 0);
          final trace = simulator.step();
          return 'step:${trace.mnemonic}:${trace.pcAfter}';
        }
        final result = simulator.execute(
          Uint8List.fromList(program),
          maxSteps,
        );
        return 'ok:${result.steps}:${result.finalState.accumulator}:${result.finalState.ci}';
      } on BabyError catch (e) {
        return 'baby:${e.debugName}';
      } on ArgumentError {
        return 'arg';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-sim', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1]),
      Uint8List.fromList([0x00, 0xe0, 0x00, 0x00]),
      Uint8List.fromList(List<int>.filled(32, 0x42)),
      Uint8List.fromList(List<int>.generate(64, (i) => (i * 5) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1846); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1846)),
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
