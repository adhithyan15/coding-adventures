/// Hostile-input fuzz campaign for the segment-tree lane over the
/// in-lane `fuzz` package: op scripts (queries/updates with hostile
/// indices) over small arrays, model-checked against a naive array.
/// Only [ArgumentError]/[RangeError] may escape (the reference asserts
/// on the same shapes); every accepted script must be deterministic.
/// Fixed seed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_segment_tree/segment_tree.dart';
import 'package:test/test.dart';

/// Runs one op script, returning observations (or 'ERR' markers).
String runScript(Uint8List input) {
  // First bytes size the array; the rest are ops.
  final size = input.isEmpty ? 0 : input[0] % 12;
  final model = List<int>.generate(size, (i) => (i * 31 + 7) % 201 - 100);
  final tree = SegmentTree.sumInts(model);
  final out = StringBuffer();
  out.write('n$size;');
  var i = 1;
  while (i < input.length) {
    final op = input[i] % 3;
    if (op == 0) {
      // Query with hostile bounds.
      if (i + 2 >= input.length) break;
      final l = input[i + 1] % 16 - 2;
      final r = input[i + 2] % 16 - 2;
      i += 3;
      try {
        final got = tree.query(l, r);
        // Model-check valid ranges.
        if (model.isNotEmpty && l <= r && r < model.length && l >= 0) {
          var want = 0;
          for (var k = l; k <= r; k++) {
            want += model[k];
          }
          if (got != want) return 'DIVERGE';
        }
        out.write('q$got;');
      } on RangeError {
        // First: RangeError extends ArgumentError in Dart.
        out.write('RE;');
      } on ArgumentError {
        out.write('AE;');
      }
    } else if (op == 1) {
      // Update with hostile index.
      if (i + 2 >= input.length) break;
      final idx = input[i + 1] % 16 - 2;
      final value = input[i + 2] - 128;
      i += 3;
      try {
        tree.update(idx, value);
        if (idx >= 0 && idx < model.length) model[idx] = value;
        out.write('u;');
      } on RangeError {
        out.write('RE;');
      }
    } else {
      // Read back.
      i += 1;
      out.write('a${tree.toArray().join(',')};');
    }
    covProbe(out.length);
  }
  return out.toString();
}

int _probeSink = 0;

/// Records pockets of schedule diversity for the coverage bitmap
/// without letting fingerprints diverge.
void covProbe(int n) {
  _probeSink = (_probeSink + n) & 0xFF;
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  cov.recordEdge(_probeSink % 64);
  try {
    final a = runScript(input);
    final b = runScript(input);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    if (a == 'DIVERGE') {
      return const OutcomeCrash('model-divergence', ['oracle-mismatch']);
    }
    cov.recordEdge(a.length % 64);
    return const OutcomePass();
  } catch (_) {
    // Only argument/range errors may escape, and those are caught
    // inside runScript; anything else is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['tree']);
  }
}

void main() {
  test('fuzz hostile op scripts fail closed and match the model', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([5, 0, 1, 3, 1, 2, 7, 0, 1, 3]),
      Uint8List.fromList([0, 0, 9, 9, 1, 0, 5]),
      Uint8List.fromList([3, 2, 2, 2, 0, 0, 2]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1111), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
