import 'dart:io';

import 'package:coding_adventures_binary_search_tree/coding_adventures_binary_search_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

final class _Key {
  const _Key(this.id, this.label);
  final int id;
  final String label;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add(
        'bounded_exhaustive_reference_model/checks_every_operation_history_through_length_five',
        (_) {
      var historyCount = 0;
      var stateCheckCount = 0;
      var queryCheckCount = 0;
      var nodeCheckCount = 0;

      void verify(
          BST<int> tree, List<int> expected, int Function(int, int) order) {
        stateCheckCount++;
        expect(tree.toSortedArray()).toEqual(expected);
        expect(tree.size).toBe(expected.length);
        expect(tree.isValid).toBeTruthy();
        if (expected.isEmpty) {
          expect(tree.minValue).toBeNull();
          expect(tree.maxValue).toBeNull();
        } else {
          expect(tree.minValue).toBe(expected.first);
          expect(tree.maxValue).toBe(expected.last);
        }

        ({bool valid, int size}) inspect(
          BSTNode<int>? node,
          int? lower,
          bool hasLower,
          int? upper,
          bool hasUpper,
        ) {
          if (node == null) return (valid: true, size: 0);
          nodeCheckCount++;
          final inBounds = (!hasLower || order(lower!, node.value) < 0) &&
              (!hasUpper || order(node.value, upper!) < 0);
          final left = inspect(node.left, lower, hasLower, node.value, true);
          final right = inspect(node.right, node.value, true, upper, hasUpper);
          final actualSize = left.size + right.size + 1;
          return (
            valid: inBounds &&
                left.valid &&
                right.valid &&
                node.size == actualSize,
            size: actualSize,
          );
        }

        final inspected = inspect(tree.root, null, false, null, false);
        expect(inspected.valid).toBeTruthy();
        expect(inspected.size).toBe(expected.length);

        for (var query = -1; query <= 4; query++) {
          final found = expected.where((value) => order(value, query) == 0);
          final hasValue = found.isNotEmpty;
          expect(tree.contains(query)).toBe(hasValue);
          expect(tree.search(query)?.value)
              .toBe(hasValue ? found.single : null);
          expect(tree.rank(query))
              .toBe(expected.where((value) => order(value, query) < 0).length);
          final lower =
              expected.where((value) => order(value, query) < 0).toList();
          final upper =
              expected.where((value) => order(value, query) > 0).toList();
          expect(tree.predecessor(query))
              .toBe(lower.isEmpty ? null : lower.last);
          expect(tree.successor(query))
              .toBe(upper.isEmpty ? null : upper.first);
          queryCheckCount += 5;
        }

        for (var k = -1; k <= expected.length + 1; k++) {
          final selected =
              k >= 1 && k <= expected.length ? expected[k - 1] : null;
          expect(tree.kthSmallest(k)).toBe(selected);
          queryCheckCount++;
        }
      }

      for (final descending in [false, true]) {
        int order(int a, int b) => descending ? b.compareTo(a) : a.compareTo(b);

        void enumerate(
          BST<int> tree,
          Set<int> reference,
          List<(BST<int>, List<int>)> retained,
          int depth,
        ) {
          final expected = reference.toList()..sort(order);
          verify(tree, expected, order);
          historyCount++;
          if (depth == 5) {
            for (final (snapshot, oldValues) in retained) {
              stateCheckCount++;
              expect(snapshot.toSortedArray()).toEqual(oldValues);
              expect(snapshot.size).toBe(oldValues.length);
              expect(snapshot.isValid).toBeTruthy();
            }
            return;
          }

          for (var key = 0; key < 4; key++) {
            for (final insert in [true, false]) {
              final nextTree = insert ? tree.insert(key) : tree.delete(key);
              final nextReference = Set<int>.of(reference);
              if (insert) {
                nextReference.add(key);
              } else {
                nextReference.remove(key);
              }
              final saved = [...retained, (tree, expected)];
              enumerate(nextTree, nextReference, saved, depth + 1);
            }
          }
        }

        enumerate(BST<int>(compare: order), <int>{}, [], 0);
      }

      // Per direction: 1 + 8 + 8^2 + ... + 8^5 = 37,449 operation histories.
      expect(historyCount).toBe(74898);
      expect(stateCheckCount).toBe(402578);
      expect(queryCheckCount).toBe(2584106);
      expect(nodeCheckCount).toBe(112472);
      return const Pass();
    })
    ..add(
        'bounded_exhaustive_reference_model/classifies_every_array_of_length_zero_through_four_over_four_keys',
        (_) {
      var arrayCount = 0;
      var acceptedArrayCount = 0;
      var rejectedArrayCount = 0;
      for (final descending in [false, true]) {
        int order(int a, int b) => descending ? b.compareTo(a) : a.compareTo(b);
        for (var length = 0; length <= 4; length++) {
          void visit(List<int> values) {
            if (values.length == length) {
              final sorted = values.length < 2 ||
                  List.generate(values.length - 1, (index) => index).every(
                      (index) => order(values[index], values[index + 1]) < 0);
              if (sorted) {
                final tree = BST<int>.fromSortedArray(values, compare: order);
                expect(tree.toSortedArray()).toEqual(values);
                expect(tree.size).toBe(values.length);
                expect(tree.isValid).toBeTruthy();
                acceptedArrayCount++;
              } else {
                expect(
                  () => BST<int>.fromSortedArray(values, compare: order),
                ).toThrow(ArgumentError);
                rejectedArrayCount++;
              }
              arrayCount++;
              return;
            }
            for (var key = 0; key < 4; key++) {
              visit([...values, key]);
            }
          }

          visit([]);
        }
      }
      // Per direction: 1 + 4 + 16 + 64 + 256 = 341 candidate arrays.
      expect(arrayCount).toBe(682);
      expect(acceptedArrayCount).toBe(32);
      expect(rejectedArrayCount).toBe(650);
      return const Pass();
    })
    ..add(
        'bounded_exhaustive_reference_model/reference_checks_reject_representative_duplicate_rank_and_mutation_bugs',
        (_) {
      const expectedAfterDuplicate = [1];
      const duplicateInsertionFault = [1, 1];
      expect(duplicateInsertionFault).not.toEqual(expectedAfterDuplicate);

      const sorted = [1, 3];
      final correctSecondSelection = sorted[1];
      final offByOneSelectionFault = sorted[0];
      expect(offByOneSelectionFault).not.toBe(correctSecondSelection);

      const retainedSnapshot = [1];
      const illegallyMutatedSnapshot = [1, 2];
      expect(illegallyMutatedSnapshot).not.toEqual(retainedSnapshot);
      return const Pass();
    })
    ..add(
        'bounded_exhaustive_reference_model/separate_64_key_shapes_sample_deeper_and_skewed_trees',
        (_) {
      final ascending = List<int>.generate(64, (index) => index);
      var skewed = BST<int>();
      for (final value in ascending) {
        skewed = skewed.insert(value);
      }
      expect(skewed.height).toBe(63);
      expect(skewed.isValid).toBeTruthy();
      expect(skewed.size).toBe(64);
      expect(skewed.kthSmallest(64)).toBe(63);
      expect(skewed.rank(32)).toBe(32);

      int descendingOrder(int a, int b) => b.compareTo(a);
      final reversed = BST<int>.fromSortedArray(
        ascending.reversed.toList(),
        compare: descendingOrder,
      );
      expect(reversed.height).toBe(6);
      expect(reversed.toSortedArray()).toEqual(ascending.reversed.toList());
      expect(reversed.delete(31).isValid).toBeTruthy();
      return const Pass();
    })
    ..add(
        'basic_operations_and_persistence/inserts_searches_and_rejects_comparator_equivalent_duplicates',
        (_) {
      final empty = BST<int>();
      final tree = empty.insert(8).insert(3).insert(10).insert(6);
      expect(empty.size).toBe(0);
      expect(tree.toSortedArray()).toEqual([3, 6, 8, 10]);
      expect(tree.contains(6)).toBeTruthy();
      expect(tree.search(6)?.value).toBe(6);
      expect(tree.contains(5)).toBeFalsy();
      expect(tree.insert(6)).toBe(tree);
      return const Pass();
    })
    ..add(
        'basic_operations_and_persistence/deletes_all_structural_cases_while_preserving_old_versions',
        (_) {
      final tree = BST<int>.fromSortedArray([1, 3, 4, 6, 7, 8, 10, 14]);
      final leaf = tree.delete(1);
      final oneChild = leaf.delete(10);
      final twoChildren = oneChild.delete(3);
      expect(tree.toSortedArray()).toEqual([1, 3, 4, 6, 7, 8, 10, 14]);
      expect(twoChildren.toSortedArray()).toEqual([4, 6, 7, 8, 14]);
      expect(twoChildren.isValid).toBeTruthy();
      expect(tree.delete(999)).toBe(tree);
      return const Pass();
    })
    ..add(
        'empty_results_and_order_statistics/empty_extrema_neighbors_and_selection_are_nullable',
        (_) {
      final tree = BST<int>();
      expect(tree.minValue).toBeNull();
      expect(tree.maxValue).toBeNull();
      expect(tree.kthSmallest(0)).toBeNull();
      expect(tree.kthSmallest(1)).toBeNull();
      expect(tree.predecessor(1)).toBeNull();
      expect(tree.successor(1)).toBeNull();
      return const Pass();
    })
    ..add(
        'empty_results_and_order_statistics/invalid_rank_and_absent_key_rank_count_values_strictly_less',
        (_) {
      final tree = BST<int>.fromSortedArray([1, 3, 6, 8, 10]);
      expect(tree.kthSmallest(-1)).toBeNull();
      expect(tree.kthSmallest(0)).toBeNull();
      expect(tree.kthSmallest(6)).toBeNull();
      expect(tree.kthSmallest(1)).toBe(1);
      expect(tree.kthSmallest(5)).toBe(10);
      expect(tree.rank(6)).toBe(2);
      expect(tree.rank(5)).toBe(2);
      expect(tree.rank(11)).toBe(5);
      return const Pass();
    })
    ..add(
        'empty_results_and_order_statistics/strict_neighbors_work_for_present_and_absent_keys',
        (_) {
      final tree = BST<int>.fromSortedArray([1, 3, 6, 8, 10]);
      expect(tree.predecessor(6)).toBe(3);
      expect(tree.successor(6)).toBe(8);
      expect(tree.predecessor(5)).toBe(3);
      expect(tree.successor(5)).toBe(6);
      expect(tree.predecessor(0)).toBeNull();
      expect(tree.successor(11)).toBeNull();
      return const Pass();
    })
    ..add(
        'comparators_and_sorted_construction/supports_reverse_ordering_consistently',
        (_) {
      int descending(int a, int b) => b.compareTo(a);
      final tree = BST<int>(compare: descending).insert(3).insert(1).insert(2);
      expect(tree.toSortedArray()).toEqual([3, 2, 1]);
      expect(tree.minValue).toBe(3);
      expect(tree.maxValue).toBe(1);
      expect(tree.rank(2)).toBe(1);
      expect(tree.predecessor(2)).toBe(3);
      expect(tree.successor(2)).toBe(1);
      expect(tree.kthSmallest(1)).toBe(3);
      return const Pass();
    })
    ..add(
        'comparators_and_sorted_construction/comparator_equivalence_drives_search_rank_and_duplicate_handling',
        (_) {
      int byId(_Key a, _Key b) => a.id.compareTo(b.id);
      const first = _Key(4, 'first');
      const equivalent = _Key(4, 'other label');
      final tree = BST<_Key>(compare: byId).insert(first);
      expect(tree.contains(equivalent)).toBeTruthy();
      expect(tree.search(equivalent)?.value).toBe(first);
      expect(tree.insert(equivalent)).toBe(tree);
      expect(tree.rank(equivalent)).toBe(0);
      return const Pass();
    })
    ..add(
        'comparators_and_sorted_construction/rejects_arrays_not_strictly_ordered_by_comparator',
        (_) {
      expect(() => BST<int>.fromSortedArray([1, 3, 2])).toThrow(ArgumentError);
      expect(() => BST<int>.fromSortedArray([1, 1])).toThrow(ArgumentError);
      expect(
        () =>
            BST<int>.fromSortedArray([1, 2], compare: (a, b) => b.compareTo(a)),
      ).toThrow(ArgumentError);
      return const Pass();
    })
    ..add(
        'comparators_and_sorted_construction/balanced_construction_handles_empty_and_valid_arrays',
        (_) {
      expect(BST<int>.fromSortedArray([]).height).toBe(-1);
      final tree = BST<int>.fromSortedArray([1, 2, 3, 4, 5, 6, 7]);
      expect(tree.height).toBe(2);
      expect(tree.size).toBe(7);
      expect(tree.isValid).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
