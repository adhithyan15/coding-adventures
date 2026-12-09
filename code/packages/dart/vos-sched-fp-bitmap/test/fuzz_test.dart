/// Fuzz campaign for `coding_adventures_vos_sched_fp_bitmap`
/// over the in-lane `fuzz` package: hostile op streams must
/// match the mask model, fail only in the declared channel,
/// and be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';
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

  int? highest(int mask) {
    for (var t = 7; t >= 0; t--) {
      if (mask & (1 << t) != 0) {
        return t;
      }
    }
    return null;
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      final Image image;
      try {
        image = Image(mask: b() % 3 == 0 ? b() - 200 : b());
      } on ArgumentError {
        return 'bad-image';
      }
      var current = image;
      var mask = image.mask;
      final out = StringBuffer();
      final ops = 1 + (b() % 24);
      for (var i = 0; i < ops; i++) {
        cov.recordEdge(32 + (b() % 16));
        final raw = (b() << 8) | b();
        final id = b() % 2 == 0 ? raw : raw - 65536;
        switch (b() % 3) {
          case 0:
            final got = vosGhostInsertOut(current, id);
            final Upd want;
            if (id < 0 || id >= 8) {
              want = Upd.outOfRange;
            } else if (mask & (1 << id) != 0) {
              want = Upd.unchanged;
            } else {
              want = Upd.changed;
              mask |= 1 << id;
            }
            if (got != want) {
              return 'MODEL-MISMATCH';
            }
            current = vosGhostInsertImg(current, id);
            out.write('i$got;');
          case 1:
            final got = vosGhostRemoveOut(current, id);
            final Upd want;
            if (id < 0 || id >= 8) {
              want = Upd.outOfRange;
            } else if (mask & (1 << id) == 0) {
              want = Upd.unchanged;
            } else {
              want = Upd.changed;
              mask &= ~(1 << id);
            }
            if (got != want) {
              return 'MODEL-MISMATCH';
            }
            current = vosGhostRemoveImg(current, id);
            out.write('r$got;');
          default:
            final got = vosGhostDispatchOut(current);
            final want = highest(mask);
            if (want == null ? got != Pick.idle : got != Pick.run(want)) {
              return 'MODEL-MISMATCH';
            }
            if (want != null) {
              mask &= ~(1 << want);
            }
            current = vosGhostDispatchImg(current);
            out.write('d$got;');
        }
        if (current != Image(mask: mask)) {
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
    test('hostile op streams match the model', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([181, 0, 0, 1, 2, 1, 2]),
          Uint8List.fromList(List.filled(10, 0xff)),
          Uint8List.fromList([0, 1, 2, 3, 4, 5, 6, 7]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19307)),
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
