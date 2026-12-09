/// Property tests for `coding_adventures_ge225_encoder`,
/// using the in-lane `pbt` package: packing shape,
/// round-trips, and the decode model — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_ge225_encoder/ge225_encoder.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

final _immediateEncoders = <(Uint8List Function(int), int)>[
  (encodeLda, ldaOpcodeNibble),
  (encodeBr, brOpcodeNibble),
  (encodeBnz, bnzOpcodeNibble),
  (encodeBz, bzOpcodeNibble),
  (encodeBmi, bmiOpcodeNibble),
  (encodeJsr, jsrOpcodeNibble),
];

final _registerEncoders = <(Uint8List Function(int), int)>[
  (encodeSta, staOpcodeNibble),
  (encodeLd, ldOpcodeNibble),
  (encodeAdd, addOpcodeNibble),
  (encodeSub, subOpcodeNibble),
];

void main() {
  group('properties', () {
    test('immediate words pack big-endian under the nibble', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(5)),
        Gen.integer(_b(0), _b(65535)),
      );
      _check(
        'immediate packing',
        checkProperty<(BigInt, BigInt)>(
          _b(13001),
          PbtOptions(numTests: 400, seed: _b(13001)),
          (rng) => gen.sample(rng),
          (t) {
            final (encode, nibble) = _immediateEncoders[t.$1.toInt()];
            final value = t.$2.toInt();
            final word = encode(value);
            return word.length == 3 &&
                word[0] == nibble &&
                word[1] == value ~/ 256 &&
                word[2] == value % 256;
          },
        ),
      );
    });

    test('register words carry the masked index in byte 2', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(3)),
        Gen.integer(_b(0), _b(255)),
      );
      _check(
        'register packing',
        checkProperty<(BigInt, BigInt)>(
          _b(13002),
          PbtOptions(numTests: 400, seed: _b(13002)),
          (rng) => gen.sample(rng),
          (t) {
            final (encode, nibble) = _registerEncoders[t.$1.toInt()];
            final r = t.$2.toInt();
            final word = encode(r);
            return word.length == 3 &&
                word[0] == nibble &&
                word[1] == 0 &&
                word[2] == r % 16;
          },
        ),
      );
    });

    test('every encoder round-trips through decode', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(9)),
        Gen.integer(_b(0), _b(65535)),
      );
      final all = [..._immediateEncoders, ..._registerEncoders];
      _check(
        'round-trip',
        checkProperty<(BigInt, BigInt)>(
          _b(13003),
          PbtOptions(numTests: 400, seed: _b(13003)),
          (rng) => gen.sample(rng),
          (t) {
            final (encode, nibble) = all[t.$1.toInt()];
            final value = t.$2.toInt();
            final decoded = decodeWord(encode(value));
            final expected = t.$1.toInt() < 6 ? value : value % 16;
            return decoded.opcode == nibble && decoded.payload == expected;
          },
        ),
      );
    });

    test('decode matches the shift-or model on random words', () {
      final gen = Gen.bytes(3, 3);
      _check(
        'decode model',
        checkProperty<Uint8List>(
          _b(13004),
          PbtOptions(numTests: 400, seed: _b(13004)),
          (rng) => gen.sample(rng),
          (word) {
            final decoded = decodeWord(word);
            return decoded.opcode == word[0] % 16 &&
                decoded.payload == word[1] * 256 + word[2];
          },
        ),
      );
    });
  });
}
