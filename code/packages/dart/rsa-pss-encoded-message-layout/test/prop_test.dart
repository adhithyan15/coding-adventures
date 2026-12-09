/// Property tests for `coding_adventures_rsa_pss_encoded_message_layout`,
/// using the in-lane `pbt` package: layout round-trips,
/// determinism, the decode model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(
    Uint8List encoded, int bits, RsaPssEncodedMessageLayoutPolicy policy) {
  try {
    return decodeRsaPssEncodedMessageLayout(encoded, bits, policy);
  } on RsaPssEncodedMessageLayoutError catch (e) {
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
  'RSA-PSS layout policy error ZeroHashLength',
  'RSA-PSS layout policy error ZeroMaximumEncodedMessageBytes',
  'RSA-PSS layout policy error LengthOverflow',
  'RSA-PSS layout policy error MaximumEncodedMessageTooSmall',
  'RSA-PSS encoded-message layout error EncodedMessageTooLongForPolicy',
  'RSA-PSS encoded-message layout error ZeroEncodedMessageBits',
  'RSA-PSS encoded-message layout error EncodedMessageLengthMismatch',
  'RSA-PSS encoded-message layout error EncodedMessageTooShortForParameters',
  'RSA-PSS encoded-message layout error InvalidTrailerField',
  'RSA-PSS encoded-message layout error NonzeroUnusedHighBits',
];

void main() {
  group('properties', () {
    test('layouts_round_trip', () {
      final hashGen = Gen.integer(BigInt.one, BigInt.from(48));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(32));
      final padGen = Gen.integer(BigInt.zero, BigInt.from(32));
      final unusedGen = Gen.integer(BigInt.zero, BigInt.from(7));
      final firstGen = Gen.integer(BigInt.zero, BigInt.from(255));
      final gen = Gen.tuple2(Gen.tuple3(hashGen, saltGen, padGen),
          Gen.tuple2(unusedGen, firstGen));
      _check(
        'layout-map',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          BigInt.from(11001),
          PbtOptions(numTests: 300, seed: BigInt.from(11001)),
          (rng) => gen.sample(rng),
          (tuple) {
            final hashLength = tuple.$1.$1.toInt();
            final saltLength = tuple.$1.$2.toInt();
            final pad = tuple.$1.$3.toInt();
            final unused = tuple.$2.$1.toInt();
            final first = tuple.$2.$2.toInt() & 0xff;
            final total = hashLength + saltLength + 2 + pad;
            // Keep the first octet clear of the forbidden bits.
            final mask = unused == 0 ? 0x00 : (0xff << (8 - unused)) & 0xff;
            final firstOctet = first & ~mask & 0xff;
            final body = [
              firstOctet,
              ...List<int>.filled(total - 2, 0x33),
              rsaPssTrailerField,
            ];
            final bits = unused == 0 ? total * 8 : total * 8 - unused;
            final policy =
                RsaPssEncodedMessageLayoutPolicy(hashLength, saltLength, total);
            final result = _tryDecode(Uint8List.fromList(body), bits, policy);
            if (result is! ValidatedRsaPssEncodedMessageLayout) {
              return false;
            }
            return result.encodedMessageBits == bits &&
                result.saltLength == saltLength &&
                result.unusedHighBits == unused &&
                result.hash.length == hashLength &&
                result.maskedDataBlock.length == total - hashLength - 1 &&
                _bytesEqual(result.encodedMessage, body);
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final bytesGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final bitsGen = Gen.integer(BigInt.zero, BigInt.from(400));
      final gen = Gen.tuple2(bytesGen, bitsGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(11002),
          PbtOptions(numTests: 300, seed: BigInt.from(11002)),
          (rng) => gen.sample(rng),
          (pair) {
            final encoded =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final bits = pair.$2.toInt();
            final policy = RsaPssEncodedMessageLayoutPolicy(16, 8, 64);
            final a = _tryDecode(encoded, bits, policy);
            final b = _tryDecode(encoded, bits, policy);
            if (a is ValidatedRsaPssEncodedMessageLayout &&
                b is ValidatedRsaPssEncodedMessageLayout) {
              return a.toString() == b.toString() &&
                  a.encodedMessageBits == b.encodedMessageBits &&
                  a.unusedHighBits == b.unusedHighBits;
            }
            return a == b;
          },
        ),
      );
    });

    test('decode_matches_the_model', () {
      final bytesGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final bitsGen = Gen.integer(BigInt.zero, BigInt.from(400));
      final gen = Gen.tuple2(bytesGen, bitsGen);
      _check(
        'layout-model',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(11003),
          PbtOptions(numTests: 500, seed: BigInt.from(11003)),
          (rng) => gen.sample(rng),
          (pair) {
            final input = [for (final b in pair.$1) b.toInt()];
            final bits = pair.$2.toInt();
            const hashLength = 16;
            const minimum = hashLength + 8 + 2;
            final policy = RsaPssEncodedMessageLayoutPolicy(16, 8, 64);
            final result = _tryDecode(Uint8List.fromList(input), bits, policy);
            if (input.length > 64) {
              return result is RsaPssEncodedMessageLayoutError &&
                  result.kind is EncodedMessageTooLongForPolicy;
            }
            if (bits <= 0) {
              return result is RsaPssEncodedMessageLayoutError &&
                  result.kind is ZeroEncodedMessageBits;
            }
            final expected = bits ~/ 8 + (bits % 8 == 0 ? 0 : 1);
            if (input.length != expected) {
              return result is RsaPssEncodedMessageLayoutError &&
                  result.kind is EncodedMessageLengthMismatch;
            }
            if (input.length < minimum) {
              return result is RsaPssEncodedMessageLayoutError &&
                  result.kind is EncodedMessageTooShortForParameters;
            }
            if (input.last != rsaPssTrailerField) {
              return result is RsaPssEncodedMessageLayoutError &&
                  result.kind is InvalidTrailerField;
            }
            final unused = bits % 8 == 0 ? 0 : 8 - bits % 8;
            if (unused != 0) {
              final mask = (0xff << (8 - unused)) & 0xff;
              if (input[0] & mask != 0) {
                return result is RsaPssEncodedMessageLayoutError &&
                    result.kind is NonzeroUnusedHighBits;
              }
            }
            return result is ValidatedRsaPssEncodedMessageLayout;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final bytesGen =
          Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      final bitsGen = Gen.integer(BigInt.zero, BigInt.from(400));
      final gen = Gen.tuple2(bytesGen, bitsGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(11004),
          PbtOptions(numTests: 300, seed: BigInt.from(11004)),
          (rng) => gen.sample(rng),
          (pair) {
            final encoded =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final bits = pair.$2.toInt();
            final policy = RsaPssEncodedMessageLayoutPolicy(16, 8, 64);
            final result = _tryDecode(encoded, bits, policy);
            if (result is ValidatedRsaPssEncodedMessageLayout) {
              return result.toString() == 'ValidatedRsaPssEncodedMessageLayout';
            }
            if (result is! RsaPssEncodedMessageLayoutError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
