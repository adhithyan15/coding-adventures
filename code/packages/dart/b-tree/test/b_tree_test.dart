import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_b_tree/coding_adventures_b_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

final class _Key {
  const _Key(this.value);

  final int value;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/rejects_a_minimum_degree_below_two', (_) {
      expect(() => BTree<int, String>(1)).toThrow(ArgumentError);

      final tree = BTree<int, String>();
      expect(tree.minimumDegree).toBe(2);
      expect(tree.count).toBe(0);
      expect(tree.isEmpty).toBeTruthy();
      expect(tree.height).toBe(0);
      expect(tree.isValid()).toBeTruthy();
      expect(tree.toString()).toBe('BTree(t=2, size=0, height=0)');
      return const Pass();
    })
    ..add('insert/upserts_values_without_changing_count', (_) {
      final tree = BTree<int, String>(3);
      for (final key in [10, 5, 20, 1, 15, 30]) {
        tree.insert(key, 'v$key');
      }
      tree.insert(15, 'updated');

      expect(tree.count).toBe(6);
      expect(tree.contains(20)).toBeTruthy();
      expect(tree.contains(99)).toBeFalsy();
      expect(tree.search(15)).toBe('updated');
      expect(tree.search(99)).toBeNull();
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('insert/contains_distinguishes_a_nullable_value_from_a_missing_key',
        (_) {
      final tree = BTree<int, String?>()..insert(42, null);

      expect(tree.contains(42)).toBeTruthy();
      expect(tree.search(42)).toBeNull();
      expect(tree.contains(7)).toBeFalsy();
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('insert/accepts_a_custom_comparator_for_non_comparable_keys', (_) {
      final tree = BTree<_Key, String>(
        2,
        (left, right) => left.value.compareTo(right.value),
      )
        ..insert(const _Key(2), 'two')
        ..insert(const _Key(1), 'one');

      expect(tree.search(const _Key(2))).toBe('two');
      expect(tree.inorder().map((entry) => entry.$1.value).toList())
          .toEqual([1, 2]);
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('insert/sequential_inserts_split_the_root_and_traverse_in_order',
        (_) {
      final tree = BTree<int, String>();
      for (var key = 0; key < 100; key++) {
        tree.insert(key, 'v$key');
        expect(tree.isValid()).toBeTruthy();
      }

      expect(tree.count).toBe(100);
      expect(tree.height).toBeGreaterThan(0);
      expect(tree.inorder().map((entry) => entry.$1).toList())
          .toEqual(List<int>.generate(100, (index) => index));
      return const Pass();
    })
    ..add('deletion/handles_leaf_removal_borrowing_merging_and_root_shrink',
        (_) {
      final tree = BTree<int, String>();
      for (var key = 1; key <= 25; key++) {
        tree.insert(key, 'v$key');
      }

      const deletionOrder = [
        7,
        12,
        1,
        25,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        2,
        3,
        4,
        5,
        6,
        8,
        9,
        10,
      ];
      for (final key in deletionOrder) {
        expect(tree.delete(key)).toBeTruthy();
        expect(tree.contains(key)).toBeFalsy();
        expect(tree.isValid()).toBeTruthy();
      }

      expect(tree.count).toBe(1);
      expect(tree.minKey()).toBe(11);
      expect(tree.maxKey()).toBe(11);
      expect(tree.height).toBe(0);
      return const Pass();
    })
    ..add('deletion/missing_deletion_is_a_no_op', (_) {
      final tree = BTree<int, String>()..insert(10, 'ten');

      expect(tree.delete(99)).toBeFalsy();
      expect(tree.contains(10)).toBeTruthy();
      expect(tree.count).toBe(1);
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('ordered/min_max_and_inclusive_range_queries_cross_tree_levels', (_) {
      final tree = BTree<int, String>(3);
      for (var key = 1; key <= 50; key++) {
        tree.insert(key, 'v$key');
      }

      expect(tree.minKey()).toBe(1);
      expect(tree.maxKey()).toBe(50);
      expect(tree.rangeQuery(10, 20).map((entry) => entry.$1).toList())
          .toEqual(List<int>.generate(11, (index) => index + 10));
      expect(tree.rangeQuery(60, 70)).toHaveLength(0);
      expect(tree.rangeQuery(20, 10)).toHaveLength(0);
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('ordered/empty_queries_are_predictable', (_) {
      final tree = BTree<int, String>();

      expect(() => tree.minKey()).toThrow(StateError);
      expect(() => tree.maxKey()).toThrow(StateError);
      expect(tree.rangeQuery(1, 10)).toHaveLength(0);
      expect(tree.inorder()).toHaveLength(0);
      return const Pass();
    })
    ..add('randomized/randomized_operations_match_a_sorted_reference_map', (_) {
      final tree = BTree<int, String>(3);
      final reference = <int, String>{};
      final random = Random(1234);
      final keys = List<int>.generate(400, (index) => index)..shuffle(random);

      for (final key in keys) {
        tree.insert(key, 'v$key');
        reference[key] = 'v$key';
      }
      for (final key in keys) {
        expect(tree.search(key)).toBe(reference[key]);
      }
      for (final key in keys.take(175)) {
        expect(tree.delete(key)).toBeTruthy();
        reference.remove(key);
      }

      for (var step = 0; step < 100; step++) {
        final key = random.nextInt(600);
        if (random.nextBool()) {
          tree.insert(key, 'v$key');
          reference[key] = 'v$key';
        } else {
          final wasPresent = reference.remove(key) != null;
          expect(tree.delete(key)).toBe(wasPresent);
        }
      }

      final expectedKeys = reference.keys.toList()..sort();
      expect(tree.count).toBe(reference.length);
      expect(tree.isValid()).toBeTruthy();
      expect(tree.inorder().map((entry) => entry.$1).toList())
          .toEqual(expectedKeys);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
