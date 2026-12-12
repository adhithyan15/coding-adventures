// Tests for coding_adventures_avl_tree (DT08).
//
// Part 1 mirrors the reference suites: all four rotation shapes with exact
// roots, search/order statistics, deletions, predecessor/successor, and
// validity metadata. Part 2 is a seeded model-based sweep: 1,500 mixed
// inserts/deletes against a sorted-list oracle with validity, order, size,
// rank, and kth agreement checked after every step. Part 3 covers
// immutability (old versions never change), duplicates, string keys, and
// free-function entry points.

import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_avl_tree/coding_adventures_avl_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('reference/empty_tree_behaves', (_) {
      final tree = AvlTree<int>.empty();
      expect(tree.size()).toBe(0);
      expect(tree.height()).toBe(-1);
      expect(tree.search(1)).toBeNull();
      expect(tree.contains(1)).toBeFalsy();
      expect(tree.minValue()).toBeNull();
      expect(tree.maxValue()).toBeNull();
      expect(tree.predecessor(1)).toBeNull();
      expect(tree.successor(1)).toBeNull();
      expect(tree.kthSmallest(1)).toBeNull();
      expect(tree.rank(1)).toBe(0);
      expect(tree.toSortedArray()).toHaveLength(0);
      expect(tree.isValidBst()).toBeTruthy();
      expect(tree.isValidAvl()).toBeTruthy();
      expect(tree.root()).toBeNull();
      return const Pass();
    })
    ..add('reference/ll_rotation_rebalances_30_20_10', (_) {
      final tree = AvlTree<int>.empty().insert(30).insert(20).insert(10);
      expect(tree.root()?.value).toBe(20);
      expect(tree.isValidAvl()).toBeTruthy();
      expect(tree.toSortedArray()).toEqual([10, 20, 30]);
      return const Pass();
    })
    ..add('reference/rr_rotation_rebalances_10_20_30', (_) {
      final tree = AvlTree<int>.empty().insert(10).insert(20).insert(30);
      expect(tree.root()?.value).toBe(20);
      expect(tree.isValidAvl()).toBeTruthy();
      expect(tree.toSortedArray()).toEqual([10, 20, 30]);
      return const Pass();
    })
    ..add('reference/lr_rotation_rebalances_30_10_20', (_) {
      final tree = AvlTree<int>.empty().insert(30).insert(10).insert(20);
      expect(tree.root()?.value).toBe(20);
      expect(tree.isValidAvl()).toBeTruthy();
      return const Pass();
    })
    ..add('reference/rl_rotation_rebalances_10_30_20', (_) {
      final tree = AvlTree<int>.empty().insert(10).insert(30).insert(20);
      expect(tree.root()?.value).toBe(20);
      expect(tree.isValidAvl()).toBeTruthy();
      return const Pass();
    })
    ..add('reference/search_and_order_statistics_work', (_) {
      final tree = AvlTree<int>.empty()
          .insert(8)
          .insert(3)
          .insert(10)
          .insert(1)
          .insert(6)
          .insert(14)
          .insert(4)
          .insert(7);
      expect(tree.contains(6)).toBeTruthy();
      expect(tree.contains(99)).toBeFalsy();
      expect(tree.search(6)?.value).toBe(6);
      expect(tree.minValue()).toBe(1);
      expect(tree.maxValue()).toBe(14);
      expect(tree.rank(6)).toBe(3);
      expect(tree.kthSmallest(4)).toBe(6);
      expect(tree.kthSmallest(0)).toBeNull();
      expect(tree.kthSmallest(99)).toBeNull();
      expect(tree.toSortedArray()).toEqual([1, 3, 4, 6, 7, 8, 10, 14]);
      expect(tree.isValidBst()).toBeTruthy();
      expect(tree.isValidAvl()).toBeTruthy();
      expect(tree.size()).toBe(8);
      final bf = tree.balanceFactor(tree.root()!);
      expect(bf).toBeGreaterThanOrEqual(-1);
      expect(bf).toBeLessThanOrEqual(1);
      return const Pass();
    })
    ..add('reference/predecessor_and_successor_walk_neighbors', (_) {
      final tree =
          AvlTree<int>.empty().insert(10).insert(20).insert(30).insert(40);
      expect(tree.predecessor(30)).toBe(20);
      expect(tree.successor(30)).toBe(40);
      expect(tree.predecessor(10)).toBeNull();
      expect(tree.successor(40)).toBeNull();
      // Absent values resolve against their would-be position.
      expect(tree.predecessor(25)).toBe(20);
      expect(tree.successor(25)).toBe(30);
      return const Pass();
    })
    ..add('reference/deletions_cover_leaf_single_child_and_two_child_cases',
        (_) {
      var tree = AvlTree<int>.empty();
      for (final v in [50, 30, 70, 20, 40, 60, 80]) {
        tree = tree.insert(v);
      }
      // Leaf.
      tree = tree.delete(20);
      expect(tree.contains(20)).toBeFalsy();
      expect(tree.isValidAvl()).toBeTruthy();
      // One child (30 now has only right child 40).
      tree = tree.delete(30);
      expect(tree.contains(30)).toBeFalsy();
      expect(tree.isValidAvl()).toBeTruthy();
      // Two children (root 50).
      tree = tree.delete(50);
      expect(tree.contains(50)).toBeFalsy();
      expect(tree.isValidAvl()).toBeTruthy();
      expect(tree.toSortedArray()).toEqual([40, 60, 70, 80]);
      // Missing key is a no-op.
      final before = tree.toSortedArray();
      tree = tree.delete(999);
      expect(tree.toSortedArray()).toEqual(before);
      expect(tree.isValidAvl()).toBeTruthy();
      return const Pass();
    })
    ..add('reference/rank_counts_strictly_smaller_values', (_) {
      final tree = AvlTree<int>.empty().insert(10).insert(20).insert(30);
      expect(tree.rank(5)).toBe(0);
      expect(tree.rank(10)).toBe(0);
      expect(tree.rank(15)).toBe(1);
      expect(tree.rank(30)).toBe(2);
      expect(tree.rank(99)).toBe(3);
      return const Pass();
    })
    ..add('model/1500_mixed_ops_agree_with_a_sorted_list_oracle', (_) {
      final rng = Random(0xA71);
      var tree = AvlTree<int>.empty();
      final oracle = <int>[];
      for (var step = 0; step < 1500; step++) {
        final value = rng.nextInt(200);
        if (rng.nextBool()) {
          tree = tree.insert(value);
          if (!oracle.contains(value)) {
            oracle.add(value);
            oracle.sort();
          }
        } else {
          final wasPresent = oracle.contains(value);
          tree = tree.delete(value);
          expect(tree.contains(value)).toBeFalsy();
          oracle.remove(value);
          if (wasPresent) {
            expect(tree.size()).toBe(oracle.length);
          }
        }
        expect(tree.toSortedArray()).toEqual(oracle);
        expect(tree.size()).toBe(oracle.length);
        expect(tree.isValidAvl()).toBeTruthy();
        expect(tree.height() < 20).toBeTruthy();
        if (oracle.isNotEmpty) {
          final sample = oracle[rng.nextInt(oracle.length)];
          expect(tree.rank(sample)).toBe(oracle.indexOf(sample));
          final k = 1 + rng.nextInt(oracle.length);
          expect(tree.kthSmallest(k)).toBe(oracle[k - 1]);
          expect(tree.minValue()).toBe(oracle.first);
          expect(tree.maxValue()).toBe(oracle.last);
        }
      }
      return const Pass();
    })
    ..add('edge/old_versions_never_change', (_) {
      final v0 = AvlTree<int>.empty();
      final v1 = v0.insert(1);
      final v2 = v1.insert(2);
      final v3 = v2.delete(1);
      expect(v0.toSortedArray()).toHaveLength(0);
      expect(v1.toSortedArray()).toEqual([1]);
      expect(v2.toSortedArray()).toEqual([1, 2]);
      expect(v3.toSortedArray()).toEqual([2]);
      for (final v in [v0, v1, v2, v3]) {
        expect(v.isValidAvl()).toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/duplicate_inserts_are_no_ops', (_) {
      final tree = AvlTree<int>.empty().insert(5).insert(5).insert(5);
      expect(tree.toSortedArray()).toEqual([5]);
      expect(tree.size()).toBe(1);
      expect(tree.isValidAvl()).toBeTruthy();
      return const Pass();
    })
    ..add('edge/string_keys_sort_lexicographically', (_) {
      final tree =
          AvlTree<String>.empty().insert('pear').insert('apple').insert('fig');
      expect(tree.toSortedArray()).toEqual(['apple', 'fig', 'pear']);
      expect(tree.rank('fig')).toBe(1);
      expect(tree.kthSmallest(3)).toBe('pear');
      expect(tree.predecessor('fig')).toBe('apple');
      expect(tree.successor('fig')).toBe('pear');
      return const Pass();
    })
    ..add('edge/node_strings_render_values', (_) {
      expect(AvlNode(1).toString()).toBe('AvlNode(1)');
      return const Pass();
    })
    ..add('edge/read_only_free_functions_inspect_nodes', (_) {
      final tree = AvlTree<int>.empty().insert(2).insert(1).insert(3);
      final root = tree.root()!;
      expect(avlSearch(root, 2)?.value).toBe(2);
      expect(avlSearch(root, 9)).toBeNull();
      expect(avlSearch(null, 2)).toBeNull();
      expect(avlHeight(root)).toBe(1);
      expect(avlSize(root)).toBe(3);
      expect(balanceFactorOf(root)).toBe(0);
      expect(isValidAvlRoot(root)).toBeTruthy();
      expect(avlHeight(null)).toBe(-1);
      expect(avlSize(null)).toBe(0);
      expect(isValidAvlRoot(null)).toBeTruthy();
      return const Pass();
    })
    ..add('edge/rotations_are_pinned_through_inserts_with_exact_roots', (_) {
      // Nodes are externally immutable, so rotation behavior is pinned
      // through the sequences that force each shape — not by hand-linking.
      expect(AvlTree<int>.empty().insert(1).insert(2).insert(3).root()?.value)
          .toBe(2);
      expect(AvlTree<int>.empty().insert(3).insert(2).insert(1).root()?.value)
          .toBe(2);
      expect(AvlTree<int>.empty().insert(1).insert(3).insert(2).root()?.value)
          .toBe(2);
      expect(AvlTree<int>.empty().insert(3).insert(1).insert(2).root()?.value)
          .toBe(2);
      return const Pass();
    })
    ..add('edge/kept_versions_stay_valid_across_hundreds_of_updates', (_) {
      // Path copying shares subtrees between versions; every kept version
      // must stay independently valid and correctly ordered to the end.
      final rng = Random(0xBE57);
      var tree = AvlTree<int>.empty();
      final kept = <AvlTree<int>>[tree];
      final keptOracles = <List<int>>[[]];
      final oracle = <int>[];
      for (var step = 0; step < 400; step++) {
        final value = rng.nextInt(100);
        if (rng.nextBool()) {
          tree = tree.insert(value);
          if (!oracle.contains(value)) {
            oracle.add(value);
            oracle.sort();
          }
        } else {
          tree = tree.delete(value);
          oracle.remove(value);
        }
        if (step % 20 == 0) {
          kept.add(tree);
          keptOracles.add([...oracle]);
        }
      }
      expect(kept.length).toBe(keptOracles.length);
      for (var i = 0; i < kept.length; i++) {
        expect(kept[i].toSortedArray()).toEqual(keptOracles[i]);
        expect(kept[i].isValidAvl()).toBeTruthy();
        expect(kept[i].size()).toBe(keptOracles[i].length);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
