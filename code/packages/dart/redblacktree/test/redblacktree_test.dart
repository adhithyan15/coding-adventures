/// Reference mirrors and edge census for `coding_adventures_redblacktree`.
///
/// The `ref/` group transcribes the 2 Rust `#[test]`s one by one
/// (same sequences, same assertions). The `edge/` groups pin the
/// empty/singleton behavior, no-op and persistence rules, order
/// statistics, rotations and fix-ups, every validity failure mode,
/// the free functions (including their in-place mutation), and the
/// value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_redblacktree/redblacktree.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Structural dump: `V(C,L,R)` with colors, `.` for null.
String shape(RBNode<int>? n) {
  if (n == null) return '.';
  final c = n.color == Color.red ? 'R' : 'B';
  return '${n.value}($c,${shape(n.left)},${shape(n.right)})';
}

String dump(RBTree<int> t) => shape(t.root());

RBTree<T> treeOf<T extends Comparable<dynamic>>(List<T> values) {
  var t = RBTree<T>.empty();
  for (final v in values) {
    t = t.insert(v);
  }
  return t;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/insert-search-and-delete', (_) {
      final tree = RBTree<int>.empty()
          .insert(8)
          .insert(3)
          .insert(10)
          .insert(1)
          .insert(6)
          .insert(14)
          .insert(4)
          .insert(7);
      expect(tree.contains(6)).toBeTruthy();
      expect(tree.minValue() == 1).toBeTruthy();
      expect(tree.maxValue() == 14).toBeTruthy();
      expect(tree.kthSmallest(4) == 6).toBeTruthy();
      expect(tree.isValidRb()).toBeTruthy();
      final pruned = tree.delete(3);
      expect(pruned.contains(3)).toEqual(false);
      expect(pruned.isValidRb()).toBeTruthy();
      return const Pass();
    })
    ..add('ref/black-height-and-sorted-output', (_) {
      final tree = RBTree<int>.empty().insert(2).insert(1).insert(3);
      expect(tree.blackHeight() >= 1).toBeTruthy();
      expect(tree.toSortedArray().join(',') == '1,2,3').toBeTruthy();
      return const Pass();
    })
    ..add('edge/empty-tree', (_) {
      final t = RBTree<int>.empty();
      expect(t.root() == null).toBeTruthy();
      expect(t.search(1) == null).toBeTruthy();
      expect(t.contains(1)).toEqual(false);
      expect(t.minValue() == null).toBeTruthy();
      expect(t.maxValue() == null).toBeTruthy();
      expect(t.predecessor(1) == null).toBeTruthy();
      expect(t.successor(1) == null).toBeTruthy();
      expect(t.kthSmallest(0) == null).toBeTruthy();
      expect(t.kthSmallest(1) == null).toBeTruthy();
      expect(t.toSortedArray().isEmpty).toBeTruthy();
      // An empty tree is trivially valid, with zero black height.
      expect(t.isValidRb()).toBeTruthy();
      expect(t.blackHeight() == 0).toBeTruthy();
      // Deleting from empty stays empty.
      expect(t.delete(1) == RBTree<int>.empty()).toBeTruthy();
      // Inserting into empty grows a single black node.
      final one = t.insert(9);
      expect(dump(one) == '9(B,.,.)').toBeTruthy();
      expect(one.isValidRb()).toBeTruthy();
      return const Pass();
    })
    ..add('edge/singleton', (_) {
      final t = treeOf([5]);
      expect(t.root()!.color == Color.black).toBeTruthy();
      expect(t.kthSmallest(1) == 5).toBeTruthy();
      expect(t.kthSmallest(2) == null).toBeTruthy();
      expect(t.kthSmallest(0) == null).toBeTruthy();
      // Negative k falls out as null through the recursion (no
      // guard in the source; pinned, not assumed).
      expect(t.kthSmallest(-1) == null).toBeTruthy();
      expect(t.predecessor(5) == null).toBeTruthy();
      expect(t.successor(5) == null).toBeTruthy();
      expect(t.predecessor(9) == 5).toBeTruthy();
      expect(t.successor(1) == 5).toBeTruthy();
      expect(t.delete(5) == RBTree<int>.empty()).toBeTruthy();
      return const Pass();
    })
    ..add('edge/no-ops-and-persistence', (_) {
      final t = treeOf([8, 3, 10, 1, 6]);
      // Duplicate inserts keep the exact shape.
      expect(t.insert(6) == t).toBeTruthy();
      expect(dump(t.insert(6)) == dump(t)).toBeTruthy();
      // Missing deletes keep the SET (not the shape: the
      // red-pushdown along the search path reshapes, in Rust
      // too — verified shape below).
      final missed = t.delete(99);
      expect(missed.toSortedArray().join(',') == '1,3,6,8,10').toBeTruthy();
      // Source quirk (verified against Rust): a missing delete
      // can break the invariants — validity is false here, on
      // both sides.
      expect(missed.isValidRb()).toEqual(false);
      expect(dump(missed) == '3(B,1(B,.,.),8(B,6(R,.,.),10(B,.,.)))')
          .toBeTruthy();
      // Receivers never mutate: insert and delete return new
      // trees while the original keeps its shape and values.
      final before = dump(t);
      final grown = t.insert(7);
      final shrunk = t.delete(3);
      expect(dump(t) == before).toBeTruthy();
      expect(t.toSortedArray().join(',') == '1,3,6,8,10').toBeTruthy();
      expect(grown.contains(7)).toBeTruthy();
      expect(shrunk.contains(3)).toEqual(false);
      // Chained singletons share nothing observable.
      final a = RBTree<int>.empty().insert(1);
      final b = a.insert(2);
      expect(a.toSortedArray().join(',') == '1').toBeTruthy();
      expect(b.toSortedArray().join(',') == '1,2').toBeTruthy();
      return const Pass();
    })
    ..add('edge/order-statistics', (_) {
      final t = treeOf([5, 2, 8, 1, 3, 7, 9]);
      const sorted = [1, 2, 3, 5, 7, 8, 9];
      expect(t.toSortedArray().join(',') == sorted.join(',')).toBeTruthy();
      for (var k = 1; k <= sorted.length; k++) {
        expect(t.kthSmallest(k) == sorted[k - 1]).toBeTruthy();
      }
      expect(t.kthSmallest(8) == null).toBeTruthy();
      // Predecessor/successor at members, gaps, and extremes.
      expect(t.predecessor(1) == null).toBeTruthy();
      expect(t.successor(9) == null).toBeTruthy();
      expect(t.predecessor(5) == 3).toBeTruthy();
      expect(t.successor(5) == 7).toBeTruthy();
      expect(t.predecessor(6) == 5).toBeTruthy();
      expect(t.successor(6) == 7).toBeTruthy();
      expect(t.predecessor(0) == null).toBeTruthy();
      expect(t.successor(99) == null).toBeTruthy();
      expect(t.predecessor(99) == 9).toBeTruthy();
      expect(t.successor(0) == 1).toBeTruthy();
      expect(t.minValue() == 1).toBeTruthy();
      expect(t.maxValue() == 9).toBeTruthy();
      return const Pass();
    })
    ..add('edge/rotations', (_) {
      // Left rotation: colors rotate with the nodes, both sizes
      // refresh, children keep their colors.
      final l = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.black)
        ..right = (RBNode<int>.new(8, Color.red)
          ..left = RBNode<int>.new(7, Color.black)
          ..right = RBNode<int>.new(9, Color.black));
      final lRot = rotateLeft(l);
      expect(shape(lRot) == '8(B,5(R,3(B,.,.),7(B,.,.)),9(B,.,.))')
          .toBeTruthy();
      expect(isValidRb(lRot)).toBeTruthy();

      // Right rotation (mirror).
      final r = RBNode<int>.new(8, Color.black)
        ..left = (RBNode<int>.new(5, Color.red)
          ..left = RBNode<int>.new(3, Color.black)
          ..right = RBNode<int>.new(7, Color.black))
        ..right = RBNode<int>.new(9, Color.black);
      final rRot = rotateRight(r);
      expect(shape(rRot) == '5(B,3(B,.,.),8(R,7(B,.,.),9(B,.,.)))')
          .toBeTruthy();
      expect(isValidRb(rRot)).toBeTruthy();

      // Missing child: no-op returning the same object.
      final leaf = RBNode<int>.new(1, Color.black);
      expect(identical(rotateLeft(leaf), leaf)).toBeTruthy();
      expect(identical(rotateRight(leaf), leaf)).toBeTruthy();

      // Fix-up steps, pinned as pure shapes.
      final lean = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.black)
        ..right = RBNode<int>.new(8, Color.red);
      expect(shape(rbFixInsert(lean)) == '8(B,5(R,3(B,.,.),.),.)').toBeTruthy();
      final dbl = RBNode<int>.new(8, Color.black)
        ..left = (RBNode<int>.new(5, Color.red)
          ..left = RBNode<int>.new(3, Color.red));
      expect(shape(rbFixInsert(dbl)) == '5(R,3(B,.,.),8(B,.,.))').toBeTruthy();
      final split = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.red)
        ..right = RBNode<int>.new(8, Color.red);
      expect(shape(rbFixDelete(split)) == '5(R,3(B,.,.),8(B,.,.))')
          .toBeTruthy();
      expect(rbFixInsert<int>(null) == null).toBeTruthy();
      expect(rbFixDelete<int>(null) == null).toBeTruthy();
      return const Pass();
    })
    ..add('edge/validity-negative', (_) {
      // Red root.
      final redRoot = RBNode<int>.new(5, Color.red);
      expect(isValidRb(redRoot)).toEqual(false);
      expect(blackHeight(redRoot) == 0).toBeTruthy();

      // Red-red edge (caught before the stale sizes below it).
      final redRed = RBNode<int>.new(5, Color.black)
        ..left = (RBNode<int>.new(3, Color.red)
          ..left = RBNode<int>.new(1, Color.red));
      expect(isValidRb(redRed)).toEqual(false);

      // Ordering violation (pure: sizes exact).
      final unordered = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(8, Color.black);
      expect(isValidRb(unordered)).toEqual(false);

      // Black-height mismatch (pure: fires inside the right
      // subtree's own comparison).
      final unbalanced = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.black)
        ..right = (RBNode<int>.new(8, Color.black)
          ..right = RBNode<int>.new(9, Color.black));
      expect(isValidRb(unbalanced)).toEqual(false);

      // Stale subtree size (pure: balanced blacks, wrong count).
      final stale = RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.black)
        ..right = RBNode<int>.new(8, Color.black);
      expect(isValidRb(stale)).toEqual(false);

      // The same shape with exact sizes is valid.
      expect(isValidRb(treeOf([5, 3, 8]).root())).toBeTruthy();
      return const Pass();
    })
    ..add('edge/free-functions', (_) {
      // Search.
      final t = treeOf([8, 3, 10]);
      expect(rbSearch(t.root(), 3)!.value == 3).toBeTruthy();
      expect(rbSearch(t.root(), 99) == null).toBeTruthy();
      expect(rbSearch<int>(null, 1) == null).toBeTruthy();

      // Insert into null grows a single BLACK node.
      final grown = rbInsert<int>(null, 5);
      expect(shape(grown) == '5(B,.,.)').toBeTruthy();

      // Free insert mutates its argument in place (by-value
      // ownership, mirrored): the original node object reddens
      // and becomes the result's left child.
      final n = RBNode<int>.new(3, Color.black);
      final ins = rbInsert(n, 5);
      expect(identical(ins!.left, n)).toBeTruthy();
      expect(n.color == Color.red).toBeTruthy();

      // Delete to empty yields null; missing deletes preserve
      // the shape (mutating in place throughout).
      final one = RBNode<int>.new(4, Color.black);
      expect(rbDelete(one, 4) == null).toBeTruthy();
      final three = treeOf([2, 1, 3]).root()!;
      final afterMissing = rbDelete(three, 99);
      // Rust-verified: the set is unchanged, the shape shifts.
      expect(shape(afterMissing) == '2(B,1(R,.,.),3(B,.,.))').toBeTruthy();

      // Validity and height on hand trees and null.
      expect(isValidRb<int>(null)).toBeTruthy();
      expect(blackHeight<int>(null) == 0).toBeTruthy();
      final chain = RBNode<int>.new(5, Color.black)
        ..left = (RBNode<int>.new(3, Color.black)
          ..left = RBNode<int>.new(1, Color.black));
      expect(blackHeight(chain) == 3).toBeTruthy();

      // Queries read through the public tree only (the root
      // field is private, mirroring the source).
      expect(t.toSortedArray().join(',') == '3,8,10').toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      void check<T>(T a, T b, T c) {
        expect(a == b).toBeTruthy();
        expect(a.hashCode == b.hashCode).toBeTruthy();
        expect(a == c).toEqual(false);
        expect(a == Object()).toEqual(false);
        expect(a.toString().isNotEmpty).toBeTruthy();
      }

      expect(Color.red == Color.red).toBeTruthy();
      expect(Color.red == Color.black).toEqual(false);

      RBNode<int> nodeOf(int v, Color c) => RBNode<int>.new(v, c);
      check(
          nodeOf(1, Color.black), nodeOf(1, Color.black), nodeOf(1, Color.red));
      check(nodeOf(1, Color.black), nodeOf(1, Color.black),
          nodeOf(2, Color.black));

      // Sizes participate in equality: two identically built
      // stale trees agree, and disagree with the exact one.
      RBNode<int> stale() => RBNode<int>.new(5, Color.black)
        ..left = RBNode<int>.new(3, Color.black)
        ..right = RBNode<int>.new(8, Color.black);
      check(stale(), stale(), nodeOf(5, Color.black));
      expect(stale() == treeOf([5, 3, 8]).root()).toEqual(false);

      check(RBTree<int>.empty(), RBTree<int>.empty(), treeOf([1]));
      check(RBTree<int>(), RBTree<int>.empty(), treeOf([1]));
      check(treeOf([1, 2]), treeOf([1, 2]), treeOf([1, 3]));
      return const Pass();
    })
    ..add('edge/string-values', (_) {
      // Ordering is generic over Comparable, not int-specific.
      final t = treeOf(['b', 'a', 'c']);
      expect(t.toSortedArray().join(',') == 'a,b,c').toBeTruthy();
      expect(t.kthSmallest(2) == 'b').toBeTruthy();
      expect(t.predecessor('b') == 'a').toBeTruthy();
      expect(t.successor('b') == 'c').toBeTruthy();
      expect(t.minValue() == 'a').toBeTruthy();
      expect(t.maxValue() == 'c').toBeTruthy();
      expect(t.isValidRb()).toBeTruthy();
      expect(t.delete('b').toSortedArray().join(',') == 'a,c').toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
