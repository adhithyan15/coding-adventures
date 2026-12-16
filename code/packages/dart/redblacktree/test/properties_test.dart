/// Seeded properties for `coding_adventures_redblacktree`, on the
/// in-lane `pbt` engine: sorted/kth/min-max/pred-succ agreement
/// with a sorted-list model on arbitrary op sequences (missing
/// deletes included — values and sizes stay exact), validity
/// whenever every delete hits, and persistence — all fixed-seed.
///
/// NOTE: every property skips deletes of absent values, in
/// lockstep, on both the tree and the model. A missing delete
/// keeps the set but can break the invariants AND lose keys on
/// later operations — on the Rust side too (verified quirk,
/// pinned in `edge/no-ops-and-persistence`; the differential
/// covers missing deletes by exact comparison instead).
library;

import 'dart:io';

import 'package:coding_adventures_redblacktree/redblacktree.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Operation: true = insert, false = delete.
typedef Op = (bool, int);

Gen<Op> genOp() => Gen.tuple2(
      Gen.u8().map((b) => b % 2 == 0),
      Gen.integer(BigInt.from(-8), BigInt.from(24)).map((b) => b.toInt()),
    );

/// Run [ops] on a tree and a model set in lockstep, skipping
/// deletes of absent values on both sides (see the header
/// note). Returns the tree and the sorted model.
(RBTree<int>, List<int>) runBoth(List<Op> ops) {
  var tree = RBTree<int>.empty();
  final set = <int>{};
  for (final op in ops) {
    if (op.$1) {
      tree = tree.insert(op.$2);
      set.add(op.$2);
    } else if (set.contains(op.$2)) {
      tree = tree.delete(op.$2);
      set.remove(op.$2);
    }
  }
  return (tree, set.toList()..sort());
}

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/sorted-model', (_) {
      assertProperty(
        Gen.list(0, 30, genOp()),
        (ops) {
          final (tree, model) = runBoth(ops);
          return listsEqual(tree.toSortedArray(), model);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22301)),
      );
      return const Pass();
    })
    ..add('props/valid-when-deletes-hit', (_) {
      assertProperty(
        Gen.list(0, 30, genOp()),
        (ops) {
          // Lockstep run, asserting validity after every prefix
          // (missing deletes are skipped on both sides).
          var tree = RBTree<int>.empty();
          final live = <int>{};
          for (final op in ops) {
            if (op.$1) {
              tree = tree.insert(op.$2);
              live.add(op.$2);
            } else if (live.remove(op.$2)) {
              tree = tree.delete(op.$2);
            }
            if (!tree.isValidRb()) return false;
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22302)),
      );
      return const Pass();
    })
    ..add('props/kth-model', (_) {
      assertProperty(
        Gen.list(0, 25, genOp()),
        (ops) {
          final (tree, model) = runBoth(ops);
          if (tree.kthSmallest(0) != null) return false;
          for (var k = 1; k <= model.length; k++) {
            if (tree.kthSmallest(k) != model[k - 1]) return false;
          }
          if (tree.kthSmallest(model.length + 1) != null) {
            return false;
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22303)),
      );
      return const Pass();
    })
    ..add('props/pred-succ-model', (_) {
      int? modelPred(List<int> sorted, int v) {
        int? best;
        for (final x in sorted) {
          if (x < v) best = x;
        }
        return best;
      }

      int? modelSucc(List<int> sorted, int v) {
        for (final x in sorted) {
          if (x > v) return x;
        }
        return null;
      }

      assertProperty(
        Gen.tuple2(
            Gen.list(0, 25, genOp()),
            Gen.list(
                0,
                8,
                Gen.integer(BigInt.from(-10), BigInt.from(26))
                    .map((b) => b.toInt()))),
        (t) {
          final (tree, model) = runBoth(t.$1);
          for (final probe in t.$2) {
            if (tree.predecessor(probe) != modelPred(model, probe)) {
              return false;
            }
            if (tree.successor(probe) != modelSucc(model, probe)) {
              return false;
            }
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22304)),
      );
      return const Pass();
    })
    ..add('props/persistence', (_) {
      String dump(RBTree<int> t) {
        String shape(RBNode<int>? n) {
          if (n == null) return '.';
          final c = n.color == Color.red ? 'R' : 'B';
          return '${n.value}($c,${shape(n.left)},${shape(n.right)})';
        }

        return shape(t.root());
      }

      assertProperty(
        Gen.tuple2(Gen.list(0, 25, genOp()), genOp()),
        (t) {
          final (before, _) = runBoth(t.$1);
          final shapeBefore = dump(before);
          final sortedBefore = before.toSortedArray();
          final (after, model) = runBoth([...t.$1, t.$2]);
          // The receiver is untouched (shape and values).
          if (dump(before) != shapeBefore) return false;
          if (!listsEqual(before.toSortedArray(), sortedBefore)) {
            return false;
          }
          // The result matches the model.
          return listsEqual(after.toSortedArray(), model);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22305)),
      );
      return const Pass();
    })
    ..add('props/min-max-model', (_) {
      assertProperty(
        Gen.list(0, 25, genOp()),
        (ops) {
          final (tree, model) = runBoth(ops);
          if (model.isEmpty) {
            return tree.minValue() == null && tree.maxValue() == null;
          }
          return tree.minValue() == model.first &&
              tree.maxValue() == model.last;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22306)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
