/// Coverage-closing extras: the reference ships only 2 tests, so
/// these pin empties, clamps, equality, unicode, and member/top-level
/// parity.
library;

import 'package:coding_adventures_rope/rope.dart';
import 'package:test/test.dart';

void main() {
  group('empties', () {
    test('empty rope shape', () {
      final rope = ropeEmpty();
      expect(rope.length, equals(0));
      expect(rope.isEmpty, isTrue);
      expect(ropeToString(rope), equals(''));
      expect(rope.toString(), equals(''));
      expect(rope.depth(), equals(0));
      expect(rope.isBalanced(), isTrue);
      expect(length(rope), equals(0));
      expect(depth(rope), equals(0));
      expect(isBalanced(rope), isTrue);
    });

    test('fromString empty is empty', () {
      final rope = ropeFromString('');
      expect(rope, equals(ropeEmpty()));
      expect(rope.isEmpty, isTrue);
    });

    test('concat with empties', () {
      final x = ropeFromString('x');
      expect(concat(ropeEmpty(), x), equals(x));
      expect(concat(x, ropeEmpty()), equals(x));
      expect(concat(ropeEmpty(), ropeEmpty()), equals(ropeEmpty()));
    });

    test('index past end is null', () {
      expect(ropeEmpty().index(0), isNull);
      expect(index(ropeEmpty(), 0), isNull);
      expect(ropeFromString('ab').index(2), isNull);
      expect(ropeFromString('ab').index(-1), isNull);
    });
  });

  group('members match top levels', () {
    test('parity', () {
      final rope = concat(ropeFromString('hello'), ropeFromString(' world'));
      expect(rope.length, equals(length(rope)));
      expect(rope.index(1), equals(index(rope, 1)));
      expect(rope.index(1), equals(ropeIndex(rope, 1)));
      expect(rope.substring(1, 4), equals(substring(rope, 1, 4)));
      expect(rope.depth(), equals(depth(rope)));
      expect(rope.isBalanced(), equals(isBalanced(rope)));
    });
  });

  group('clamps', () {
    test('split clamps', () {
      final rope = ropeFromString('abc');
      var parts = split(rope, 99);
      expect(ropeToString(parts.$1), equals('abc'));
      expect(ropeToString(parts.$2), equals(''));
      parts = split(rope, -5);
      expect(ropeToString(parts.$1), equals(''));
      expect(ropeToString(parts.$2), equals('abc'));
      parts = split(rope, 0);
      expect(ropeToString(parts.$1), equals(''));
      parts = split(rope, 3);
      expect(ropeToString(parts.$2), equals(''));
    });

    test('delete clamps', () {
      final rope = ropeFromString('abcde');
      expect(ropeToString(delete(rope, 1, 99)), equals('a'));
      expect(ropeToString(delete(rope, 99, 2)), equals('abcde'));
      expect(ropeToString(delete(rope, -5, 2)), equals('cde'));
      expect(ropeToString(delete(rope, 1, -2)), equals('abcde'));
      expect(ropeToString(delete(rope, 1, 0)), equals('abcde'));
    });

    test('substring clamps', () {
      final rope = ropeFromString('abcde');
      expect(substring(rope, 1, 99), equals('bcde'));
      expect(substring(rope, -5, 2), equals('ab'));
      expect(substring(rope, 3, 1), equals(''));
      expect(substring(rope, 2, 2), equals(''));
      expect(substring(rope, 9, 9), equals(''));
    });

    test('insert clamps via split', () {
      final rope = ropeFromString('ac');
      expect(ropeToString(insert(rope, 99, 'z')), equals('acz'));
      expect(ropeToString(insert(rope, -9, 'z')), equals('zac'));
      expect(ropeToString(insert(rope, 1, '')), equals('ac'));
    });
  });

  group('equality', () {
    test('ropes compare structurally', () {
      final leaf = ropeFromString('ab');
      expect(leaf, equals(ropeFromString('ab')));
      expect(leaf.hashCode, equals(ropeFromString('ab').hashCode));
      // Same text, different shape: unequal.
      final joined = concat(ropeFromString('a'), ropeFromString('b'));
      expect(leaf == joined, isFalse);
      expect(leaf == 'ab', isFalse);
      expect(ropeEmpty() == leaf, isFalse);
    });

    test('nodes compare by payload', () {
      const a = LeafNode('x');
      expect(a, equals(const LeafNode('x')));
      expect(a.hashCode, equals(const LeafNode('x').hashCode));
      expect(a == const LeafNode('y'), isFalse);
      expect(a == 'x', isFalse);
      final i1 = InternalNode(1, a, const LeafNode('y'));
      final i2 = InternalNode(1, a, const LeafNode('y'));
      expect(i1, equals(i2));
      expect(i1.hashCode, equals(i2.hashCode));
      expect(i1 == InternalNode(2, a, const LeafNode('y')), isFalse);
      expect(i1 == InternalNode(1, a, const LeafNode('z')), isFalse);
      expect(i1 == InternalNode(1, const LeafNode('z'), a), isFalse);
      expect(i1 == a, isFalse);
    });
  });

  group('shapes', () {
    test('weights are left lengths', () {
      final rope = concat(ropeFromString('abc'), ropeFromString('de'));
      expect(rope.length, equals(5));
      expect(rope.depth(), equals(1));
      expect(rope.isBalanced(), isTrue);
    });

    test('degenerate concat chain is deep and unbalanced', () {
      var rope = ropeFromString('a');
      rope = concat(rope, ropeFromString('b'));
      rope = concat(rope, ropeFromString('c'));
      rope = concat(rope, ropeFromString('d'));
      expect(ropeToString(rope), equals('abcd'));
      expect(rope.depth(), equals(3));
      expect(rope.isBalanced(), isFalse);
      final flat = rebalance(rope);
      expect(ropeToString(flat), equals('abcd'));
      expect(flat.isBalanced(), isTrue);
      expect(flat.depth(), lessThanOrEqualTo(2));
    });

    test('rebalance empty stays empty', () {
      expect(rebalance(ropeEmpty()), equals(ropeEmpty()));
      expect(rebalance(ropeFromString('z')).isBalanced(), isTrue);
    });
  });

  group('unicode', () {
    test('positions count scalars', () {
      // é = 1 scalar (2 UTF-8 bytes, 1 UTF-16 unit); 😀 = 1 scalar
      // (4 UTF-8 bytes, 2 UTF-16 units).
      final rope = ropeFromString('aé😀z');
      expect(rope.length, equals(4));
      expect(rope.index(1), equals('é'));
      expect(rope.index(2), equals('😀'));
      expect(substring(rope, 1, 3), equals('é😀'));
      final parts = split(rope, 2);
      expect(ropeToString(parts.$1), equals('aé'));
      expect(ropeToString(parts.$2), equals('😀z'));
      expect(ropeToString(delete(rope, 1, 2)), equals('az'));
      expect(ropeToString(insert(ropeFromString('az'), 1, 'é😀')),
          equals('aé😀z'));
    });
  });
}
