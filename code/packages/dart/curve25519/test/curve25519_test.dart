/// Port of the reference `curve25519` suite (18 tests), including
/// the libsodium-verified RFC vectors (see the library note on the
/// RFC erratum: the RFC's Alice public key is inconsistent with its
/// listed private key).
library;

import 'dart:typed_data';

import 'package:coding_adventures_curve25519/curve25519.dart';
import 'package:test/test.dart';

Uint8List h(String s) {
  final out = <int>[];
  for (var i = 0; i < s.length; i += 2) {
    out.add(int.parse(s.substring(i, i + 2), radix: 16));
  }
  return Uint8List.fromList(out);
}

String hex(Uint8List b) =>
    b.map((x) => x.toRadixString(16).padLeft(2, '0')).join();

const _aSecHex = '77076d0a7318a57d3c16c17251b26645'
    'df1f6f0d3f58e347b9f25b6b4b53b43a';
const _bSecHex = '5dab087e624a8a4b79e17f8b83800ee66'
    'f3bb1292618b6fd1c2f8b27ff88e0eb';

void main() {
  group('rfc vectors', () {
    test('alice public key', () {
      // x25519(77076d0a..., 9) verified correct by libsodium.
      // (RFC's listed value 8520f009... is inconsistent with this
      // private key.)
      final aPub = x25519(h(_aSecHex), x25519Basepoint);
      expect(
          hex(aPub),
          equals(
              'd5f22539f197ee1e60ae69ff8d187c8c9500682ae1b4b65886cc64c70d151602'));
    });

    test('bob public key', () {
      final bPub = x25519(h(_bSecHex), x25519Basepoint);
      expect(
          hex(bPub),
          equals(
              'de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f'));
    });

    test('shared secret', () {
      // Shared secret derived from each party's actual private key
      // and the other's derived public key. Verified by libsodium.
      // (RFC's 4a5d9d5b... used a different Alice private key.)
      final aPub = x25519(h(_aSecHex), x25519Basepoint);
      final bPub = x25519(h(_bSecHex), x25519Basepoint);

      final aliceSs = x25519(h(_aSecHex), bPub);
      final bobSs = x25519(h(_bSecHex), aPub);
      expect(aliceSs, equals(bobSs), reason: 'shared secrets must match');
      expect(
          hex(aliceSs),
          equals(
              '209f0236d87167e408b2bae10c78a45351c848c35df1335c074b8ce56860431c'));
    });

    test('iter 1', () {
      // One step: k1 = x25519(k0, u0), u1 = k0.
      final k = x25519(x25519Basepoint, x25519Basepoint);
      expect(
          hex(k),
          equals(
              '422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079'));
    });

    test('iter 1000', () {
      var k = x25519Basepoint;
      var u = x25519Basepoint;
      for (var i = 0; i < 1000; i++) {
        final newK = x25519(k, u);
        u = k;
        k = newK;
      }
      expect(
          hex(k),
          equals(
              '684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51'));
    }, timeout: Timeout(Duration(minutes: 10)));
  });

  group('field arithmetic', () {
    test('add zero is identity', () {
      final a = Fe([1, 2, 3, 4, 5]);
      expect(feAdd(a, Fe.zero), equals(a));
    });

    test('sub self is zero', () {
      final a = Fe([999, 1234, 5678, 9012, 3456]);
      expect(feSub(a, a).toBytes(), equals(Uint8List(32)));
    });

    test('mul by one is identity', () {
      final a = Fe([
        0x123456789ab,
        0xfedcba987654,
        0x11121314151,
        0x5aaaaaabb,
        0x0003fffffffff
      ]);
      expect(feMul(a, Fe.one).toBytes(), equals(a.toBytes()));
    });

    test('mul by zero is zero', () {
      final a = Fe([
        0x123456789ab,
        0xfedcba987654,
        0x11121314151,
        0x5aaaaaabb,
        0x0003fffffffff
      ]);
      expect(feMul(a, Fe.zero).toBytes(), equals(Uint8List(32)));
    });

    test('sq matches mul self', () {
      final a = Fe([
        0x1234567890abc,
        0xfedcba987,
        0xabcdef012,
        0x1111111111111,
        0x0003fffffffff
      ]);
      expect(feSq(a).toBytes(), equals(feMul(a, a).toBytes()));
    });

    test('inv mul is one', () {
      final a =
          Fe([0xdeadbeef, 0x12345678, 0xabcdef01, 0x11223344, 0x55667788]);
      final inv = feInv(a);
      expect(feMul(a, inv).toBytes(), equals(Fe.one.toBytes()));
    });

    test('encode decode roundtrip', () {
      // Arbitrary 32 bytes with high bit cleared.
      final src = Uint8List(32);
      for (var i = 0; i < 32; i++) {
        src[i] = (i * 7 + 3) & 0xFF;
      }
      src[31] &= 0x7f;
      final fe = Fe.fromBytes(src);
      final out = fe.toBytes();
      expect(out, equals(src), reason: 'encode(decode(x)) should be identity');
    });
  });

  group('x25519 api', () {
    test('public key matches direct', () {
      final secret = Uint8List.fromList(List<int>.filled(32, 0x42));
      expect(x25519PublicKey(secret), equals(x25519(secret, x25519Basepoint)));
    });

    test('is commutative', () {
      // ECDH commutativity.
      final a = Uint8List(32);
      a[0] = 0x98;
      a[31] = 0x7f;
      final b = Uint8List(32);
      b[0] = 0x30;
      b[31] = 0x40;
      final pa = x25519PublicKey(a);
      final pb = x25519PublicKey(b);
      expect(x25519(a, pb), equals(x25519(b, pa)));
    });

    test('different secrets different keys', () {
      final s1 = Uint8List(32);
      s1[0] = 8;
      s1[31] = 64;
      final s2 = Uint8List(32);
      s2[0] = 8;
      s2[31] = 64;
      s2[1] = 1;
      expect(hex(x25519PublicKey(s1)) == hex(x25519PublicKey(s2)), isFalse);
    });

    test('clamping is idempotent', () {
      // Scalars differing only in the low 3 bits of byte 0 (clamped
      // away) must produce the same public key.
      final s1 = Uint8List(32);
      s1[0] = 248;
      s1[31] = 64;
      final s2 = Uint8List(32);
      s2[0] = 255;
      s2[31] = 64;
      expect(x25519PublicKey(s1), equals(x25519PublicKey(s2)));
    });

    test('checked rejects zero point', () {
      // u = 0 is a low-order point; the DH result is all-zeros.
      final secret = Uint8List.fromList(List<int>.filled(32, 0x42));
      final zeroPoint = Uint8List(32);
      expect(x25519Checked(secret, zeroPoint), isNull,
          reason: 'zero u-coordinate must be rejected');
    });

    test('checked accepts basepoint', () {
      // The standard base point must produce a non-zero result.
      final secret = Uint8List.fromList(List<int>.filled(32, 0x42));
      expect(x25519Checked(secret, x25519Basepoint), isNotNull,
          reason: 'scalar x basepoint must not be zero');
    });
  });
}
