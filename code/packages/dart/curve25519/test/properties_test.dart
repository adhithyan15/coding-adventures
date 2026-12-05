/// Property tests for the curve25519 lane over the in-lane `pbt`
/// package: field laws, encode round-trips, and DH commutativity.
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_curve25519/curve25519.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bool bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Small-limb field elements (staying in loose bounds through one op).
Gen<Fe> feGen() => Gen((rng) {
      return Fe([
        for (var i = 0; i < 5; i++)
          Gen.integer(BigInt.zero, BigInt.from(1 << 50)).sample(rng).toInt(),
      ]);
    });

Gen<Uint8List> bytesGen() => Gen((rng) {
      return Uint8List.fromList([
        for (var i = 0; i < 32; i++) rng.bounded(256),
      ]);
    });

void main() {
  group('properties', () {
    test('field add mul laws hold mod p', () {
      check(
        'field-laws',
        checkProperty<BigInt>(
          BigInt.from(2001),
          PbtOptions(numTests: 200, seed: BigInt.from(2001)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final a = feGen().sample(rng);
            final b = feGen().sample(rng);
            // Commutativity (canonical bytes).
            if (!bytesEqual(feAdd(a, b).toBytes(), feAdd(b, a).toBytes())) {
              return false;
            }
            if (!bytesEqual(feMul(a, b).toBytes(), feMul(b, a).toBytes())) {
              return false;
            }
            // Add/sub inverse.
            if (!bytesEqual(feSub(feAdd(a, b), b).toBytes(), a.toBytes())) {
              return false;
            }
            // Square matches multiply.
            if (!bytesEqual(feSq(a).toBytes(), feMul(a, a).toBytes())) {
              return false;
            }
            // Negation involution.
            if (!bytesEqual(feNeg(feNeg(a)).toBytes(), a.toBytes())) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('encode decode round-trips', () {
      check(
        'codec-rt',
        checkProperty<BigInt>(
          BigInt.from(2002),
          PbtOptions(numTests: 200, seed: BigInt.from(2002)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final src = bytesGen().sample(rng);
            src[31] &= 0x7F;
            return bytesEqual(Fe.fromBytes(src).toBytes(), src);
          },
        ),
      );
    });

    test('diffie-hellman commutes', () {
      check(
        'dh-commute',
        checkProperty<BigInt>(
          BigInt.from(2003),
          PbtOptions(numTests: 12, seed: BigInt.from(2003)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final a = bytesGen().sample(rng);
            final b = bytesGen().sample(rng);
            final pa = x25519PublicKey(a);
            final pb = x25519PublicKey(b);
            return bytesEqual(x25519(a, pb), x25519(b, pa));
          },
        ),
      );
    });

    test('clamped bits do not matter', () {
      check(
        'clamp-law',
        checkProperty<BigInt>(
          BigInt.from(2004),
          PbtOptions(numTests: 12, seed: BigInt.from(2004)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final base = bytesGen().sample(rng);
            Uint8List withLow(int low3) {
              final s = Uint8List.fromList(base);
              s[0] = (s[0] & 0xF8) | (low3 & 0x07);
              return s;
            }

            final k0 = x25519PublicKey(withLow(0));
            for (var low = 1; low < 8; low++) {
              if (!bytesEqual(x25519PublicKey(withLow(low)), k0)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('checked agrees with zero test', () {
      check(
        'checked-law',
        checkProperty<BigInt>(
          BigInt.from(2005),
          PbtOptions(numTests: 12, seed: BigInt.from(2005)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1 << 30)).sample(rng),
          (seed) {
            final rng = SplitMix64(seed);
            final k = bytesGen().sample(rng);
            final u = bytesGen().sample(rng);
            final direct = x25519(k, u);
            final checked = x25519Checked(k, u);
            final isZero = direct.every((byte) => byte == 0);
            if (isZero) return checked == null;
            return checked != null && bytesEqual(checked, direct);
          },
        ),
      );
    });
  });
}
