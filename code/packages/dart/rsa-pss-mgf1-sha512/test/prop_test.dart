/// Property tests for `coding_adventures_rsa_pss_mgf1_sha512`,
/// using the in-lane `pbt` package: prefix consistency,
/// determinism, policy atomicity, and ceiling enforcement — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Uint8List _expand(Uint8List seed, int length, int ceiling) {
  final output = Uint8List(length);
  generateMgf1Sha512Mask(seed, output, Mgf1Sha512Limits(ceiling));
  return output;
}

void main() {
  group('properties', () {
    test('shorter masks are prefixes of longer ones', () {
      final gen = Gen.tuple2(
        Gen.list(64, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.integer(BigInt.zero, BigInt.from(256)),
      );
      _check(
        'prefix',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(7001),
          PbtOptions(numTests: 200, seed: BigInt.from(7001)),
          (rng) => gen.sample(rng),
          (t) {
            final seed = Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            final short = t.$2.toInt();
            final full = _expand(seed, 256, 256);
            final prefix = _expand(seed, short, 256);
            for (var i = 0; i < short; i++) {
              if (prefix[i] != full[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('expansion is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(64, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.integer(BigInt.zero, BigInt.from(256)),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(7002),
          PbtOptions(numTests: 200, seed: BigInt.from(7002)),
          (rng) => gen.sample(rng),
          (t) {
            final seed = Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            final length = t.$2.toInt();
            final a = _expand(seed, length, 256);
            final b = _expand(seed, length, 256);
            if (a.length != b.length) {
              return false;
            }
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('policy failures are atomic', () {
      final gen = Gen.tuple2(
        Gen.list(64, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.tuple2(Gen.integer(BigInt.from(1), BigInt.from(128)),
            Gen.integer(BigInt.from(1), BigInt.from(128))),
      );
      _check(
        'atomic',
        checkProperty<(List<BigInt>, (BigInt, BigInt))>(
          BigInt.from(7003),
          PbtOptions(numTests: 200, seed: BigInt.from(7003)),
          (rng) => gen.sample(rng),
          (t) {
            final seed = Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            final ceiling = t.$2.$1.toInt();
            final length = t.$2.$2.toInt();
            final output = Uint8List.fromList(List.filled(length, 0xa5));
            try {
              generateMgf1Sha512Mask(seed, output, Mgf1Sha512Limits(ceiling));
            } on Mgf1Sha512Error {
              for (var i = 0; i < length; i++) {
                if (output[i] != 0xa5) {
                  return false;
                }
              }
              return length > ceiling;
            }
            return length <= ceiling;
          },
        ),
      );
    });

    test('limits accept exactly 1 through maximum', () {
      final gen =
          Gen.integer(BigInt.from(-5), BigInt.from(maximumMgf1MaskLength + 5));
      _check(
        'ceiling',
        checkProperty<BigInt>(
          BigInt.from(7004),
          PbtOptions(numTests: 200, seed: BigInt.from(7004)),
          (rng) => gen.sample(rng),
          (k) {
            final n = k.toInt();
            // Near-boundary values are vanishingly rare in a
            // uniform draw, so fold them in deterministically.
            final candidates = [
              n,
              maximumMgf1MaskLength,
              maximumMgf1MaskLength + 1,
              0,
              1
            ];
            for (final c in candidates) {
              Object? result;
              try {
                result = Mgf1Sha512Limits(c).maximumMaskBytes;
              } on Mgf1Sha512LimitsError catch (e) {
                result = e.kind;
              } on ArgumentError {
                result = 'negative';
              }
              if (c < 0) {
                if (result != 'negative') {
                  return false;
                }
              } else if (c == 0) {
                if (result is! ZeroMaximumMaskBytes) {
                  return false;
                }
              } else if (c > maximumMgf1MaskLength) {
                if (result is! MaximumMaskTooLong) {
                  return false;
                }
              } else if (result != c) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
