/// Edge tests for `coding_adventures_tls13_signature_scheme_list`:
/// negative ceilings, indexed-access domain failures, iterator
/// contract edges, borrow backing, framing extremes, and count
/// ceiling boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_signature_scheme_list/tls13_signature_scheme_list.dart';
import 'package:test/test.dart';

SignatureSchemeList _decode(List<int> bytes, int max) =>
    decodeSignatureSchemeList(
        Uint8List.fromList(bytes), SignatureSchemeListLimits(max));

void main() {
  group('limits edges', () {
    test('negative ceilings join the invalid-limit channel', () {
      for (final max in [-1, -32767, -9223372036854775808]) {
        expect(() => SignatureSchemeListLimits(max),
            throwsA(const InvalidLimit()));
      }
    });

    test('ceiling 1 accepts exactly one scheme', () {
      final one = _decode([0, 2, 0x08, 0x04], 1);
      expect(one.length, 1);
      expect(() => _decode([0, 4, 0x08, 0x04, 0x08, 0x05], 1),
          throwsA(const TooManySchemes()));
    });

    test('protocol-maximum ceiling accepts ordinary lists', () {
      final list =
          _decode([0, 4, 0x08, 0x04, 0x08, 0x05], maxSignatureSchemeCount);
      expect(list.length, 2);
    });
  });

  group('indexed access', () {
    test('out-of-domain indices miss without throwing', () {
      final list =
          _decode([0, 8, 0x08, 0x04, 0x7a, 0x7a, 0xfe, 0x00, 0x08, 0x07], 8);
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
          _decode([0, 8, 0x08, 0x04, 0x7a, 0x7a, 0xfe, 0x00, 0x08, 0x07], 8);
      expect(list.get(0), 0x0804);
      expect(list.get(3), 0x0807);
      expect(list.contains(0x0804), isTrue);
      expect(list.contains(0x0807), isTrue);
    });
  });

  group('iterator contract', () {
    test('current without a yielded element throws StateError', () {
      final list = _decode([0, 2, 0x08, 0x04], 1);
      final schemes = list.iter();
      expect(() => schemes.current, throwsStateError);
      expect(schemes.moveNext(), isTrue);
      expect(schemes.current, 0x0804);
      expect(schemes.moveNext(), isFalse);
      expect(() => schemes.current, throwsStateError);
      expect(schemes.moveNext(), isFalse);
    });

    test('iterators are independent', () {
      final list = _decode([0, 4, 0x08, 0x04, 0x08, 0x05], 2);
      final first = list.iter();
      final second = list.iter();
      expect(first.moveNext(), isTrue);
      expect(first.current, 0x0804);
      expect(second.length, 2);
      expect(second.moveNext(), isTrue);
      expect(second.current, 0x0804);
      expect(first.length, 1);
    });
  });

  group('borrowing', () {
    test('scheme bytes view the original buffer', () {
      final encoded = Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x05]);
      final list =
          decodeSignatureSchemeList(encoded, SignatureSchemeListLimits(2));
      expect(list.schemeBytes, [0x08, 0x04, 0x08, 0x05]);
      // Mutation visibility both ways pins the borrow that the
      // reference pins with `ptr::eq` (Dart's `.buffer` boxes a
      // fresh wrapper per access, so identity is unobservable).
      encoded[3] = 0x06;
      expect(list.schemeBytes[1], 0x06);
      expect(list.get(0), 0x0806);
      list.schemeBytes[2] = 0x09;
      expect(encoded[4], 0x09);
      expect(list.get(1), 0x0905);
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
      expect(() => _decode([0xff, 0xfe, 0x08, 0x04], 32767),
          throwsA(const ListLengthMismatch()));
    });

    test('zero body with a nonzero declaration mismatches', () {
      expect(() => _decode([0, 4], 4), throwsA(const ListLengthMismatch()));
    });
  });
}
