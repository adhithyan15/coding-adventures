/// Coverage-closing extras: exact error texts, normalization pins,
/// header bytes, and domain edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rans/rans.dart';
import 'package:test/test.dart';

void main() {
  group('error texts', () {
    test('empty counts', () {
      try {
        AnsTable([]);
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(e.message, equals('AnsTable: counts must not be empty'));
      }
    });

    test('alphabet size', () {
      try {
        AnsTable(List<int>.filled(257, 1));
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(e.message, equals('AnsTable: alphabet size 257 exceeds 256'));
      }
    });

    test('all zero', () {
      try {
        AnsTable([0, 0]);
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(e.message, equals('AnsTable: all counts are zero'));
      }
    });

    test('m cap', () {
      try {
        AnsTable([1 << 17]);
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals(
                'AnsTable: normalized table size M would exceed 2^16 (min_m = 131072). '
                'Reduce the alphabet size or scale down the input counts.'));
      }
    });

    test('zero frequency survivor', () {
      try {
        AnsTable([5, 0]);
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals('AnsTable: symbol 1 has zero frequency after normalization '
                '(supply at least one count per alphabet symbol)'));
      }
    });

    test('decoder short', () {
      final t = AnsTable([1, 1]);
      try {
        RansDecoder(t, Uint8List.fromList([1, 2, 3]));
        fail('expected FormatException');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals(
                'RansDecoder: data too short (3 bytes, need at least 8 for the state header)'));
      }
    });

    test('put out of range', () {
      final t = AnsTable([1, 1]);
      final enc = RansEncoder(t);
      try {
        enc.put(2);
        fail('expected RangeError');
      } on RangeError catch (e) {
        expect(
            e.message,
            equals(
                'RansEncoder::put: symbol 2 out of range (alphabet size 2)'));
      }
      expect(() => RansEncoder(t).put(-1), throwsRangeError);
      expect(() => RansEncoder(t).put(300), throwsRangeError);
    });

    test('counts outside u32 rejected', () {
      expect(() => AnsTable([-1]), throwsRangeError);
      expect(() => AnsTable([0x100000000]), throwsRangeError);
    });
  });

  group('normalization', () {
    test('unequal counts exact', () {
      final t = AnsTable([7, 3]);
      expect(t.m, equals(16));
      expect(t.freq(0), equals(11));
      expect(t.freq(1), equals(5));
      expect(t.cumfreq(0), equals(0));
      expect(t.cumfreq(1), equals(11));
    });

    test('single symbol table', () {
      final t = AnsTable([1]);
      expect(t.m, equals(1));
      expect(t.log2m, equals(0));
      expect(t.freq(0), equals(1));
    });

    test('full alphabet', () {
      final t = AnsTable(List<int>.filled(256, 1));
      expect(t.m, equals(256));
      expect(t.log2m, equals(8));
      expect(t.alphabetSize, equals(256));
    });

    test('freq null past end', () {
      final t = AnsTable([1, 1]);
      expect(t.freq(-1), isNull);
      expect(t.cumfreq(-1), isNull);
      expect(t.freq(99), isNull);
    });

    test('version', () {
      expect(version, equals('0.1.0'));
    });
  });

  group('streams', () {
    test('empty encode is bare header', () {
      final t = AnsTable([1, 1]);
      final bytes = RansEncoder(t).finish();
      expect(bytes, equals(Uint8List.fromList([0, 0, 0, 0, 0, 0, 0, 2])));
    });

    test('fresh decoder is exhausted on header only', () {
      final t = AnsTable([1, 1]);
      final dec = RansDecoder(t, RansEncoder(t).finish());
      expect(dec.isExhausted(), isTrue);
    });

    test('put boundary symbols', () {
      final t = AnsTable(List<int>.filled(256, 1));
      final enc = RansEncoder(t);
      enc.put(255);
      enc.put(0);
      final dec = RansDecoder(t, enc.finish());
      expect(dec.get(), equals(0));
      expect(dec.get(), equals(255));
    });
  });
}
