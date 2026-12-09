/// Fuzz campaign for `coding_adventures_vos_thread_contract`
/// over the in-lane `fuzz` package: hostile payload bytes must
/// only fail in the declared channel ([ArgumentError]) and must
/// be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';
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

  String run() {
    final mark = j;
    j = 0;
    try {
      final out = StringBuffer();
      final n = 1 + (b() % 8);
      for (var i = 0; i < n; i++) {
        cov.recordEdge(32 + (b() % 16));
        var v = (b() << 8) | b();
        if (b() % 2 == 0) {
          v = -v;
        }
        if (b() % 5 == 0) {
          v *= 1 << 20;
        }
        try {
          final r = b() % 2 == 0 ? Reply.created(v) : RunTarget.slot(v);
          out.write('${r.toString()}:${r.hashCode};');
        } on ArgumentError {
          out.write('reject;');
        }
        // Configs are total over any bit draw.
        final c = Config(
          high0: b() % 2 == 0,
          tag0: b() % 2 == 0,
          tag1: b() % 2 == 0,
        );
        out.write('${c.toString()}:${c == c};');
      }
      return out.toString();
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    return const OutcomePass();
  } on ArgumentError {
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile payloads stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3]),
          Uint8List.fromList([255, 255, 255, 255]),
          Uint8List.fromList([0, 2, 8, 255, 0, 1]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(18707)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
