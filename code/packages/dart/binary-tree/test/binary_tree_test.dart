import 'dart:io';

import 'package:coding_adventures_binary_tree/binary_tree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

BinaryTreeSlot<T> value<T>(T item) => BinaryTreeSlot<T>.value(item);
BinaryTreeSlot<T> missing<T>() => BinaryTreeSlot<T>.missing();

T _expectThrows<T extends Object>(void Function() fn) {
  try {
    fn();
  } on T catch (err) {
    return err;
  } catch (err) {
    throw BootstrapAssertionError('expected $T, got ${err.runtimeType}: $err');
  }
  throw BootstrapAssertionError('expected $T, but function returned normally');
}

void _expectSlotListEquals<T>(
  List<BinaryTreeSlot<T>> actual,
  List<BinaryTreeSlot<T>> expected,
) {
  expect(actual.length).toBe(expected.length);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

Future<void> main(List<String> args) async {
  final traversalTree = BinaryTree<int>.fromLevelOrder([
    value(1),
    value(2),
    value(3),
    value(4),
    value(5),
    missing(),
    value(6),
  ]);

  final suite = Suite()
    ..add('construction/empty-tree-has-neutral-empty-contract', (_) {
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
      final err = _expectThrows<BinaryTreeException>(
        () => tree.depthOf(const BinaryTreeNode<int>(1)),
      );
      expect(err.code).toBe(BinaryTreeErrorCode.nodeNotFound);
      expect(err.toString()).toContain('nodeNotFound');
      return const Pass();
    })
    ..add('construction/sparse-positions-round-trip', (_) {
      final tree = BinaryTree<int>.fromLevelOrder([
        value(1),
        value(2),
        value(3),
        missing(),
        value(4),
        missing(),
        missing(),
        missing(),
      ]);
      _expectSlotListEquals(tree.toArray(), <BinaryTreeSlot<int>>[
        value(1),
        value(2),
        value(3),
        missing(),
        value(4),
      ]);
      _expectSlotListEquals(
        BinaryTree<int>.fromLevelOrder(tree.toArray()).toArray(),
        tree.toArray(),
      );
      return const Pass();
    })
    ..add('construction/missing-and-present-null-payload-distinct', (_) {
      final tree = BinaryTree<String?>.fromLevelOrder([
        value<String?>(null),
        missing<String?>(),
        value<String?>('right'),
      ]);
      expect(tree.size).toBe(2);
      expect(tree.root!.value).toBeNull();
      _expectSlotListEquals(tree.toArray(), [
        value<String?>(null),
        missing<String?>(),
        value<String?>('right'),
      ]);
      return const Pass();
    })
    ..add('construction/orphan-and-oversized-projections-fail', (_) {
      final orphanLeading = _expectThrows<BinaryTreeException>(
        () => BinaryTree<int>.fromLevelOrder([missing(), value(2)]),
      );
      expect(orphanLeading.code).toBe(BinaryTreeErrorCode.orphanSlot);

      final orphanInner = _expectThrows<BinaryTreeException>(
        () => BinaryTree<int>.fromLevelOrder([
          value(1),
          missing(),
          value(3),
          missing(),
          value(5),
        ]),
      );
      expect(orphanInner.code).toBe(BinaryTreeErrorCode.orphanSlot);

      final oversized = _expectThrows<BinaryTreeException>(
        () => BinaryTree<int>.fromLevelOrder(
          List.filled(maxBinaryTreeSlots + 1, missing()),
        ),
      );
      expect(oversized.code).toBe(BinaryTreeErrorCode.tooManySlots);

      expect(missing<int>().hashCode).toBe(missing<int>().hashCode);
      expect(value(1).hashCode).toBe(value(1).hashCode);
      expect(missing<int>().toString()).toContain('missing');
      expect(value(1).toString()).toContain('value(1)');
      return const Pass();
    })
    ..add('identity/duplicate-payloads-do-not-confuse-identity-access', (_) {
      final left = BinaryTreeNode<int>(7);
      final right = BinaryTreeNode<int>(7);
      final root = BinaryTreeNode<int>(7, left: left, right: right);
      final tree = BinaryTree<int>.fromRoot(root);
      expect(tree.contains(left)).toBeTruthy();
      expect(tree.leftChild(root)).toBe(left);
      expect(tree.rightChild(root)).toBe(right);
      expect(tree.depthOf(right)).toBe(1);
      expect(tree.contains(const BinaryTreeNode<int>(7))).toBeFalsy();
      final err = _expectThrows<BinaryTreeException>(
        () => tree.depthOf(const BinaryTreeNode<int>(7)),
      );
      expect(err.code).toBe(BinaryTreeErrorCode.nodeNotFound);
      return const Pass();
    })
    ..add('identity/shared-supplied-nodes-rejected-atomically', (_) {
      const child = BinaryTreeNode<int>(2);
      const root = BinaryTreeNode<int>(1, left: child, right: child);
      final err = _expectThrows<BinaryTreeException>(
        () => BinaryTree<int>.fromRoot(root),
      );
      expect(err.code).toBe(BinaryTreeErrorCode.sharedNode);
      return const Pass();
    })
    ..add('identity/position-beyond-projection-ceiling-rejected', (_) {
      var node = const BinaryTreeNode<int>(20);
      for (var item = 19; item >= 0; item--) {
        node = BinaryTreeNode<int>(item, left: node);
      }
      final err = _expectThrows<BinaryTreeException>(
        () => BinaryTree<int>.fromRoot(node),
      );
      expect(err.code).toBe(BinaryTreeErrorCode.positionalLimit);
      return const Pass();
    })
    ..add('identity/payload-ownership-shallow-and-arrays-copied', (_) {
      final payload = <int>[1];
      final tree = BinaryTree<List<int>>.fromRoot(BinaryTreeNode(payload));
      payload.add(2);
      expect(tree.root!.value).toEqual([1, 2]);
      final first = tree.toArray();
      first[0] = missing();
      _expectSlotListEquals(tree.toArray(), <BinaryTreeSlot<List<int>>>[
        value(payload),
      ]);
      return const Pass();
    })
    ..add('traversal-shape/all-traversals-deterministic-and-iterative', (_) {
      expect(traversalTree.inorder()).toEqual([4, 2, 5, 1, 3, 6]);
      expect(traversalTree.preorder()).toEqual([1, 2, 4, 5, 3, 6]);
      expect(traversalTree.postorder()).toEqual([4, 5, 2, 6, 3, 1]);
      expect(traversalTree.levelOrder()).toEqual([1, 2, 3, 4, 5, 6]);
      expect(traversalTree.size).toBe(6);
      expect(traversalTree.height).toBe(2);
      return const Pass();
    })
    ..add('traversal-shape/full-complete-and-perfect-separate', (_) {
      expect(traversalTree.isFull).toBeFalsy();
      expect(traversalTree.isComplete).toBeFalsy();
      expect(traversalTree.isPerfect).toBeFalsy();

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
    ..add('traversal-shape/single-node-is-full-complete-and-perfect', (_) {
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
