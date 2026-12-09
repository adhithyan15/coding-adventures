/// Fuzz campaign for `coding_adventures_vos_sched_rr` over
/// the in-lane `fuzz` package: hostile ghost op streams must
/// match the scan model, fail only in the declared channel,
/// and be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';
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

  (Pick, int, int) modelDispatch(int mask, int ptr) {
    final p = ptr & 7;
    for (var k = 0; k < 8; k++) {
      final t = (p + k) & 7;
      if (mask >> t & 1 == 1) {
        return (Pick.run(t), mask & ~(1 << t), (t + 1) & 7);
      }
    }
    return (Pick.idle, mask, ptr);
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      final Image image;
      try {
        image = Image(
          mask: b() % 3 == 0 ? b() - 200 : b(),
          ptr: b() % 3 == 0 ? b() - 200 : b(),
        );
      } on ArgumentError {
        return 'bad-image';
      }
      var current = image;
      var mask = image.mask;
      var ptr = image.ptr;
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
            final (want, wantMask, wantPtr) = modelDispatch(mask, ptr);
            if (got != want) {
              return 'MODEL-MISMATCH';
            }
            mask = wantMask;
            ptr = wantPtr;
            current = vosGhostDispatchImg(current);
            out.write('d$got;');
        }
        if (current != Image(mask: mask, ptr: ptr)) {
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
          Uint8List.fromList([74, 2, 0, 0, 2, 1, 2]),
          Uint8List.fromList(List.filled(10, 0xff)),
          Uint8List.fromList([255, 0, 2, 2, 2, 2, 2]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19507)),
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
