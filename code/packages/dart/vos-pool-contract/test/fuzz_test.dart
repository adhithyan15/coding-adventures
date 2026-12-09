/// Fuzz campaign for `coding_adventures_vos_pool_contract`
/// over the in-lane `fuzz` package: hostile id bytes must only
/// fail in the declared channel ([ArgumentError]) and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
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
        // Signed hostile ids: byte pairs as sign + magnitude,
        // plus wide values from quads.
        final wide = b() % 3 == 0;
        var v = b();
        if (wide) {
          v = (v << 24) | (b() << 16) | (b() << 8) | b();
          if (v & 0x80000000 != 0) {
            v -= 0x100000000;
          }
        } else if (b() % 2 == 0) {
          v = -v;
        }
        try {
          final a = Alloc.id(v);
          out.write('${a.toString()}:${a.hashCode};');
        } on ArgumentError {
          out.write('reject;');
        }
        // Free units are total over any id rendering.
        final f = [Free.freed, Free.unchanged, Free.outOfRange][b() % 3];
        out.write('${f.toString()}:${f == Free.freed};');
      }
      return out.toString();
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    // Reset the cursor: run() restores it, so the twin agrees.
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
    test('hostile ids stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3]),
          Uint8List.fromList([255, 255, 255, 255]),
          Uint8List.fromList([0, 128, 255, 0, 1, 254]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(18607)),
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
