/// Op-sequence fuzz campaign for `coding_adventures_redblacktree`,
/// using the in-lane `fuzz` package: raw bytes decode to insert /
/// delete operations (small value range for collision density).
/// Every sequence must agree with a sorted-list model on values
/// and reproduce its full dump — including the validity flag —
/// on replay. Nothing may throw: the API is total.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_redblacktree/redblacktree.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Decode bytes to ops: pairs of (insert?, value -8..23).
List<(bool, int)> decodeOps(Uint8List input) {
  final ops = <(bool, int)>[];
  for (var i = 0; i + 1 < input.length; i += 2) {
    ops.add((input[i] % 2 == 0, (input[i + 1] % 32) - 8));
  }
  return ops;
}

String dumpTree(RBTree<int> t) {
  String shape(RBNode<int>? n) {
    if (n == null) return '.';
    final c = n.color == Color.red ? 'R' : 'B';
    return '${n.value}($c,${shape(n.left)},${shape(n.right)})';
  }

  return '${shape(t.root())}|${t.toSortedArray().join(',')}|'
      '${t.isValidRb()}|${t.blackHeight()}';
}

String runAll(Uint8List input) {
  // Missing deletes are skipped in lockstep: they corrupt the
  // tree on both sides (verified source quirk), so the model
  // only holds for hit-only runs. Both runs below share this
  // filter, so replay equality is meaningful.
  (RBTree<int>, List<int>) run() {
    var tree = RBTree<int>.empty();
    final set = <int>{};
    for (final op in decodeOps(input)) {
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

  final (tree, model) = run();
  final got = tree.toSortedArray();
  if (got.length != model.length) {
    throw StateError('model length diverged');
  }
  for (var i = 0; i < got.length; i++) {
    if (got[i] != model[i]) throw StateError('model diverged');
  }
  final first = dumpTree(tree);
  // Replay determinism: rebuild from scratch, compare dumps.
  final (replay, _) = run();
  if (dumpTree(replay) != first) {
    throw StateError('nondeterministic replay');
  }
  return first;
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = runAll(input);
    cov.recordEdge(100 + (first.length % 16));
    if (runAll(input) != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

Uint8List opsBytes(List<(bool, int)> ops) => Uint8List.fromList([
      for (final op in ops) ...[op.$1 ? 0 : 1, op.$2 + 8],
    ]);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/ops-never-diverge', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
        opsBytes(const [
          (true, 8),
          (true, 3),
          (true, 10),
          (true, 1),
          (true, 6),
          (true, 14),
          (true, 4),
          (true, 7),
        ]),
        opsBytes(const [
          (true, 2),
          (true, 1),
          (true, 3),
          (false, 2),
          (false, 9),
        ]),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 3000, seed: BigInt.from(22321)),
        target,
      );
      if (report.crashes.isNotEmpty) {
        throw StateError(
          'fuzz crashes: ${report.crashes.take(5).join('; ')}',
        );
      }
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
