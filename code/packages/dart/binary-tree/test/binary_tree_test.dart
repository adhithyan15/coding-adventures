import 'dart:io';

import 'package:coding_adventures_binary_tree/binary_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

BinaryTreeSlot<T> value<T>(T item) => BinaryTreeSlot<T>.value(item);
BinaryTreeSlot<T> missing<T>() => BinaryTreeSlot<T>.missing();

BinaryTreeException _expectBinaryTreeError(
  void Function() fn,
  BinaryTreeErrorCode expectedCode,
) {
  try {
    fn();
  } on BinaryTreeException catch (err) {
    expect(err.code).toBe(expectedCode);
    return err;
  }
  throw BootstrapAssertionError(
    'expected BinaryTreeException($expectedCode), but function did not throw',
  );
}

void _expectSlotListEqual<T>(
  List<BinaryTreeSlot<T>> actual,
  List<BinaryTreeSlot<T>> expected,
) {
  expect(actual.length).toBe(expected.length);
  for (var i = 0; i < actual.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

BinaryTree<int> _sampleTraversalTree() => BinaryTree<int>.fromLevelOrder([
      value(1),
      value(2),
      value(3),
      value(4),
      value(5),
      missing(),
      value(6),
    ]);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/empty_tree_has_the_neutral_empty_contract', (_) {
      final tree = BinaryTree<int>.empty();
      expect(tree.root).toBeNull();
      expect(tree.size).toBe(0);
      expect(tree.height).toBe(-1);
      expect(tree.isEmpty).toBeTruthy();
      expect(tree.isFull).toBeTruthy();
      expect(tree.isComplete).toBeTruthy();
      expect(tree.isPerfect).toBeTruthy();
      expect(tree.inorder()).toHaveLength(0);
      expect(tree.preorder()).toHaveLength(0);
      expect(tree.postorder()).toHaveLength(0);
      expect(tree.levelOrder()).toHaveLength(0);
      expect(tree.toArray()).toHaveLength(0);
      expect(BinaryTree<int>.fromRoot(null).isEmpty).toBeTruthy();
      final err = _expectBinaryTreeError(
        () => tree.depthOf(const BinaryTreeNode<int>(1)),
        BinaryTreeErrorCode.nodeNotFound,
      );
      expect(err.toString()).toContain('nodeNotFound');
      return const Pass();
    })
    ..add(
        'construction/sparse_positions_round_trip_and_trailing_gaps_canonical',
        (_) {
      final tree = BinaryTree<int>.fromLevelOrder([
        value(1),
        value(2),
        value(3),
        missing<int>(),
        value(4),
        missing<int>(),
        missing<int>(),
        missing<int>(),
      ]);
      _expectSlotListEqual(tree.toArray(), [
        value(1),
        value(2),
        value(3),
        missing<int>(),
        value(4),
      ]);
      _expectSlotListEqual(
        BinaryTree<int>.fromLevelOrder(tree.toArray()).toArray(),
        tree.toArray(),
      );
      return const Pass();
    })
    ..add('construction/missing_and_present_null_payload_are_distinct', (_) {
      final tree = BinaryTree<String?>.fromLevelOrder([
        value<String?>(null),
        missing<String?>(),
        value<String?>('right'),
      ]);
      expect(tree.size).toBe(2);
      expect(tree.root!.value).toBeNull();
      _expectSlotListEqual(tree.toArray(), [
        value<String?>(null),
        missing<String?>(),
        value<String?>('right'),
      ]);
      return const Pass();
    })
    ..add(
        'construction/orphan_and_oversized_projections_fail_with_stable_codes',
        (_) {
      _expectBinaryTreeError(
        () => BinaryTree<int>.fromLevelOrder([missing(), value(2)]),
        BinaryTreeErrorCode.orphanSlot,
      );
      _expectBinaryTreeError(
        () => BinaryTree<int>.fromLevelOrder([
          value(1),
          missing(),
          value(3),
          missing(),
          value(5),
        ]),
        BinaryTreeErrorCode.orphanSlot,
      );
      _expectBinaryTreeError(
        () => BinaryTree<int>.fromLevelOrder(
          List.filled(maxBinaryTreeSlots + 1, missing()),
        ),
        BinaryTreeErrorCode.tooManySlots,
      );
      expect(missing<int>().hashCode).toBe(missing<int>().hashCode);
      expect(value(1).hashCode).toBe(value(1).hashCode);
      expect(missing<int>().toString()).toContain('missing');
      expect(value(1).toString()).toContain('value(1)');
      return const Pass();
    })
    ..add('identity/duplicate_payloads_do_not_confuse_identity_access', (_) {
      final left = BinaryTreeNode<int>(7);
      final right = BinaryTreeNode<int>(7);
      final root = BinaryTreeNode<int>(7, left: left, right: right);
      final tree = BinaryTree<int>.fromRoot(root);
      expect(tree.contains(left)).toBeTruthy();
      expect(tree.leftChild(root)).toBe(left);
      expect(tree.rightChild(root)).toBe(right);
      expect(tree.depthOf(right)).toBe(1);
      expect(tree.contains(const BinaryTreeNode<int>(7))).toBeFalsy();
      _expectBinaryTreeError(
        () => tree.depthOf(const BinaryTreeNode<int>(7)),
        BinaryTreeErrorCode.nodeNotFound,
      );
      return const Pass();
    })
    ..add('identity/shared_supplied_nodes_are_rejected_atomically', (_) {
      const child = BinaryTreeNode<int>(2);
      const root = BinaryTreeNode<int>(1, left: child, right: child);
      _expectBinaryTreeError(
        () => BinaryTree<int>.fromRoot(root),
        BinaryTreeErrorCode.sharedNode,
      );
      return const Pass();
    })
    ..add('identity/a_position_beyond_the_hard_projection_ceiling_is_rejected',
        (_) {
      var node = const BinaryTreeNode<int>(20);
      for (var value = 19; value >= 0; value--) {
        node = BinaryTreeNode<int>(value, left: node);
      }
      _expectBinaryTreeError(
        () => BinaryTree<int>.fromRoot(node),
        BinaryTreeErrorCode.positionalLimit,
      );
      return const Pass();
    })
    ..add('identity/payload_ownership_is_shallow_and_arrays_copied', (_) {
      final payload = <int>[1];
      final tree = BinaryTree<List<int>>.fromRoot(BinaryTreeNode(payload));
      payload.add(2);
      expect(tree.root!.value).toEqual([1, 2]);
      final first = tree.toArray();
      first[0] = missing<List<int>>();
      _expectSlotListEqual(tree.toArray(), [value(payload)]);
      return const Pass();
    })
    ..add('traversal/all_traversals_are_deterministic_and_iterative', (_) {
      final tree = _sampleTraversalTree();
      expect(tree.inorder()).toEqual([4, 2, 5, 1, 3, 6]);
      expect(tree.preorder()).toEqual([1, 2, 4, 5, 3, 6]);
      expect(tree.postorder()).toEqual([4, 5, 2, 6, 3, 1]);
      expect(tree.levelOrder()).toEqual([1, 2, 3, 4, 5, 6]);
      expect(tree.size).toBe(6);
      expect(tree.height).toBe(2);
      return const Pass();
    })
    ..add('traversal/full_complete_and_perfect_remain_separate_properties',
        (_) {
      final tree = _sampleTraversalTree();
      expect(tree.isFull).toBeFalsy();
      expect(tree.isComplete).toBeFalsy();
      expect(tree.isPerfect).toBeFalsy();

      final perfect = BinaryTree<int>.fromLevelOrder(
        List.generate(7, (i) => value(i)),
      );
      expect(perfect.isFull).toBeTruthy();
      expect(perfect.isComplete).toBeTruthy();
      expect(perfect.isPerfect).toBeTruthy();

      final leftOnly = BinaryTree<int>.fromLevelOrder([value(1), value(2)]);
      expect(leftOnly.isFull).toBeFalsy();
      expect(leftOnly.isComplete).toBeTruthy();
      expect(leftOnly.isPerfect).toBeFalsy();

      final rightOnly = BinaryTree<int>.fromLevelOrder([
        value(1),
        missing(),
        value(2),
      ]);
      expect(rightOnly.isFull).toBeFalsy();
      expect(rightOnly.isComplete).toBeFalsy();
      expect(rightOnly.isPerfect).toBeFalsy();
      return const Pass();
    })
    ..add('traversal/single_node_is_full_complete_and_perfect', (_) {
      final single = BinaryTree<int>.fromRoot(const BinaryTreeNode(1));
      expect(single.height).toBe(0);
      expect(single.size).toBe(1);
      expect(single.isFull).toBeTruthy();
      expect(single.isComplete).toBeTruthy();
      expect(single.isPerfect).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
