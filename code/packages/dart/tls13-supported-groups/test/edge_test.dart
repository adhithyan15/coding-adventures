/// Edge tests for `coding_adventures_tls13_supported_groups`:
/// negative ceilings, indexed-access domain failures, iterator
/// contract edges, borrow backing, framing extremes, and count
/// ceiling boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

NamedGroupList _decode(List<int> bytes, int max) =>
    decodeSupportedGroups(Uint8List.fromList(bytes), NamedGroupListLimits(max));

void main() {
  group('limits edges', () {
    test('negative ceilings join the invalid-limit channel', () {
      for (final max in [-1, -32767, -9223372036854775808]) {
        expect(() => NamedGroupListLimits(max), throwsA(const InvalidLimit()));
      }
    });

    test('ceiling 1 accepts exactly one group', () {
      final one = _decode([0, 2, 0x00, 0x1d], 1);
      expect(one.length, 1);
      expect(() => _decode([0, 4, 0x00, 0x1d, 0x00, 0x17], 1),
          throwsA(const TooManyGroups()));
    });

    test('protocol-maximum ceiling accepts ordinary lists', () {
      final list = _decode([0, 4, 0x00, 0x1d, 0x00, 0x17], maxNamedGroupCount);
      expect(list.length, 2);
    });
  });

  group('indexed access', () {
    test('out-of-domain indices miss without throwing', () {
      final list =
          _decode([0, 8, 0x00, 0x1d, 0x7a, 0x7a, 0xfe, 0x00, 0x01, 0x00], 8);
      expect(list.get(-1), isNull);
      expect(list.get(-9223372036854775808), isNull);
      expect(list.get(4), isNull);
      expect(list.get(4611686018427387903), isNull);
      // The product wraps negative, missing like checked_mul.
      expect(list.get(4611686018427387904), isNull);
      expect(list.get(9223372036854775807), isNull);
    });

    test('boundary indices select the edge identifiers', () {
      final list =
          _decode([0, 8, 0x00, 0x1d, 0x7a, 0x7a, 0xfe, 0x00, 0x01, 0x00], 8);
      expect(list.get(0), 0x001d);
      expect(list.get(3), 0x0100);
      expect(list.contains(0x001d), isTrue);
      expect(list.contains(0x0100), isTrue);
    });
  });

  group('iterator contract', () {
    test('current without a yielded element throws StateError', () {
      final list = _decode([0, 2, 0x00, 0x1d], 1);
      final groups = list.iter();
      expect(() => groups.current, throwsStateError);
      expect(groups.moveNext(), isTrue);
      expect(groups.current, 0x001d);
      expect(groups.moveNext(), isFalse);
      expect(() => groups.current, throwsStateError);
      expect(groups.moveNext(), isFalse);
    });

    test('iterators are independent', () {
      final list = _decode([0, 4, 0x00, 0x1d, 0x00, 0x17], 2);
      final first = list.iter();
      final second = list.iter();
      expect(first.moveNext(), isTrue);
      expect(first.current, 0x001d);
      expect(second.length, 2);
      expect(second.moveNext(), isTrue);
      expect(second.current, 0x001d);
      expect(first.length, 1);
    });
  });

  group('borrowing', () {
    test('group bytes view the original buffer', () {
      final encoded = Uint8List.fromList([0, 4, 0x00, 0x1d, 0x00, 0x17]);
      final list = decodeSupportedGroups(encoded, NamedGroupListLimits(2));
      expect(list.groupBytes, [0x00, 0x1d, 0x00, 0x17]);
      // Mutation visibility both ways pins the borrow that the
      // reference pins with `ptr::eq` (Dart's `.buffer` boxes a
      // fresh wrapper per access, so identity is unobservable).
      encoded[3] = 0x1e;
      expect(list.groupBytes[1], 0x1e);
      expect(list.get(0), 0x001e);
      list.groupBytes[2] = 0x01;
      expect(encoded[4], 0x01);
      expect(list.get(1), 0x0117);
    });
  });

  group('framing extremes', () {
    test('declared length without a body mismatches', () {
      expect(() => _decode([0, 2], 4), throwsA(const ListLengthMismatch()));
    });

    test('maximum odd declaration is odd before anything else', () {
      expect(
          () => _decode([0xff, 0xff], 32767), throwsA(const OddListLength()));
    });

    test('maximum even declaration mismatches a short body', () {
      expect(() => _decode([0xff, 0xfe, 0x00, 0x1d], 32767),
          throwsA(const ListLengthMismatch()));
    });

    test('zero body with a nonzero declaration mismatches', () {
      expect(() => _decode([0, 4], 4), throwsA(const ListLengthMismatch()));
    });
  });
}
