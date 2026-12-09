/// Property tests for `coding_adventures_rsa_pss_data_block`,
/// using the in-lane `pbt` package: block round-trips,
/// determinism, the validation model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_data_block/rsa_pss_data_block.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryValidate(Uint8List block, RsaPssDataBlockPolicy policy) {
  try {
    return validateRsaPssDataBlock(block, policy);
  } on RsaPssDataBlockError catch (e) {
    return e;
  }
}

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

const _messages = [
  'RSA-PSS data-block policy error ZeroMaximumDataBlockBytes',
  'RSA-PSS data-block policy error LengthOverflow',
  'RSA-PSS data-block policy error MaximumDataBlockTooSmall',
  'RSA-PSS data-block error DataBlockTooLongForPolicy',
  'RSA-PSS data-block error DataBlockTooShortForSalt',
  'RSA-PSS data-block error NonzeroPaddingString',
  'RSA-PSS data-block error InvalidDelimiter',
];

void main() {
  group('properties', () {
    test('blocks_round_trip', () {
      final saltGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final paddingGen = Gen.integer(BigInt.zero, BigInt.from(32));
      final gen = Gen.tuple2(saltGen, paddingGen);
      _check(
        'block-map',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(10701),
          PbtOptions(numTests: 300, seed: BigInt.from(10701)),
          (rng) => gen.sample(rng),
          (pair) {
            final salt = [for (final b in pair.$1) b.toInt()];
            final padding = pair.$2.toInt();
            final block = [
              ...List<int>.filled(padding, 0),
              rsaPssDataBlockDelimiter,
              ...salt,
            ];
            final policy = RsaPssDataBlockPolicy(salt.length, block.length);
            final result = _tryValidate(Uint8List.fromList(block), policy);
            if (result is! ValidatedRsaPssDataBlock) {
              return false;
            }
            return result.paddingStringLength == padding &&
                _bytesEqual(result.salt, salt) &&
                _bytesEqual(result.dataBlock, block);
          },
        ),
      );
    });

    test('validation is deterministic', () {
      final blockGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(16));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(48));
      final gen = Gen.tuple3(blockGen, saltGen, limitGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(10702),
          PbtOptions(numTests: 300, seed: BigInt.from(10702)),
          (rng) => gen.sample(rng),
          (triple) {
            final block =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            RsaPssDataBlockPolicy policy;
            try {
              policy =
                  RsaPssDataBlockPolicy(triple.$2.toInt(), triple.$3.toInt());
            } on RsaPssDataBlockPolicyError {
              return true;
            }
            final a = _tryValidate(block, policy);
            final b = _tryValidate(block, policy);
            if (a is ValidatedRsaPssDataBlock &&
                b is ValidatedRsaPssDataBlock) {
              return a.paddingStringLength == b.paddingStringLength &&
                  _bytesEqual(a.salt, b.salt.toList()) &&
                  a.toString() == b.toString();
            }
            return a == b;
          },
        ),
      );
    });

    test('validation_matches_the_model', () {
      final blockGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(16));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(48));
      final gen = Gen.tuple3(blockGen, saltGen, limitGen);
      _check(
        'block-model',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(10703),
          PbtOptions(numTests: 500, seed: BigInt.from(10703)),
          (rng) => gen.sample(rng),
          (triple) {
            final block = [for (final b in triple.$1) b.toInt()];
            final saltLength = triple.$2.toInt();
            final maximum = triple.$3.toInt();
            RsaPssDataBlockPolicy policy;
            try {
              policy = RsaPssDataBlockPolicy(saltLength, maximum);
            } on RsaPssDataBlockPolicyError {
              // Policy outcomes are pinned by unit tests; the
              // model covers validation.
              return true;
            }
            final result = _tryValidate(Uint8List.fromList(block), policy);
            if (block.length > maximum) {
              return result is RsaPssDataBlockError &&
                  result.kind is DataBlockTooLongForPolicy;
            }
            if (block.length < saltLength + 1) {
              return result is RsaPssDataBlockError &&
                  result.kind is DataBlockTooShortForSalt;
            }
            final delimiter = block.length - saltLength - 1;
            for (var index = 0; index < delimiter; index++) {
              if (block[index] != 0) {
                return result is RsaPssDataBlockError &&
                    result.kind is NonzeroPaddingString;
              }
            }
            if (block[delimiter] != rsaPssDataBlockDelimiter) {
              return result is RsaPssDataBlockError &&
                  result.kind is InvalidDelimiter;
            }
            return result is ValidatedRsaPssDataBlock &&
                result.paddingStringLength == delimiter &&
                _bytesEqual(result.salt, block.sublist(delimiter + 1));
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final blockGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(16));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(48));
      final gen = Gen.tuple3(blockGen, saltGen, limitGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(10704),
          PbtOptions(numTests: 300, seed: BigInt.from(10704)),
          (rng) => gen.sample(rng),
          (triple) {
            final block =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            RsaPssDataBlockPolicy policy;
            try {
              policy =
                  RsaPssDataBlockPolicy(triple.$2.toInt(), triple.$3.toInt());
            } on RsaPssDataBlockPolicyError {
              return true;
            }
            final result = _tryValidate(block, policy);
            if (result is ValidatedRsaPssDataBlock) {
              return result.toString() == 'ValidatedRsaPssDataBlock';
            }
            if (result is! RsaPssDataBlockError &&
                result is! RsaPssDataBlockPolicyError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
