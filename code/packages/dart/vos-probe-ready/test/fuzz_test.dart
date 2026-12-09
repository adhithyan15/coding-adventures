/// Fuzz campaign for `coding_adventures_vos_probe_ready`
/// over the in-lane `fuzz` package: hostile masks and ids must
/// match the bit models, fail only in the declared channel,
/// and be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';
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
      final n = 1 + (b() % 12);
      for (var i = 0; i < n; i++) {
        cov.recordEdge(32 + (b() % 16));
        // Hostile masks/ids: bytes, boundary-adjacent, wide, negative.
        final mask = switch (b() % 5) {
          0 => b(),
          1 => (b() << 8) | b(),
          2 => 255 + (b() % 3) - 1,
          3 => (1 << (b() % 24)) + b(),
          _ => -(b() % 4),
        };
        final id = switch (b() % 4) {
          0 => b() % 12,
          1 => b(),
          2 => 8 + (b() % 3) - 1,
          _ => -(b() % 4),
        };
        final which = b() % 3;
        try {
          final got = which == 0
              ? insert8(mask, id)
              : which == 1
                  ? insert10(mask, id)
                  : pick8(mask);
          // In-band results must match the plain model.
          final ok = which == 0
              ? got == (id < 8 ? mask | (1 << id) : mask)
              : which == 1
                  ? got == (id < 10 ? mask | (1 << id) : mask)
                  : got ==
                      (() {
                        for (var k = 7; k >= 0; k--) {
                          if (mask >> k & 1 == 1) {
                            return k;
                          }
                        }
                        return 255;
                      })();
          if (!ok) {
            return 'MODEL-MISMATCH';
          }
          out.write('$which:$got;');
        } on ArgumentError {
          out.write('reject;');
        }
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
    if (a == 'MODEL-MISMATCH') {
      return const OutcomeCrash('model-mismatch', ['model']);
    }
    return const OutcomePass();
  } on ArgumentError {
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile masks and ids match the models', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 8, 255, 10, 7, 9]),
          Uint8List.fromList(List.filled(8, 0xff)),
          Uint8List.fromList([1, 2, 4, 8, 16, 32]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19607)),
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
