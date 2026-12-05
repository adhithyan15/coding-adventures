/// Coverage-closing extras: length validation, swap semantics,
/// copy-modeling pins, masking, and constant shapes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_curve25519/curve25519.dart';
import 'package:test/test.dart';

Uint8List bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  group('lengths', () {
    test('x25519 rejects short and long inputs', () {
      final good = Uint8List(32);
      expect(() => x25519(Uint8List(31), good), throwsArgumentError);
      expect(() => x25519(Uint8List(33), good), throwsArgumentError);
      expect(() => x25519(good, Uint8List(31)), throwsArgumentError);
      expect(() => x25519(good, Uint8List(33)), throwsArgumentError);
      expect(() => x25519PublicKey(Uint8List(31)), throwsArgumentError);
      expect(() => Fe.fromBytes(Uint8List(31)), throwsArgumentError);
      expect(() => Fe.fromBytes(Uint8List(33)), throwsArgumentError);
    });

    test('fe needs five limbs', () {
      expect(() => Fe([1, 2, 3, 4]), throwsArgumentError);
      expect(() => Fe([1, 2, 3, 4, 5, 6]), throwsArgumentError);
      expect(Fe([1, 2, 3, 4, 5]).limbs.length, equals(5));
    });
  });

  group('equality', () {
    test('fe compares limbs', () {
      expect(Fe([1, 2, 3, 4, 5]) == Fe([1, 2, 3, 4, 5]), isTrue);
      expect(Fe([1, 2, 3, 4, 5]) == Fe([1, 2, 3, 4, 6]), isFalse);
      expect(Fe.zero == Fe.one, isFalse);
      expect(Fe([1, 2, 3, 4, 5]) == 'fe', isFalse);
      expect(
          Fe([1, 2, 3, 4, 5]).hashCode, equals(Fe([1, 2, 3, 4, 5]).hashCode));
    });
  });

  group('swaps', () {
    test('cswap low bit rules', () {
      Fe a() => Fe([1, 0, 0, 0, 0]);
      Fe b() => Fe([2, 0, 0, 0, 0]);
      var x = a();
      var y = b();
      feCswap(0, x, y);
      expect(x.limbs[0], equals(1));
      expect(y.limbs[0], equals(2));
      feCswap(2, x, y); // even: no swap
      expect(x.limbs[0], equals(1));
      feCswap(3, x, y); // odd: swap
      expect(x.limbs[0], equals(2));
      expect(y.limbs[0], equals(1));
      feCswap(-1, x, y); // low bit set, like u64
      expect(x.limbs[0], equals(1));
      expect(y.limbs[0], equals(2));
    });
  });

  group('copies', () {
    test('named constants are fresh', () {
      Fe.zero.limbs[0] = 99;
      expect(Fe.zero.limbs[0], equals(0));
      Fe.one.limbs[0] = 99;
      expect(Fe.one.limbs[0], equals(1));
      x25519Basepoint[0] = 99;
      expect(x25519Basepoint[0], equals(9));
    });

    test('basepoint shape', () {
      final bp = x25519Basepoint;
      expect(bp.length, equals(32));
      expect(bp[0], equals(9));
      expect(bp.sublist(1).every((byte) => byte == 0), isTrue);
    });

    test('ed25519 constants shape', () {
      expect(Fe.ed25519D.limbs.length, equals(5));
      expect(Fe.ed25519D2.limbs.length, equals(5));
      expect(Fe.ed25519D.limbs[0], equals(929955233495203));
      expect(Fe.ed25519D2.limbs[0], equals(1859910466990425));
    });
  });

  group('masking', () {
    test('high input bit ignored', () {
      final k = bytes(List<int>.filled(32, 0x11));
      final lo = bytes(List<int>.filled(32, 0x22));
      final hi = bytes(List<int>.filled(32, 0x22))..[31] |= 0x80;
      expect(x25519(k, hi), equals(x25519(k, lo)));
    });

    test('output top bit always clear', () {
      final k = bytes(List<int>.filled(32, 0x33));
      for (final u in [
        bytes(List<int>.filled(32, 0x44)),
        x25519Basepoint,
        bytes(List<int>.filled(32, 0xFF)),
      ]) {
        expect(x25519(k, u)[31] & 0x80, equals(0));
      }
    });
  });

  group('helpers', () {
    test('neg is involution', () {
      final a = Fe([5, 4, 3, 2, 1]);
      expect(feNeg(feNeg(a)).toBytes(), equals(a.toBytes()));
    });

    test('sqn counts', () {
      final a = Fe([5, 4, 3, 2, 1]);
      expect(feSqN(a, 0), equals(a));
      expect(feSqN(a, 1).toBytes(), equals(feSq(a).toBytes()));
      expect(feSqN(a, 2).toBytes(), equals(feSq(feSq(a)).toBytes()));
    });
  });
}
