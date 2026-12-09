/// Fuzz campaign for `coding_adventures_vos_pool_any` over
/// the in-lane `fuzz` package: hostile ghost op streams must
/// match the oracle model, fail only in the declared channel,
/// and be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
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

  int? lowest(int mask) {
    for (var id = 0; id < 8; id++) {
      if (mask & (1 << id) != 0) {
        return id;
      }
    }
    return null;
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      // Hostile image bytes probe the u8 band.
      final Image image;
      try {
        image = Image(
          mask: b() % 3 == 0 ? b() - 200 : b(),
          lastchoice: b() % 3 == 0 ? b() - 200 : b(),
        );
      } on ArgumentError {
        return 'bad-image';
      }
      var current = image;
      var mask = image.mask;
      final oracle = image.lastchoice;
      final out = StringBuffer();
      final ops = 1 + (b() % 24);
      for (var i = 0; i < ops; i++) {
        cov.recordEdge(32 + (b() % 16));
        if (b() % 2 == 0) {
          final got = vosGhostAllocOut(current);
          final int? want;
          if (mask == 0) {
            want = null;
          } else if (oracle < 8 && mask & (1 << oracle) != 0) {
            want = oracle;
          } else {
            want = lowest(mask);
          }
          if (want == null ? got != Alloc.empty : got != Alloc.id(want)) {
            return 'MODEL-MISMATCH';
          }
          if (want != null) {
            mask &= ~(1 << want);
          }
          current = vosGhostAllocImg(current);
          out.write('a$got;');
        } else {
          final raw = (b() << 8) | b();
          final id = b() % 2 == 0 ? raw : raw - 65536;
          final got = vosGhostFreeOut(current, id);
          final Free want;
          if (id < 0 || id >= 8) {
            want = Free.outOfRange;
          } else if (mask & (1 << id) != 0) {
            want = Free.unchanged;
          } else {
            want = Free.freed;
            mask |= 1 << id;
          }
          if (got != want) {
            return 'MODEL-MISMATCH';
          }
          current = vosGhostFreeImg(current, id);
          out.write('f$got;');
        }
        if (current != Image(mask: mask, lastchoice: oracle)) {
          return 'MODEL-MISMATCH';
        }
      }
      out.write(current.toString());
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
    test('hostile ghost streams match the model', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([255, 5, 0, 0, 0, 1, 3]),
          Uint8List.fromList(List.filled(10, 0xff)),
          Uint8List.fromList([0, 200, 1, 2, 3, 4, 5]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19207)),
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
