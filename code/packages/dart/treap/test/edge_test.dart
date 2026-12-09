/// Edge tests for `coding_adventures_treap`: rotations and ties,
/// duplicate and missing keys, split/merge edges, queries,
/// validation failures, NaN and infinite priorities, persistence,
/// the free functions, and generic keys.
library;

import 'package:coding_adventures_treap/treap.dart';
import 'package:test/test.dart';

Treap<int> _five() => Treap<int>()
    .insert(8, 0.8)
    .insert(3, 0.7)
    .insert(10, 0.6)
    .insert(1, 0.9)
    .insert(6, 0.5);

void main() {
  group('insert', () {
    test('duplicate insert changes nothing', () {
      final before = _five().debugName;
      final again = _five().insert(6, 0.99);
      expect(again.debugName, before);
      expect(again.search(6)!.priority, 0.5);
    });

    test('left rotation triggers on strictly greater child', () {
      final rotated = Treap<int>().insert(1, 0.1).insert(2, 0.2);
      expect(rotated.root()!.key, 2);
      final kept = Treap<int>().insert(1, 0.2).insert(2, 0.1);
      expect(kept.root()!.key, 1);
    });

    test('right rotation triggers on strictly greater child', () {
      final rotated = Treap<int>().insert(2, 0.1).insert(1, 0.2);
      expect(rotated.root()!.key, 1);
      final kept = Treap<int>().insert(2, 0.2).insert(1, 0.1);
      expect(kept.root()!.key, 2);
    });

    test('priority ties never rotate', () {
      final left = Treap<int>().insert(1, 0.5).insert(2, 0.5);
      expect(left.root()!.key, 1);
      final right = Treap<int>().insert(2, 0.5).insert(1, 0.5);
      expect(right.root()!.key, 2);
      expect(left.isValidTreap(), isTrue);
      expect(right.isValidTreap(), isTrue);
    });

    test('drawn priorities land in range on valid trees', () {
      final treap = Treap<int>().insert(1).insert(2);
      expect(treap.isValidTreap(), isTrue);
      expect(treap.toSortedArray(), [1, 2]);
      for (final key in [1, 2]) {
        final priority = treap.search(key)!.priority;
        expect(priority >= 0.0 && priority <= 1.0, isTrue);
      }
    });
  });

  group('delete', () {
    test('missing keys change nothing', () {
      final before = _five().debugName;
      expect(_five().delete(99).debugName, before);
      expect(Treap<int>().delete(1).debugName, 'Treap { root: None }');
    });

    test('leaf root and inner deletes keep order', () {
      final leaf = _five().delete(10);
      expect(leaf.toSortedArray(), [1, 3, 6, 8]);
      expect(leaf.isValidTreap(), isTrue);
      final root = _five().delete(1);
      expect(root.toSortedArray(), [3, 6, 8, 10]);
      expect(root.isValidTreap(), isTrue);
      final inner = _five().delete(8);
      expect(inner.toSortedArray(), [1, 3, 6, 10]);
      expect(inner.isValidTreap(), isTrue);
      Treap<int> emptying = _five();
      for (final key in [1, 3, 6, 8, 10]) {
        emptying = emptying.delete(key);
      }
      expect(emptying.size(), 0);
      expect(emptying.isValidTreap(), isTrue);
    });
  });

  group('split merge', () {
    test('split edges: empty absent below above', () {
      final (emptyL, emptyR) = Treap<int>().split(5);
      expect(emptyL.size(), 0);
      expect(emptyR.size(), 0);
      final (belowL, belowR) = _five().split(0);
      expect(belowL.size(), 0);
      expect(belowR.toSortedArray(), [1, 3, 6, 8, 10]);
      final (aboveL, aboveR) = _five().split(99);
      expect(aboveL.toSortedArray(), [1, 3, 6, 8, 10]);
      expect(aboveR.size(), 0);
      final (midL, midR) = _five().split(7);
      expect(midL.toSortedArray(), [1, 3, 6]);
      expect(midR.toSortedArray(), [8, 10]);
      expect(midL.isValidTreap(), isTrue);
      expect(midR.isValidTreap(), isTrue);
    });

    test('merge empties and singletons', () {
      final one = Treap<int>().insert(1, 0.5);
      expect(Treap.merge(Treap<int>(), one).toSortedArray(), [1]);
      expect(Treap.merge(one, Treap<int>()).toSortedArray(), [1]);
      expect(Treap.merge(Treap<int>(), Treap<int>()).size(), 0);
    });

    test('merge ties keep the left root up', () {
      final left = Treap<int>().insert(1, 0.5);
      final right = Treap<int>().insert(2, 0.5);
      expect(Treap.merge(left, right).root()!.key, 1);
      final higher = Treap<int>().insert(1, 0.4);
      final lower = Treap<int>().insert(2, 0.6);
      expect(Treap.merge(higher, lower).root()!.key, 2);
    });

    test('split merge round-trips every key', () {
      for (final key in [0, 1, 2, 5, 6, 9, 10, 11]) {
        final (left, right) = _five().split(key);
        final merged = Treap.merge(left, right);
        expect(merged.isValidTreap(), isTrue);
        expect(merged.toSortedArray(), [1, 3, 6, 8, 10]);
      }
    });
  });

  group('queries', () {
    test('search finds copies or misses', () {
      final found = _five().search(6)!;
      expect(found.key, 6);
      expect(found.priority, 0.5);
      expect(_five().search(7), isNull);
      expect(Treap<int>().search(1), isNull);
      // Mutating the copy leaves the tree alone.
      found.left = null;
      expect(_five().size(), 5);
    });

    test('contains matches search', () {
      expect(_five().contains(6), isTrue);
      expect(_five().contains(7), isFalse);
      expect(Treap<int>().contains(1), isFalse);
    });

    test('root copies the whole tree', () {
      final root = _five().root()!;
      expect(root.key, 1);
      root.left = null;
      expect(_five().size(), 5);
      expect(Treap<int>().root(), isNull);
    });

    test('min and max bracket the keys', () {
      expect(_five().minKey(), 1);
      expect(_five().maxKey(), 10);
      expect(Treap<int>().minKey(), isNull);
      expect(Treap<int>().maxKey(), isNull);
    });

    test('predecessors are strictly below', () {
      final treap = _five();
      expect(treap.predecessor(6), 3);
      expect(treap.predecessor(3), 1);
      expect(treap.predecessor(1), isNull);
      expect(treap.predecessor(0), isNull);
      expect(treap.predecessor(2), 1);
      expect(treap.predecessor(7), 6);
      expect(treap.predecessor(11), 10);
      expect(Treap<int>().predecessor(1), isNull);
    });

    test('successors are strictly above', () {
      final treap = _five();
      expect(treap.successor(6), 8);
      expect(treap.successor(10), isNull);
      expect(treap.successor(11), isNull);
      expect(treap.successor(0), 1);
      expect(treap.successor(7), 8);
      expect(treap.successor(9), 10);
      expect(treap.successor(2), 3);
      expect(Treap<int>().successor(1), isNull);
    });

    test('kth smallest is one-based', () {
      final treap = _five();
      expect(treap.kthSmallest(0), isNull);
      expect(treap.kthSmallest(1), 1);
      expect(treap.kthSmallest(3), 6);
      expect(treap.kthSmallest(5), 10);
      expect(treap.kthSmallest(6), isNull);
      expect(treap.kthSmallest(99), isNull);
      expect(Treap<int>().kthSmallest(1), isNull);
    });

    test('size height and sorted agree', () {
      expect(Treap<int>().size(), 0);
      expect(Treap<int>().height(), -1);
      expect(Treap<int>().toSortedArray(), isEmpty);
      final one = Treap<int>().insert(4, 0.5);
      expect(one.size(), 1);
      expect(one.height(), 0);
      expect(_five().size(), 5);
      expect(_five().height(), 3);
      expect(_five().toSortedArray(), [1, 3, 6, 8, 10]);
    });
  });

  group('validate', () {
    test('hand-built violations fail each check', () {
      // Heap violation: hotter child.
      final heapBad = TreapNode<int>(1, 0.5)..left = TreapNode<int>(0, 0.9);
      expect(isValidTreap(heapBad), isFalse);
      // Bound violation: left child above.
      final maxBad = TreapNode<int>(1, 0.5)..left = TreapNode<int>(2, 0.4);
      expect(isValidTreap(maxBad), isFalse);
      // Bound violation: right child not above.
      final minBad = TreapNode<int>(1, 0.5)..right = TreapNode<int>(1, 0.4);
      expect(isValidTreap(minBad), isFalse);
      // Stale size (hand mutation never recomputes).
      final sizeBad = TreapNode<int>(1, 0.5)..left = TreapNode<int>(0, 0.4);
      expect(isValidTreap(sizeBad), isFalse);
      // Invalid deep left only (heap failure under valid bounds).
      final deepLeft = TreapNode<int>(5, 0.9)
        ..left = heapBad
        ..right = TreapNode<int>(9, 0.1);
      expect(isValidTreap(deepLeft), isFalse);
      // Invalid deep right only (heap failure under valid bounds).
      final rightBad = TreapNode<int>(7, 0.5)..left = TreapNode<int>(6, 0.9);
      final deepRight = TreapNode<int>(5, 0.9)
        ..left = TreapNode<int>(0, 0.1)
        ..right = rightBad;
      expect(isValidTreap(deepRight), isFalse);
      // Empty and operated trees pass.
      expect(isValidTreap<int>(null), isTrue);
      expect(_five().isValidTreap(), isTrue);
    });
  });

  group('floats', () {
    test('nan priorities sink without rotating', () {
      final treap =
          Treap<int>().insert(1, double.nan).insert(2, 0.5).insert(0, 0.5);
      expect(treap.root()!.key, 1);
      expect(treap.toSortedArray(), [0, 1, 2]);
      expect(treap.isValidTreap(), isTrue);
      expect(treap.contains(1), isTrue);
    });

    test('nan merge contests follow ieee not order', () {
      // `>=` is false whenever either side is NaN, so a NaN root
      // loses on the left (right wins) and wins on the right
      // (the `>=` fails): probed against the reference.
      final nan = Treap<int>().insert(1, double.nan);
      final plain = Treap<int>().insert(2, 0.5);
      expect(Treap.merge(nan, plain).root()!.key, 2);
      expect(
        Treap.merge(plain, Treap<int>().insert(3, double.nan)).root()!.key,
        3,
      );
    });

    test('nan delete can break heap order like the reference', () {
      // Reference-verified regression: this exact 18-op script
      // (drawn priorities pinned explicitly) stays valid through
      // op 16, then `del 3` merges NaN subtrees into a shape whose
      // 0.81 sits under a 0.45. Both sides agree it is invalid.
      final script = <Object>[
        ['i', 5, 0.4498584024724221],
        ['i', 1, 0.716],
        ['d', 6],
        ['i', 3, double.nan],
        ['i', 6, 0.638],
        ['i', 11, 1.7976931348623157e308],
        ['d', 10],
        ['i', 0, double.nan],
        ['d', 9],
        ['i', 2, 0.386],
        ['i', 4, 0.8116694446214636],
        ['i', 9, double.nan],
        ['i', 6, -0.0],
        ['d', 10],
        ['i', 9, 0.0],
        ['d', 11],
        ['i', 2, 1.0],
        ['d', 3],
      ];
      var treap = Treap<int>();
      for (var i = 0; i < script.length; i++) {
        final op = script[i] as List;
        if (op[0] == 'd') {
          treap = treap.delete(op[1] as int);
        } else {
          treap = treap.insert(op[1] as int, op[2] as double);
        }
        expect(treap.isValidTreap(), i < 17, reason: 'op $i $op');
      }
      expect(treap.debugName, _nanInvalid);
      // Queries on the invalid tree, all reference-verified.
      expect(treap.toSortedArray(), [0, 1, 2, 4, 5, 6, 9]);
      expect(treap.minKey(), 0);
      expect(treap.maxKey(), 9);
      expect(treap.kthSmallest(1), 0);
      expect(treap.kthSmallest(4), 4);
      expect(treap.kthSmallest(7), 9);
      expect(treap.kthSmallest(8), isNull);
      expect(treap.predecessor(4), 2);
      expect(treap.successor(4), 5);
      expect(treap.predecessor(9), 6);
      expect(treap.height(), 4);
      expect(treap.size(), 7);
    });

    test('infinities sort at the extremes', () {
      final up = Treap<int>().insert(1, 0.5).insert(2, double.infinity);
      expect(up.root()!.key, 2);
      final down =
          Treap<int>().insert(1, 0.5).insert(0, double.negativeInfinity);
      expect(down.root()!.key, 1);
      expect(up.isValidTreap(), isTrue);
      expect(down.isValidTreap(), isTrue);
    });

    test('negative zero ties positive zero', () {
      final treap = Treap<int>().insert(1, -0.0).insert(2, 0.0);
      expect(treap.root()!.key, 1);
      expect(treap.isValidTreap(), isTrue);
    });
  });

  group('persistence', () {
    test('every update leaves its inputs alone', () {
      final base = _five().debugName;
      _five().insert(99, 0.1);
      _five().delete(6);
      _five().split(6);
      Treap.merge(_five(), Treap<int>().insert(99, 0.1));
      expect(_five().debugName, base);
      final node = TreapNode<int>(1, 0.5);
      final before = node.debugName;
      treapInsert(node, 2, 0.9);
      treapDelete(node, 1);
      treapSplit(node, 1);
      treapMerge(node, TreapNode<int>(2, 0.1));
      expect(node.debugName, before);
    });
  });

  group('free functions', () {
    test('each free function answers directly', () {
      final root = treapInsert<int>(null, 5, 0.9);
      final grown = treapInsert(treapInsert(root, 3, 0.7), 7, 0.5);
      expect(treapSearch(grown, 3)!.key, 3);
      expect(treapSearch(grown, 4), isNull);
      expect(treapMinKey(grown), 3);
      expect(treapMaxKey(grown), 7);
      expect(treapMinKey<int>(null), isNull);
      expect(treapMaxKey<int>(null), isNull);
      expect(treapHeight(grown), 1);
      expect(treapHeight<int>(null), -1);
      expect(treapSize(grown), 3);
      expect(treapSize<int>(null), 0);
      expect(isValidTreap(grown), isTrue);
      final (left, right) = treapSplit(grown, 5);
      expect(treapSize(left), 2);
      expect(treapSize(right), 1);
      expect(treapSize(treapMerge(left, right)), 3);
      expect(treapSize(treapDelete(grown, 5)), 2);
      final drawn = treapInsert<int>(null, 9);
      expect(treapSize(drawn), 1);
      expect(isValidTreap(drawn), isTrue);
    });
  });

  group('generics', () {
    test('string keys order lexicographically', () {
      final treap = Treap<String>()
          .insert('pear', 0.5)
          .insert('apple', 0.9)
          .insert('fig', 0.1);
      expect(treap.toSortedArray(), ['apple', 'fig', 'pear']);
      expect(treap.minKey(), 'apple');
      expect(treap.predecessor('fig'), 'apple');
      expect(treap.kthSmallest(2), 'fig');
      expect(treap.isValidTreap(), isTrue);
    });

    test('nodes start singular and treaps start empty', () {
      final node = TreapNode<String>('k', 0.25);
      expect(node.left, isNull);
      expect(node.right, isNull);
      expect(treapSize(node), 1);
      expect(Treap<int>().size(), 0);
      expect(Treap<int>.empty().size(), 0);
      expect(Treap<int>() == Treap<int>.empty(), isTrue);
    });
  });
}

const _nanInvalid =
    'Treap { root: Some(TreapNode { key: 1, priority: 0.716, left: Some(TreapNode { key: 0, priority: NaN, left: None, right: None, size: 1 }), right: Some(TreapNode { key: 6, priority: 0.638, left: Some(TreapNode { key: 5, priority: 0.4498584024724221, left: Some(TreapNode { key: 4, priority: 0.8116694446214636, left: Some(TreapNode { key: 2, priority: 0.386, left: None, right: None, size: 1 }), right: None, size: 2 }), right: None, size: 3 }), right: Some(TreapNode { key: 9, priority: NaN, left: None, right: None, size: 1 }), size: 5 }), size: 7 }) }';
