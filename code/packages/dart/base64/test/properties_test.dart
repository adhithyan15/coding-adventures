/// Property tests for `coding_adventures_base64`, using the in-lane `pbt`
/// package: round-trips over random bytes on all four alphabets, length
/// helper agreement, pad/no-pad correspondence, the closed error
/// vocabulary over hostile text, and determinism — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_base64/base64.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

final alphabets = [standard, standardNoPad, urlSafe, urlSafeNoPad];

/// Runs [fn] and returns 'ok:<value>', 'err:<debug>', or 'threw:<error>'.
String outcomeOf(String Function() fn) {
  try {
    return 'ok:${fn()}';
  } on DecodeError catch (e) {
    return 'err:${e.debugName}';
  } catch (e) {
    return 'threw:$e';
  }
}

void main() {
  group('properties', () {
    test('random bytes round-trip on every alphabet', () {
      check(
        'round-trip',
        checkProperty<Uint8List>(
          BigInt.from(5301),
          PbtOptions(numTests: 400, seed: BigInt.from(5301)),
          (rng) => Gen.bytes(0, 96).sample(rng),
          (input) {
            for (final alphabet in alphabets) {
              if (!_bytesEqual(
                  decode(encode(input, alphabet), alphabet), input)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('encoded length agrees with reality', () {
      check(
        'encoded-len',
        checkProperty<Uint8List>(
          BigInt.from(5302),
          PbtOptions(numTests: 400, seed: BigInt.from(5302)),
          (rng) => Gen.bytes(0, 96).sample(rng),
          (input) {
            for (final alphabet in alphabets) {
              final encoded = encode(input, alphabet);
              if (encoded.length != encodedLen(input.length, alphabet)) {
                return false;
              }
              if (decodedLenEstimate(encoded.length) < input.length) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('no-pad output is padded output without the equals', () {
      check(
        'pad-correspondence',
        checkProperty<Uint8List>(
          BigInt.from(5303),
          PbtOptions(numTests: 400, seed: BigInt.from(5303)),
          (rng) => Gen.bytes(0, 96).sample(rng),
          (input) {
            final pairs = [
              (standard, standardNoPad),
              (urlSafe, urlSafeNoPad),
            ];
            for (final (padded, unpadded) in pairs) {
              final withPad = encode(input, padded);
              final withoutPad = encode(input, unpadded);
              final stripped = withPad.replaceAll(RegExp(r'=+$'), '');
              if (withoutPad != stripped) {
                return false;
              }
              if (!_bytesEqual(decode(withoutPad, unpadded), input)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('hostile text fails closed with decode errors only', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(5304),
          PbtOptions(numTests: 500, seed: BigInt.from(5304)),
          (rng) => Gen.bytes(0, 48)
              .map((bytes) => String.fromCharCodes(bytes))
              .sample(rng),
          (input) {
            for (final alphabet in alphabets) {
              final outcome = outcomeOf(() => '${decode(input, alphabet)}');
              if (!outcome.startsWith('ok:') && !outcome.startsWith('err:')) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('decode is deterministic over hostile text', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(5305),
          PbtOptions(numTests: 500, seed: BigInt.from(5305)),
          (rng) => Gen.bytes(0, 48)
              .map((bytes) => String.fromCharCodes(bytes))
              .sample(rng),
          (input) {
            String run() => alphabets
                .map((alphabet) => outcomeOf(() {
                      final decoded = decode(input, alphabet);
                      return '${decoded.length}:${encode(decoded, alphabet)}';
                    }))
                .join('|');
            return run() == run();
          },
        ),
      );
    });
  });
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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
