/// Property tests for `coding_adventures_rsa_pss_data_block_unmask`,
/// using the in-lane `pbt` package: XOR correctness, check
/// ordering, failure atomicity, and determinism — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_data_block_unmask/rsa_pss_data_block_unmask.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('output_is_masked_xor_mask_with_cleared_bits', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(64)),
        Gen.tuple2(Gen.list(1, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
            Gen.integer(BigInt.zero, BigInt.from(7))),
      );
      _check(
        'xor',
        checkProperty<(BigInt, (List<BigInt>, BigInt))>(
          BigInt.from(7601),
          PbtOptions(numTests: 300, seed: BigInt.from(7601)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$1.toInt();
            var masked = [for (final b in t.$2.$1) b.toInt()];
            if (masked.length > length) {
              masked = masked.sublist(0, length);
            }
            while (masked.length < length) {
              masked.add(0);
            }
            final bits = t.$2.$2.toInt();
            final maskBytes = Uint8List.fromList(List.filled(length, 0xFF));
            final output = Uint8List(length);
            final unmasked = unmaskRsaPssDataBlock(Uint8List.fromList(masked),
                maskBytes, output, bits, RsaPssDataBlockUnmaskPolicy(length));
            // XOR with 0xFF complements; then the top `bits` clear.
            for (var i = 0; i < length; i++) {
              var expected = masked[i] ^ 0xFF;
              if (i == 0) {
                expected &= 0xFF >> bits;
              }
              if (unmasked.dataBlock[i] != expected) {
                return false;
              }
            }
            return unmasked.unusedHighBits == bits;
          },
        ),
      );
    });

    test('failures_leave_output_untouched', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(32)),
        Gen.tuple2(Gen.integer(BigInt.zero, BigInt.from(40)),
            Gen.integer(BigInt.zero, BigInt.from(12))),
      );
      _check(
        'atomic',
        checkProperty<(BigInt, (BigInt, BigInt))>(
          BigInt.from(7602),
          PbtOptions(numTests: 300, seed: BigInt.from(7602)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$1.toInt();
            final maskLen = t.$2.$1.toInt();
            final bits = t.$2.$2.toInt();
            final output = Uint8List.fromList(List.filled(length, 0xa5));
            try {
              unmaskRsaPssDataBlock(Uint8List(length), Uint8List(maskLen),
                  output, bits, RsaPssDataBlockUnmaskPolicy(length));
            } on RsaPssDataBlockUnmaskError {
              for (var i = 0; i < length; i++) {
                if (output[i] != 0xa5) {
                  return false;
                }
              }
              return maskLen != length || bits > 7;
            }
            return maskLen == length && bits <= 7;
          },
        ),
      );
    });

    test('empty_check_fires_first', () {
      final gen = Gen.integer(BigInt.from(1), BigInt.from(32));
      _check(
        'empty-first',
        checkProperty<BigInt>(
          BigInt.from(7603),
          PbtOptions(numTests: 200, seed: BigInt.from(7603)),
          (rng) => gen.sample(rng),
          (k) {
            final ceiling = k.toInt();
            try {
              unmaskRsaPssDataBlock(Uint8List(0), Uint8List(5), Uint8List(7),
                  99, RsaPssDataBlockUnmaskPolicy(ceiling));
            } on RsaPssDataBlockUnmaskError catch (e) {
              // Every other check would also fail; empty wins.
              return e.kind is EmptyMaskedDataBlock;
            }
            return false;
          },
        ),
      );
    });

    test('unmasking_is_deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(48)),
        Gen.tuple2(Gen.list(0, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
            Gen.integer(BigInt.zero, BigInt.from(12))),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, (List<BigInt>, BigInt))>(
          BigInt.from(7604),
          PbtOptions(numTests: 300, seed: BigInt.from(7604)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$1.toInt();
            final bytes = [for (final b in t.$2.$1) b.toInt()];
            final bits = t.$2.$2.toInt();
            String run() {
              try {
                final output = Uint8List(length);
                final unmasked = unmaskRsaPssDataBlock(
                    Uint8List.fromList(bytes.length > length
                        ? bytes.sublist(0, length)
                        : bytes),
                    Uint8List.fromList(List.filled(
                        bytes.length > length ? length : bytes.length, 0x3C)),
                    output,
                    bits,
                    RsaPssDataBlockUnmaskPolicy(length));
                return 'OK ${unmasked.dataBlock}';
              } on RsaPssDataBlockUnmaskError catch (e) {
                return 'ERR $e';
              }
            }

            return run() == run();
          },
        ),
      );
    });
  });
}
