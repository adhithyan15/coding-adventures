/// Edge tests for `coding_adventures_rsa_pss_sha512`: digest
/// length checks, limits boundaries, layout wrap-through kinds,
/// scratch sizing, and the zero-unused-bits path.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart';
import 'package:test/test.dart';

const _messageDigest = [
  0xdd,
  0xaf,
  0x35,
  0xa1,
  0x93,
  0x61,
  0x7a,
  0xba,
  0xcc,
  0x41,
  0x73,
  0x49,
  0xae,
  0x20,
  0x41,
  0x31,
  0x12,
  0xe6,
  0xfa,
  0x4e,
  0x89,
  0xa9,
  0x7e,
  0xa2,
  0x0a,
  0x9e,
  0xee,
  0xe6,
  0x4b,
  0x55,
  0xd3,
  0x9a,
  0x21,
  0x92,
  0x99,
  0x2a,
  0x27,
  0x4f,
  0xc1,
  0xa8,
  0x36,
  0xba,
  0x3c,
  0x23,
  0xa3,
  0xfe,
  0xeb,
  0xbd,
  0x45,
  0x4d,
  0x44,
  0x23,
  0x64,
  0x3c,
  0xe8,
  0x0e,
  0x2a,
  0x9a,
  0xc9,
  0x4f,
  0xa5,
  0x4c,
  0xa4,
  0x9f,
];

const _encodedMessageHex =
    '62d8cce9dc62fdd7ffedc682ec673896e5443defb2969ffda43b97af3875b6f4'
    'e349ceef25a40dd136d4c71a048bab5b309ddfb75f849818f96bb136ba887fc0'
    'b914d5afd444fb4d2eb981876f5b107ef024fb7fe4c870723600fbf9d0c32ed'
    '43230930c3f1b209588aa432d417b736ed49bff0661b2ff7a8b8722289b2e64'
    'abcfa8d76f3764396b8648788ccf4f661eee67507a5955c53936ccde89798917'
    '159c7bf5ccaa6fc6e5bac3e3a63dcd365efdba4219c28dd886ef0ace9d5e563'
    'f0c3c780980a3192fbe6e8b29b7e02ec9a30c82e23e0dbb31c9f42fd6ed233'
    '2cf14cd5eb228386c4e009bb7688026611ddb171d20a91d5b474416492c83b01'
    'c00bc';

Uint8List _decodeHex(String hex) {
  final out = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < out.length; i++) {
    out[i] = int.parse(hex.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return out;
}

Uint8List _encodedMessage() => _decodeHex(_encodedMessageHex);

Uint8List _digest() => Uint8List.fromList(_messageDigest);

RsaPssSha512Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha512Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha512Error');
}

