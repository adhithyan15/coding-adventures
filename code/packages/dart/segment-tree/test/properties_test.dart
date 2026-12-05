/// Property tests for the segment-tree lane over the in-lane `pbt`
/// package: every query matches a naive fold, updates track a model
/// array, and builds are deterministic. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_segment_tree/segment_tree.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<List<int>> intArray(int maxLen, int bound) => Gen((rng) {
      final len = rng.bounded(maxLen + 1);
      return [
        for (var i = 0; i < len; i++)
          Gen.integer(BigInt.from(-bound), BigInt.from(bound))
              .sample(rng)
              .toInt(),
      ];
    });

int naiveSum(List<int> a, int l, int r) {
  var s = 0;
  for (var i = l; i <= r; i++) {
    s += a[i];
  }
  return s;
}

int naiveMin(List<int> a, int l, int r) {
  var m = a[l];
  for (var i = l + 1; i <= r; i++) {
    if (a[i] < m) m = a[i];
  }
  return m;
}

int naiveMax(List<int> a, int l, int r) {
  var m = a[l];
  for (var i = l + 1; i <= r; i++) {
    if (a[i] > m) m = a[i];
  }
  return m;
}

void main() {
  group('properties', () {
    test('sum queries match naive fold', () {
      check(
        'sum-oracle',
        checkProperty<List<int>>(
          BigInt.from(1001),
          PbtOptions(numTests: 300, seed: BigInt.from(1001)),
          (rng) => intArray(30, 1000).sample(rng),
          (values) {
            if (values.isEmpty) return true;
            final tree = SegmentTree.sumInts(values);
            // Exhaust all ranges (small arrays: cheap and total).
            for (var l = 0; l < values.length; l++) {
              for (var r = l; r < values.length; r++) {
                if (tree.query(l, r) != naiveSum(values, l, r)) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('min and max queries match naive fold', () {
      check(
        'minmax-oracle',
        checkProperty<List<int>>(
          BigInt.from(1002),
          PbtOptions(numTests: 300, seed: BigInt.from(1002)),
          (rng) => intArray(30, 1000).sample(rng),
          (values) {
            if (values.isEmpty) return true;
            final minTree = SegmentTree.minInts(values);
            final maxTree = SegmentTree.maxInts(values);
            for (var l = 0; l < values.length; l++) {
              for (var r = l; r < values.length; r++) {
                if (minTree.query(l, r) != naiveMin(values, l, r)) {
                  return false;
                }
                if (maxTree.query(l, r) != naiveMax(values, l, r)) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('updates track the model array', () {
      check(
        'update-model',
        checkProperty<List<int>>(
          BigInt.from(1003),
          PbtOptions(numTests: 200, seed: BigInt.from(1003)),
          (rng) => intArray(20, 500).sample(rng),
          (values) {
            final model = List<int>.of(values);
            final tree = SegmentTree.sumInts(values);
            // Deterministic script derived from the values.
            var k = 0;
            for (var i = 0; i < model.length * 2; i++) {
              final idx = model.isEmpty ? 0 : (i * 7 + 3) % model.length;
              final value = (i * 13 + k) % 1000 - 500;
              if (model.isNotEmpty) {
                model[idx] = value;
                tree.update(idx, value);
              }
              final got = tree.toArray();
              if (got.length != model.length) return false;
              for (var j = 0; j < model.length; j++) {
                if (got[j] != model[j]) return false;
              }
              if (model.isNotEmpty) {
                final l = (i * 5) % model.length;
                final r = l + ((i * 11) % (model.length - l));
                if (tree.query(l, r) != naiveSum(model, l, r)) {
                  return false;
                }
              }
              k++;
            }
            return true;
          },
        ),
      );
    });

    test('builds are deterministic', () {
      check(
        'build-det',
        checkProperty<List<int>>(
          BigInt.from(1004),
          PbtOptions(numTests: 200, seed: BigInt.from(1004)),
          (rng) => intArray(30, 1000).sample(rng),
          (values) {
            final a = SegmentTree.sumInts(values);
            final b = SegmentTree.sumInts(values);
            final ta = a.toArray();
            final tb = b.toArray();
            if (ta.length != tb.length) return false;
            for (var i = 0; i < ta.length; i++) {
              if (ta[i] != tb[i]) return false;
            }
            if (values.isEmpty) return true;
            return a.query(0, values.length - 1) ==
                b.query(0, values.length - 1);
          },
        ),
      );
    });
  });
}
