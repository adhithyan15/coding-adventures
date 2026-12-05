/// Coverage-closing extras: the reference ships only 2 tests, so
/// these pin empties, identities, errors, custom combiners, and edges.
library;

import 'package:coding_adventures_segment_tree/segment_tree.dart';
import 'package:test/test.dart';

void main() {
  group('empty tree', () {
    test('query returns identity without throwing', () {
      final tree = SegmentTree.sumInts([]);
      expect(tree.query(0, 0), equals(0));
      // Order matters: the empty check precedes the asserts.
      expect(tree.query(5, 2), equals(0));
      expect(tree.query(99, 99), equals(0));
    });

    test('update is a no-op', () {
      final tree = SegmentTree.sumInts([]);
      tree.update(0, 1);
      tree.update(99, 1);
      expect(tree.toArray(), equals([]));
    });

    test('shape accessors', () {
      final tree = SegmentTree.sumInts([]);
      expect(tree.length, equals(0));
      expect(tree.isEmpty, isTrue);
      expect(tree.toArray(), equals([]));
      final full = SegmentTree.sumInts([1]);
      expect(full.length, equals(1));
      expect(full.isEmpty, isFalse);
    });

    test('identities are exact', () {
      expect(SegmentTree.sumInts([]).query(0, 0), equals(0));
      expect(SegmentTree.sumDoubles([]).query(0, 0), equals(0.0));
      expect(SegmentTree.minInts([]).query(0, 0), equals(0x7FFFFFFFFFFFFFFF));
      expect(
          SegmentTree.maxInts([]).query(0, 0), equals(-0x7FFFFFFFFFFFFFFF - 1));
    });
  });

  group('errors', () {
    test('inverted range throws argument error', () {
      final tree = SegmentTree.sumInts([1, 2, 3]);
      expect(
          () => tree.query(2, 1),
          throwsA(isA<ArgumentError>().having(
              (e) => e.message, 'message', equals('left must be <= right'))));
    });

    test('right past end throws range error', () {
      final tree = SegmentTree.sumInts([1, 2, 3]);
      expect(
          () => tree.query(0, 3),
          throwsA(isA<RangeError>().having(
              (e) => e.message, 'message', equals('right out of bounds'))));
    });

    test('update past end throws range error', () {
      final tree = SegmentTree.sumInts([1, 2, 3]);
      expect(
          () => tree.update(3, 9),
          throwsA(isA<RangeError>().having(
              (e) => e.message, 'message', equals('index out of bounds'))));
    });

    test('negative bounds fail closed', () {
      // The reference's usize domain cannot express negatives; Dart
      // rejects them instead of corrupting slot zero (fuzzer catch).
      final tree = SegmentTree.sumInts([1, 2, 3]);
      expect(
          () => tree.query(-1, 2),
          throwsA(isA<RangeError>().having(
              (e) => e.message, 'message', equals('left out of bounds'))));
      expect(
          () => tree.update(-1, 9),
          throwsA(isA<RangeError>().having(
              (e) => e.message, 'message', equals('index out of bounds'))));
      // The tree is untouched.
      expect(tree.toArray(), equals([1, 2, 3]));
    });
  });

  group('shapes and combiners', () {
    test('single element', () {
      final tree = SegmentTree.sumInts([42]);
      expect(tree.query(0, 0), equals(42));
      tree.update(0, 7);
      expect(tree.query(0, 0), equals(7));
      expect(tree.toArray(), equals([7]));
    });

    test('boundary updates', () {
      final tree = SegmentTree.sumInts([1, 2, 3, 4]);
      tree.update(0, 10);
      tree.update(3, 40);
      expect(tree.toArray(), equals([10, 2, 3, 40]));
      expect(tree.query(0, 3), equals(55));
    });

    test('sum doubles', () {
      final tree = SegmentTree.sumDoubles([0.5, 1.25, 2.0]);
      expect(tree.query(0, 2), equals(3.75));
      expect(tree.query(1, 1), equals(1.25));
      tree.update(0, 0.25);
      expect(tree.query(0, 2), equals(3.5));
    });

    test('min and max with negatives', () {
      final values = [-5, 3, -5, 0];
      expect(SegmentTree.minInts(values).query(0, 3), equals(-5));
      expect(SegmentTree.maxInts(values).query(0, 3), equals(3));
      expect(SegmentTree.minInts(values).query(1, 1), equals(3));
    });

    test('all equal values', () {
      final tree = SegmentTree.minInts([7, 7, 7]);
      expect(tree.query(0, 2), equals(7));
      expect(SegmentTree.maxInts([7, 7, 7]).query(0, 2), equals(7));
    });

    test('custom product combiner', () {
      final tree = SegmentTree<int>([2, 3, 4], (a, b) => a * b, 1);
      expect(tree.query(0, 2), equals(24));
      expect(tree.query(1, 2), equals(12));
      tree.update(0, 5);
      expect(tree.query(0, 2), equals(60));
    });

    test('custom string combiner', () {
      final tree = SegmentTree<String>(['a', 'b', 'c'], (a, b) => a + b, '');
      expect(tree.query(0, 2), equals('abc'));
      expect(tree.query(1, 2), equals('bc'));
      tree.update(1, 'B');
      expect(tree.toArray(), equals(['a', 'B', 'c']));
    });

    test('to array tracks updates', () {
      final tree = SegmentTree.sumInts([1, 2, 3, 4, 5]);
      tree.update(0, 10);
      tree.update(4, 50);
      tree.update(2, 30);
      expect(tree.toArray(), equals([10, 2, 30, 4, 50]));
    });

    test('point queries read back the array', () {
      final values = [9, 8, 7, 6, 5, 4, 3];
      final tree = SegmentTree.sumInts(values);
      for (var i = 0; i < values.length; i++) {
        expect(tree.query(i, i), equals(values[i]));
      }
    });
  });
}