void main() {
  group('digest length', () {
    test('non-64-byte digests throw ArgumentError first', () {
      for (final length in [0, 1, 32, 48, 63, 65, 96]) {
        final digest = Uint8List(length);
        // Even a broken trailer must not shadow the argument check.
        final broken = _encodedMessage();
        broken[broken.length - 1] = 0x00;
        expect(
            () => validateRsaPssSha512EncodedMessage(
                broken, 2047, digest, Uint8List(191), RsaPssSha512Limits(256)),
            throwsArgumentError);
      }
    });
  });

  group('limits boundaries', () {
    test('minimum ceiling 130 validates', () {
      expect(RsaPssSha512Limits(130).maximumEncodedMessageBytes, 130);
    });

    test('zero and negative ceilings fail layout validation', () {
      for (final maximum in [0, -1, -256]) {
        try {
          RsaPssSha512Limits(maximum);
          fail('expected RsaPssSha512LimitsError for $maximum');
        } on RsaPssSha512LimitsError catch (e) {
          expect(
              e.kind,
              const Sha512LimitsLayout(
                  layout.ZeroMaximumEncodedMessageBytes()));
        }
      }
    });

    test('ceiling 129 is one below the fixed-profile minimum', () {
      try {
        RsaPssSha512Limits(129);
        fail('expected RsaPssSha512LimitsError');
      } on RsaPssSha512LimitsError catch (e) {
        expect(e.kind,
            const Sha512LimitsLayout(layout.MaximumEncodedMessageTooSmall()));
      }
    });
  });

  group('layout wrap-through', () {
    test('zero encoded-message bits wrap through', () {
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(),
          0,
          _digest(),
          Uint8List(191),
          RsaPssSha512Limits(256)));
      expect(error.kind, const Sha512Layout(layout.ZeroEncodedMessageBits()));
    });

    test('negative encoded-message bits join the zero channel', () {
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(),
          -2047,
          _digest(),
          Uint8List(191),
          RsaPssSha512Limits(256)));
      expect(error.kind, const Sha512Layout(layout.ZeroEncodedMessageBits()));
    });

    test('over-ceiling messages wrap through', () {
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          Uint8List(257),
          2047,
          _digest(),
          Uint8List(191),
          RsaPssSha512Limits(256)));
      expect(error.kind,
          const Sha512Layout(layout.EncodedMessageTooLongForPolicy()));
    });

    test('bit-length mismatches wrap through', () {
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(),
          2039,
          _digest(),
          Uint8List(191),
          RsaPssSha512Limits(256)));
      expect(error.kind,
          const Sha512Layout(layout.EncodedMessageLengthMismatch()));
    });

    test('under-minimum messages wrap through', () {
      final short = Uint8List(129);
      short[128] = 0xbc;
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          short, 1032, _digest(), Uint8List(64), RsaPssSha512Limits(256)));
      expect(error.kind,
          const Sha512Layout(layout.EncodedMessageTooShortForParameters()));
    });

    test('empty messages wrap through', () {
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          Uint8List(0),
          2047,
          _digest(),
          Uint8List(191),
          RsaPssSha512Limits(256)));
      expect(error.kind,
          const Sha512Layout(layout.EncodedMessageLengthMismatch()));
    });
  });

  group('scratch sizing', () {
    test('oversized and empty scratch mismatch without mutation', () {
      for (final length in [0, 192, 256]) {
        final scratch = Uint8List.fromList(List.filled(length, 0x3c));
        final error = _fails(() => validateRsaPssSha512EncodedMessage(
            _encodedMessage(),
            2047,
            _digest(),
            scratch,
            RsaPssSha512Limits(256)));
        expect(error.kind, const DataBlockScratchLengthMismatch());
        expect(scratch, List.filled(length, 0x3c));
      }
    });
  });

  group('unused high bits', () {
    test('byte-aligned emBits skip the high-bit clearing', () {
      // emBits = 2048 over the 256-byte vector leaves zero unused
      // high bits, so no clearing happens. This vector's
      // unmasked DB top bit is set (random-but-cleared under
      // emBits 2047 per RFC 8017), so padding fails here — which
      // is exactly the other side of the clearing branch. Both
      // verdicts below agree with the Rust reference in the
      // twin-driver differential.
      final scratch = Uint8List(191);
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(),
          2048,
          _digest(),
          scratch,
          RsaPssSha512Limits(256)));
      expect(error.kind, const Sha512InvalidPadding());
      expect(scratch[0], 0x80);
      expect(scratch.sublist(1, 126), List.filled(125, 0));
    });

    test('a set top bit is forbidden under emBits 2047 only', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      // Under byte-aligned emBits no high bit is forbidden, so
      // layout passes; the set bit exactly cancels the DB's own
      // set top bit, so the message validates.
      final scratch = Uint8List(191);
      final validated = validateRsaPssSha512EncodedMessage(
          highBit, 2048, _digest(), scratch, RsaPssSha512Limits(256));
      expect(validated.toString(), 'ValidatedRsaPssSha512EncodedMessage');
      expect(scratch.sublist(0, 126), List.filled(126, 0));
      expect(scratch[126], 0x01);
      expect(scratch.sublist(127), List.generate(64, (i) => i));
    });
  });
}
