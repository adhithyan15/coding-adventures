/// Edge tests for `coding_adventures_rsa_pss_sha256`: digest
/// length checks, limits boundaries, layout wrap-through kinds,
/// scratch sizing, and the zero-unused-bits path.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha256/rsa_pss_sha256.dart';
import 'package:test/test.dart';

const _messageDigest = [
  0xba,
  0x78,
  0x16,
  0xbf,
  0x8f,
  0x01,
  0xcf,
  0xea,
  0x41,
  0x41,
  0x40,
  0xde,
  0x5d,
  0xae,
  0x22,
  0x23,
  0xb0,
  0x03,
  0x61,
  0xa3,
  0x96,
  0x17,
  0x7a,
  0x9c,
  0xb4,
  0x10,
  0xff,
  0x61,
  0xf2,
  0x00,
  0x15,
  0xad,
];

const _encodedMessageHex =
    '5461d181ca04b8245926d45f0d349a5190e90cb955e6df200175f91abb966d9d'
    '6b4de159d029dad206b022b150b8d077472dadf99581d5c8f084ec7bb467788e'
    '0ecccb6e2d9686a429b6cd0bcf3f58812cf1f409c5116aef41d291bbd898cf1'
    'cc63aee3bad8ea6cb0837e9589ca8a22500d84e3ef16aae917b98947fdc20079'
    '357066d7b69cacc8010afcedaf51955c9bc0c54274df63bdac3ed67749ca3e03'
    '5836f50dbcc3be18afb44024184bf5e70b62594a1edf416b6a721fe4e0907c2e'
    'b7f465712e45885c4c77b6a3570661a48fcce1ee75afa19008e25e5a032e43b'
    'f3fafa6580f36ad92f340631f3a4d18cc67aa34ad64f706021d6f1634d5b020e'
    'bc';

Uint8List _decodeHex(String hex) {
  final out = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < out.length; i++) {
    out[i] = int.parse(hex.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return out;
}

Uint8List _encodedMessage() => _decodeHex(_encodedMessageHex);

Uint8List _digest() => Uint8List.fromList(_messageDigest);

RsaPssSha256Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha256Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha256Error');
}

void main() {
  group('digest length', () {
    test('non-32-byte digests throw ArgumentError first', () {
      for (final length in [0, 1, 31, 33, 64]) {
        final digest = Uint8List(length);
        // Even a broken trailer must not shadow the argument check.
        final broken = _encodedMessage();
        broken[broken.length - 1] = 0x00;
        expect(
            () => validateRsaPssSha256EncodedMessage(
                broken, 2047, digest, Uint8List(223), RsaPssSha256Limits(256)),
            throwsArgumentError);
      }
    });
  });

  group('limits boundaries', () {
    test('minimum ceiling 66 validates', () {
      expect(RsaPssSha256Limits(66).maximumEncodedMessageBytes, 66);
    });

    test('zero and negative ceilings fail layout validation', () {
      for (final maximum in [0, -1, -256]) {
        try {
          RsaPssSha256Limits(maximum);
          fail('expected RsaPssSha256LimitsError for $maximum');
        } on RsaPssSha256LimitsError catch (e) {
          expect(
              e.kind,
              const Sha256LimitsLayout(
                  layout.ZeroMaximumEncodedMessageBytes()));
        }
      }
    });

    test('ceiling 65 is one below the fixed-profile minimum', () {
      try {
        RsaPssSha256Limits(65);
        fail('expected RsaPssSha256LimitsError');
      } on RsaPssSha256LimitsError catch (e) {
        expect(e.kind,
            const Sha256LimitsLayout(layout.MaximumEncodedMessageTooSmall()));
      }
    });
  });

  group('layout wrap-through', () {
    test('zero encoded-message bits wrap through', () {
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(),
          0,
          _digest(),
          Uint8List(223),
          RsaPssSha256Limits(256)));
      expect(error.kind, const Sha256Layout(layout.ZeroEncodedMessageBits()));
    });

    test('negative encoded-message bits join the zero channel', () {
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(),
          -2047,
          _digest(),
          Uint8List(223),
          RsaPssSha256Limits(256)));
      expect(error.kind, const Sha256Layout(layout.ZeroEncodedMessageBits()));
    });

    test('over-ceiling messages wrap through', () {
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          Uint8List(257),
          2047,
          _digest(),
          Uint8List(223),
          RsaPssSha256Limits(256)));
      expect(error.kind,
          const Sha256Layout(layout.EncodedMessageTooLongForPolicy()));
    });

    test('bit-length mismatches wrap through', () {
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(),
          2039,
          _digest(),
          Uint8List(223),
          RsaPssSha256Limits(256)));
      expect(error.kind,
          const Sha256Layout(layout.EncodedMessageLengthMismatch()));
    });

    test('under-minimum messages wrap through', () {
      final short = Uint8List(65);
      short[64] = 0xbc;
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          short, 520, _digest(), Uint8List(32), RsaPssSha256Limits(256)));
      expect(error.kind,
          const Sha256Layout(layout.EncodedMessageTooShortForParameters()));
    });

    test('empty messages wrap through', () {
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          Uint8List(0),
          2047,
          _digest(),
          Uint8List(223),
          RsaPssSha256Limits(256)));
      expect(error.kind,
          const Sha256Layout(layout.EncodedMessageLengthMismatch()));
    });
  });

  group('scratch sizing', () {
    test('oversized and empty scratch mismatch without mutation', () {
      for (final length in [0, 224, 256]) {
        final scratch = Uint8List.fromList(List.filled(length, 0x3c));
        final error = _fails(() => validateRsaPssSha256EncodedMessage(
            _encodedMessage(),
            2047,
            _digest(),
            scratch,
            RsaPssSha256Limits(256)));
        expect(error.kind, const DataBlockScratchLengthMismatch());
        expect(scratch, List.filled(length, 0x3c));
      }
    });
  });

  group('unused high bits', () {
    test('byte-aligned emBits skip the high-bit clearing', () {
      // emBits = 2048 over the 256-byte vector leaves zero unused
      // high bits; the unmasked DB is identical, so the vector
      // validates through the other side of the clearing branch.
      final scratch = Uint8List(223);
      final validated = validateRsaPssSha256EncodedMessage(
          _encodedMessage(), 2048, _digest(), scratch, RsaPssSha256Limits(256));
      expect(validated.toString(), 'ValidatedRsaPssSha256EncodedMessage');
      expect(scratch.sublist(0, 190), List.filled(190, 0));
      expect(scratch[190], 0x01);
      expect(scratch.sublist(191), List.generate(32, (i) => i));
    });

    test('a set top bit is forbidden under emBits 2047 only', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      // Under byte-aligned emBits no high bit is forbidden, so
      // layout passes and the verdict moves past layout.
      final scratch = Uint8List(223);
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          highBit, 2048, _digest(), scratch, RsaPssSha256Limits(256)));
      expect(error.kind, isNot(isA<Sha256Layout>()));
    });
  });
}
