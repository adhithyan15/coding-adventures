import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_b_plus_tree/coding_adventures_b_plus_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

final class _Key {
  const _Key(this.value);

  final int value;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/rejects_a_minimum_degree_below_two', (_) {
      expect(() => BPlusTree<int, String>(1)).toThrow(ArgumentError);

      final tree = BPlusTree<int, String>();
      expect(tree.minimumDegree).toBe(2);
      expect(tree.count).toBe(0);
      expect(tree.size).toBe(0);
      expect(tree.isEmpty).toBeTruthy();
      expect(tree.height).toBe(0);
      expect(tree.isValid()).toBeTruthy();
      expect(tree.toString()).toBe('BPlusTree(t=2, size=0, height=0)');
      return const Pass();
    })
    ..add('insert/upserts_values_without_changing_count', (_) {
      final tree = BPlusTree<int, String>(3);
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
      final tree = BPlusTree<int, String?>()..insert(42, null);

      expect(tree.contains(42)).toBeTruthy();
      expect(tree.search(42)).toBeNull();
      expect(tree.contains(7)).toBeFalsy();
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('insert/accepts_a_custom_comparator_for_non_comparable_keys', (_) {
      final tree = BPlusTree<_Key, String>(
        2,
        (left, right) => left.value.compareTo(right.value),
      )
        ..insert(const _Key(2), 'two')
        ..insert(const _Key(1), 'one');

      expect(tree.search(const _Key(2))).toBe('two');
      expect(tree.fullScan().map((entry) => entry.$1.value).toList())
          .toEqual([1, 2]);
      expect(tree.isValid()).toBeTruthy();
      return const Pass();
    })
    ..add('insert/sequential_inserts_create_linked_leaves_and_sorted_scans',
        (_) {
      final tree = BPlusTree<int, String>();
      for (var key = 1; key <= 3; key++) {
        tree.insert(key, 'v$key');
      }
      expect(tree.height).toBe(0);

      for (var key = 4; key <= 50; key++) {
        tree.insert(key, 'v$key');
        expect(tree.isValid()).toBeTruthy();
      }

      final expected = List<int>.generate(50, (index) => index + 1);
      expect(tree.height).toBeGreaterThanOrEqual(2);
      expect(tree.fullScan().map((entry) => entry.$1).toList())
          .toEqual(expected);
      expect(tree.entries.map((entry) => entry.$1).toList()).toEqual(expected);
      return const Pass();
    })
    ..add('range/range_scans_are_inclusive_and_reject_inverted_bounds', (_) {
      final tree = BPlusTree<int, String>();
      for (final key in [9, 3, 7, 1, 5, 2, 8, 4, 6, 10]) {
        tree.insert(key, 'v$key');
      }

      expect(tree.rangeScan(3, 7).map((entry) => entry.$1).toList())
          .toEqual([3, 4, 5, 6, 7]);
      expect(tree.rangeQuery(3, 7).map((entry) => entry.$1).toList())
          .toEqual([3, 4, 5, 6, 7]);
      expect(tree.rangeScan(11, 20)).toHaveLength(0);
      expect(() => tree.rangeScan(7, 3)).toThrow(ArgumentError);
      return const Pass();
    })
    ..add('range/min_max_and_empty_edges_are_predictable', (_) {
      final tree = BPlusTree<int, String>();

      expect(() => tree.minKey()).toThrow(StateError);
      expect(() => tree.maxKey()).toThrow(StateError);
      expect(tree.fullScan()).toHaveLength(0);
      expect(tree.inorder()).toHaveLength(0);
      expect(tree.rangeScan(1, 10)).toHaveLength(0);

      tree
        ..insert(20, 'twenty')
        ..insert(10, 'ten')
        ..insert(30, 'thirty');
      expect(tree.minKey()).toBe(10);
      expect(tree.maxKey()).toBe(30);
      expect(tree.toString()).toBe('BPlusTree(t=2, size=3, height=0)');
      return const Pass();
    })
    ..add('deletion/removes_keys_and_treats_missing_deletion_as_a_no_op', (_) {
      final tree = BPlusTree<int, String>();
      for (var key = 1; key <= 25; key++) {
        tree.insert(key, 'v$key');
      }

      for (final key in [7, 12, 1, 25, 13, 14, 15, 16, 17, 18]) {
        expect(tree.delete(key)).toBeTruthy();
        expect(tree.contains(key)).toBeFalsy();
        expect(tree.isValid()).toBeTruthy();
      }
      expect(tree.delete(99)).toBeFalsy();

      expect(tree.count).toBe(15);
      expect(tree.minKey()).toBe(2);
      expect(tree.maxKey()).toBe(24);
      expect(tree.height).toBeGreaterThan(0);
      return const Pass();
    })
    ..add('deletion/all_supported_minimum_degrees_remain_valid', (_) {
      for (final degree in [2, 3, 5, 8]) {
        final tree = BPlusTree<int, String>(degree);
        for (var key = 100; key >= 1; key--) {
          tree.insert(key, 'v$key');
        }
        expect(tree.isValid()).toBeTruthy();
        expect(tree.fullScan().map((entry) => entry.$1).toList())
            .toEqual(List<int>.generate(100, (index) => index + 1));
      }
      return const Pass();
    })
    ..add('deletion/deleting_every_key_returns_to_the_canonical_empty_tree',
        (_) {
      final tree = BPlusTree<int, String>(3);
      for (var key = 0; key < 80; key++) {
        tree.insert(key, 'v$key');
      }
      final keys = List<int>.generate(80, (index) => index)
        ..shuffle(Random(99));
      for (final key in keys) {
        expect(tree.delete(key)).toBeTruthy();
        expect(tree.isValid()).toBeTruthy();
      }

      expect(tree.isEmpty).toBeTruthy();
      expect(tree.height).toBe(0);
      expect(tree.fullScan()).toHaveLength(0);
      return const Pass();
    })
    ..add('randomized/randomized_operations_match_a_sorted_reference_map', (_) {
      final tree = BPlusTree<int, String?>(3);
      final reference = <int, String?>{};
      final random = Random(1234);

      for (var step = 0; step < 500; step++) {
        final key = random.nextInt(200);
        if (random.nextInt(4) == 0) {
          final wasPresent = reference.containsKey(key);
          reference.remove(key);
          expect(tree.delete(key)).toBe(wasPresent);
        } else {
          final value = random.nextInt(5) == 0 ? null : 'v$step';
          tree.insert(key, value);
          reference[key] = value;
        }

        final expectedKeys = reference.keys.toList()..sort();
        expect(tree.count).toBe(reference.length);
        expect(tree.isValid()).toBeTruthy();
        expect(tree.fullScan().map((entry) => entry.$1).toList())
            .toEqual(expectedKeys);
        for (final entry in reference.entries) {
          expect(tree.contains(entry.key)).toBeTruthy();
          expect(tree.search(entry.key)).toBe(entry.value);
        }
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
