/// Fuzz campaign for `coding_adventures_treap` over the in-lane
/// `fuzz` package: hostile op scripts (explicit, drawn, and
/// missing keys; hostile doubles; splits and merges) must never
/// throw — treap operations are total — and must keep every live
/// tree valid.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_treap/treap.dart';
import 'package:test/test.dart';

double _priority(int Function() byte) {
  switch (byte() % 14) {
    case 0:
      return 0.0;
    case 1:
      return 0.5;
    case 2:
      return 1.0;
    case 3:
      return -0.0;
    case 4:
      return double.infinity;
    case 5:
      return double.negativeInfinity;
    case 6:
      return 0.75;
    case 7:
      return 5e-324;
    case 8:
      return 1.7976931348623157e308;
    default:
      return (byte() % 200) / 100.0 - 0.5;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var cursor = 0;
  int byte() => input[(cursor++) % input.length];
  var live = <Treap<int>>[Treap<int>()];
  final ops = 1 + byte() % 40;
  for (var i = 0; i < ops; i++) {
    final which = byte() % live.length;
    final key = byte() % 16;
    switch (byte() % 6) {
      case 0:
        live[which] = live[which].insert(key, _priority(byte));
      case 1:
        live[which] = live[which].insert(key);
      case 2:
        live[which] = live[which].delete(key);
      case 3:
        if (live.length < 4) {
          final (left, right) = live[which].split(key);
          live = [...live, left, right];
        }
      case 4:
        if (live.length >= 2) {
          final other = byte() % live.length;
          if (other != which) {
            // Merge needs partitioned inputs; anything else is a
            // contract violation with undefined output.
            final a = live[which];
            final b = live[other];
            final maxA = a.maxKey();
            final minB = b.minKey();
            final maxB = b.maxKey();
            final minA = a.minKey();
            if (maxA == null || minB == null || maxA < minB) {
              live = [Treap.merge(a, b)];
            } else if (maxB == null || minA == null || maxB < minA) {
              live = [Treap.merge(b, a)];
            }
          }
        }
      default:
        // Queries: exercise every read path on live trees.
        final tree = live[which];
        tree.contains(key);
        tree.search(key);
        tree.minKey();
        tree.maxKey();
        tree.predecessor(key);
        tree.successor(key);
        tree.kthSmallest(byte() % (tree.size() + 2));
        tree.toSortedArray();
        tree.height();
    }
    for (final tree in live) {
      if (!tree.isValidTreap()) {
        return const OutcomeCrash('invalid-treap', ['validity']);
      }
    }
  }
  cov.recordEdge(live.length % 32);
  return const OutcomePass();
}

void main() {
  group('fuzz', () {
    test('hostile op scripts stay total and valid', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5]),
          Uint8List.fromList(List.filled(24, 7)),
          Uint8List.fromList([255, 0, 127, 34, 92, 10, 200, 40]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20507)),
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
