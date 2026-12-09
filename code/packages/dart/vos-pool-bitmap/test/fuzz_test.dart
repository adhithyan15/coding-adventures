/// Fuzz campaign for `coding_adventures_vos_pool_bitmap`
/// over the in-lane `fuzz` package: hostile op streams must
/// match the mask model, fail only in the declared channel,
/// and be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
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
      final pool = BitmapPool();
      var bitmap = pool.init();
      var mask = 0xff;
      final out = StringBuffer();
      final ops = 1 + (b() % 24);
      for (var i = 0; i < ops; i++) {
        cov.recordEdge(32 + (b() % 16));
        switch (b() % 4) {
          case 0:
            final (result, next) = pool.alloc(bitmap);
            final want = lowest(mask);
            final ok =
                want == null ? result == Alloc.empty : result == Alloc.id(want);
            if (!ok) {
              return 'MODEL-MISMATCH';
            }
            if (want != null) {
              mask &= ~(1 << want);
            }
            bitmap = next;
            out.write('a$result;');
          case 1:
            // Signed hostile ids plus the full byte band.
            final raw = (b() << 8) | b();
            final id = b() % 2 == 0 ? raw : raw - 65536;
            final (result, next) = pool.free(bitmap, id);
            final Free want;
            if (id < 0 || id >= 8) {
              want = Free.outOfRange;
            } else if (mask & (1 << id) != 0) {
              want = Free.unchanged;
            } else {
              want = Free.freed;
              mask |= 1 << id;
            }
            if (result != want) {
              return 'MODEL-MISMATCH';
            }
            bitmap = next;
            out.write('f$result;');
          case 2:
            // Ghost image construction probes the u8 band.
            final v = (b() % 3 == 0) ? b() - 200 : b();
            try {
              final image = Image(freeMask: v);
              out.write('g${vosGhostAllocOut(image)};');
            } on ArgumentError {
              out.write('reject;');
            }
          default:
            out.write('d${bitmap.toString()};');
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
    test('hostile op streams match the model', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 0, 0, 1, 1, 1, 0, 0]),
          Uint8List.fromList(List.filled(10, 0xff)),
          Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19107)),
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
