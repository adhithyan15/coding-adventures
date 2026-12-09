/// Mirror tests for `coding_adventures_treap`: the two reference
/// tests transcribed case-for-case, exact shape goldens from the
/// reference (rotation, split, and spine behavior pinned
/// byte-for-byte), and value/Debug mirrors.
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
  group('mirrors', () {
    test('split merge and search work', () {
      final treap = _five();
      expect(treap.contains(6), isTrue);
      final (left, right) = treap.split(6);
      expect(left.toSortedArray().every((k) => k <= 6), isTrue);
      expect(right.toSortedArray().every((k) => k > 6), isTrue);
      final merged = Treap.merge(left, right);
      expect(merged.isValidTreap(), isTrue);
      expect(merged.toSortedArray(), [1, 3, 6, 8, 10]);
    });

    test('delete and order statistics work', () {
      final treap = _five().insert(14, 0.4).insert(4, 0.3).insert(7, 0.2);
      expect(treap.minKey(), 1);
      expect(treap.maxKey(), 14);
      expect(treap.kthSmallest(4), 6);
      expect(treap.isValidTreap(), isTrue);
      final cut = treap.delete(3);
      expect(cut.contains(3), isFalse);
      expect(cut.isValidTreap(), isTrue);
    });

    test('five-key shape golden', () {
      expect(_five().debugName, _shape5);
    });

    test('split halves shape goldens', () {
      final (left, right) = _five().split(6);
      expect(left.debugName, _splitL);
      expect(right.debugName, _splitR);
    });

    test('rotation spine goldens', () {
      final asc = Treap<int>().insert(1, 0.1).insert(2, 0.2).insert(3, 0.3);
      expect(asc.debugName, _asc);
      final desc = Treap<int>().insert(3, 0.1).insert(2, 0.2).insert(1, 0.3);
      expect(desc.debugName, _desc);
    });

    test('node debug names mirror Rust Debug', () {
      final leaf = TreapNode<int>(6, 0.5);
      expect(
        leaf.debugName,
        'TreapNode { key: 6, priority: 0.5, left: None, '
        'right: None, size: 1 }',
      );
      expect(Treap<int>().debugName, 'Treap { root: None }');
      expect(Treap<int>().toString(), 'Treap { root: None }');
      expect(leaf.toString(), leaf.debugName);
    });

    test('double spellings mirror Rust Debug', () {
      expect(TreapNode<int>(0, 0.8).debugName, contains('priority: 0.8,'));
      expect(
        TreapNode<int>(0, double.infinity).debugName,
        contains('priority: inf,'),
      );
      expect(
        TreapNode<int>(0, double.negativeInfinity).debugName,
        contains('priority: -inf,'),
      );
      expect(TreapNode<int>(0, 1e100).debugName, contains('priority: 1e100,'));
      expect(
        TreapNode<int>(0, double.nan).debugName,
        contains('priority: NaN,'),
      );
      expect(TreapNode<int>(0, -0.0).debugName, contains('priority: -0.0,'));
    });

    test('value semantics compare whole trees', () {
      expect(_five(), _five());
      expect(_five().hashCode, _five().hashCode);
      expect(_five() == Treap<int>(), isFalse);
      expect(_five() == 'x', isFalse);
      expect(Treap<int>() == Treap<int>(), isTrue);
      final a = TreapNode<int>(1, 0.5);
      final b = TreapNode<int>(1, 0.5);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == TreapNode<int>(2, 0.5), isFalse);
      expect(a == TreapNode<int>(1, 0.6), isFalse);
      final withLeft = TreapNode<int>(1, 0.5)..left = TreapNode<int>(0, 0.4);
      expect(a == withLeft, isFalse);
      final withRight = TreapNode<int>(1, 0.5)..right = TreapNode<int>(2, 0.4);
      expect(a == withRight, isFalse);
      // Same shape, stale size: the hand-built twin never
      // recomputed its size, so only the size conjunct fails.
      final grown = Treap<int>().insert(1, 0.5).insert(0, 0.4).root()!;
      final manual = TreapNode<int>(1, 0.5)..left = TreapNode<int>(0, 0.4);
      expect(grown == manual, isFalse);
    });
  });
}

const _shape5 =
    'Treap { root: Some(TreapNode { key: 1, priority: 0.9, left: None, right: Some(TreapNode { key: 8, priority: 0.8, left: Some(TreapNode { key: 3, priority: 0.7, left: None, right: Some(TreapNode { key: 6, priority: 0.5, left: None, right: None, size: 1 }), size: 2 }), right: Some(TreapNode { key: 10, priority: 0.6, left: None, right: None, size: 1 }), size: 4 }), size: 5 }) }';
const _splitL =
    'Treap { root: Some(TreapNode { key: 1, priority: 0.9, left: None, right: Some(TreapNode { key: 3, priority: 0.7, left: None, right: Some(TreapNode { key: 6, priority: 0.5, left: None, right: None, size: 1 }), size: 2 }), size: 3 }) }';
const _splitR =
    'Treap { root: Some(TreapNode { key: 8, priority: 0.8, left: None, right: Some(TreapNode { key: 10, priority: 0.6, left: None, right: None, size: 1 }), size: 2 }) }';
const _asc =
    'Treap { root: Some(TreapNode { key: 3, priority: 0.3, left: Some(TreapNode { key: 2, priority: 0.2, left: Some(TreapNode { key: 1, priority: 0.1, left: None, right: None, size: 1 }), right: None, size: 2 }), right: None, size: 3 }) }';
const _desc =
    'Treap { root: Some(TreapNode { key: 1, priority: 0.3, left: None, right: Some(TreapNode { key: 2, priority: 0.2, left: None, right: Some(TreapNode { key: 3, priority: 0.1, left: None, right: None, size: 1 }), size: 2 }), size: 3 }) }';
