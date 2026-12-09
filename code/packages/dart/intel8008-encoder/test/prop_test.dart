/// Property tests for `coding_adventures_intel8008_encoder`,
/// using the in-lane `pbt` package: address round-trips, masking
/// periodicity, opcode positions, and determinism — all with
/// fixed seeds.
library;

import 'package:coding_adventures_intel8008_encoder/intel8008_encoder.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bool _listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('addresses round-trip through jmp and cal', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0x3FFF));
      _check(
        'round-trip',
        checkProperty<BigInt>(
          BigInt.from(6401),
          PbtOptions(numTests: 300, seed: BigInt.from(6401)),
          (rng) => gen.sample(rng),
          (k) {
            final addr = k.toInt();
            for (final bytes in [encodeJmp(addr), encodeCal(addr)]) {
              if (bytes[1] | (bytes[2] << 8) != addr) {
                return false;
              }
              if (bytes[2] & 0xC0 != 0) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('masking is periodic mod 2^14 and 2^8', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(200000));
      _check(
        'periodic',
        checkProperty<BigInt>(
          BigInt.from(6402),
          PbtOptions(numTests: 300, seed: BigInt.from(6402)),
          (rng) => gen.sample(rng),
          (k) {
            final n = k.toInt();
            return _listsEqual(encodeJmp(n + 0x4000), encodeJmp(n)) &&
                _listsEqual(encodeCal(n + 0x4000), encodeCal(n)) &&
                _listsEqual(encodeMviA(n + 256), encodeMviA(n));
          },
        ),
      );
    });

    test('opcodes sit at byte zero', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0xFFFF));
      _check(
        'opcode-position',
        checkProperty<BigInt>(
          BigInt.from(6403),
          PbtOptions(numTests: 300, seed: BigInt.from(6403)),
          (rng) => gen.sample(rng),
          (k) {
            final n = k.toInt();
            return encodeMviA(n)[0] == mviA &&
                encodeJmp(n)[0] == jmp &&
                encodeCal(n)[0] == cal;
          },
        ),
      );
    });

    test('encoding is deterministic', () {
      final gen = Gen.integer(BigInt.from(-5000), BigInt.from(200000));
      _check(
        'determinism',
        checkProperty<BigInt>(
          BigInt.from(6404),
          PbtOptions(numTests: 300, seed: BigInt.from(6404)),
          (rng) => gen.sample(rng),
          (k) {
            final n = k.toInt();
            return _listsEqual(encodeMviA(n), encodeMviA(n)) &&
                _listsEqual(encodeJmp(n), encodeJmp(n)) &&
                _listsEqual(encodeCal(n), encodeCal(n));
          },
        ),
      );
    });
  });
}
