/// Edge tests for `coding_adventures_rsa_pss_sha384`: digest
/// length checks, limits boundaries, layout wrap-through kinds,
/// scratch sizing, and the zero-unused-bits path.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_sha384/rsa_pss_sha384.dart';
import 'package:test/test.dart';

const _messageDigest = [
  0xcb,
  0x00,
  0x75,
  0x3f,
  0x45,
  0xa3,
  0x5e,
  0x8b,
  0xb5,
  0xa0,
  0x3d,
  0x69,
  0x9a,
  0xc6,
  0x50,
  0x07,
  0x27,
  0x2c,
  0x32,
  0xab,
  0x0e,
  0xde,
  0xd1,
  0x63,
  0x1a,
  0x8b,
  0x60,
  0x5a,
  0x43,
  0xff,
  0x5b,
  0xed,
  0x80,
  0x86,
  0x07,
  0x2b,
  0xa1,
  0xe7,
  0xcc,
  0x23,
  0x58,
  0xba,
  0xec,
  0xa1,
  0x34,
  0xc8,
  0x25,
  0xa7,
];

const _encodedMessageHex =
    '11ea0df527edf009b798116866fb7aa9becee15a4e58c82fea82404247377a97'
    'da309281d3550efae249d82871698c823b255a36baf6a83fbbc3d36969ad6704'
    '1950913562d0fcfc571cbe80cdada4e100944c41b778d43e653c50daa1f56723'
    'a9abec1acbe4edb96ea0cfb775d7218354b00e54259bc3146b5a405bbd92d360'
    '14afb99d115281e633d0fd08402003d529ebbf3e7be6f2de7d9b0de553bd0efa'
    '3b764aba0e2c0af3118322ebd5e4d277aa9bd1b5c255eb5526a588dd2b813437'
    'b7f5c9206bc60fcc7dd3dd1fcb168f61c118f86c5883b515add5653c185ae8c9'
    '2839ce2ce1ad562749b20a3be6d8538d8db8425ffb9df9df1be2bc5320fde6bc';

Uint8List _decodeHex(String hex) {
  final out = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < out.length; i++) {
    out[i] = int.parse(hex.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return out;
}

Uint8List _encodedMessage() => _decodeHex(_encodedMessageHex);

Uint8List _digest() => Uint8List.fromList(_messageDigest);

RsaPssSha384Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha384Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha384Error');
}

void main() {
  group('digest length', () {
    test('non-48-byte digests throw ArgumentError first', () {
      for (final length in [0, 1, 32, 47, 49, 64]) {
        final digest = Uint8List(length);
        // Even a broken trailer must not shadow the argument check.
        final broken = _encodedMessage();
        broken[broken.length - 1] = 0x00;
        expect(
            () => validateRsaPssSha384EncodedMessage(
                broken, 2047, digest, Uint8List(207), RsaPssSha384Limits(256)),
            throwsArgumentError);
      }
    });
  });

  group('limits boundaries', () {
    test('minimum ceiling 98 validates', () {
      expect(RsaPssSha384Limits(98).maximumEncodedMessageBytes, 98);
    });

    test('zero and negative ceilings fail layout validation', () {
      for (final maximum in [0, -1, -256]) {
        try {
          RsaPssSha384Limits(maximum);
          fail('expected RsaPssSha384LimitsError for $maximum');
        } on RsaPssSha384LimitsError catch (e) {
          expect(
              e.kind,
              const Sha384LimitsLayout(
                  layout.ZeroMaximumEncodedMessageBytes()));
        }
      }
    });

    test('ceiling 97 is one below the fixed-profile minimum', () {
      try {
        RsaPssSha384Limits(97);
        fail('expected RsaPssSha384LimitsError');
      } on RsaPssSha384LimitsError catch (e) {
        expect(e.kind,
            const Sha384LimitsLayout(layout.MaximumEncodedMessageTooSmall()));
      }
    });
  });

  group('layout wrap-through', () {
    test('zero encoded-message bits wrap through', () {
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(),
          0,
          _digest(),
          Uint8List(207),
          RsaPssSha384Limits(256)));
      expect(error.kind, const Sha384Layout(layout.ZeroEncodedMessageBits()));
    });

    test('negative encoded-message bits join the zero channel', () {
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(),
          -2047,
          _digest(),
          Uint8List(207),
          RsaPssSha384Limits(256)));
      expect(error.kind, const Sha384Layout(layout.ZeroEncodedMessageBits()));
    });

    test('over-ceiling messages wrap through', () {
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          Uint8List(257),
          2047,
          _digest(),
          Uint8List(207),
          RsaPssSha384Limits(256)));
      expect(error.kind,
          const Sha384Layout(layout.EncodedMessageTooLongForPolicy()));
    });

    test('bit-length mismatches wrap through', () {
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(),
          2039,
          _digest(),
          Uint8List(207),
          RsaPssSha384Limits(256)));
      expect(error.kind,
          const Sha384Layout(layout.EncodedMessageLengthMismatch()));
    });

    test('under-minimum messages wrap through', () {
      final short = Uint8List(97);
      short[96] = 0xbc;
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          short, 776, _digest(), Uint8List(48), RsaPssSha384Limits(256)));
      expect(error.kind,
          const Sha384Layout(layout.EncodedMessageTooShortForParameters()));
    });

    test('empty messages wrap through', () {
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          Uint8List(0),
          2047,
          _digest(),
          Uint8List(207),
          RsaPssSha384Limits(256)));
      expect(error.kind,
          const Sha384Layout(layout.EncodedMessageLengthMismatch()));
    });
  });

  group('scratch sizing', () {
    test('oversized and empty scratch mismatch without mutation', () {
      for (final length in [0, 208, 256]) {
        final scratch = Uint8List.fromList(List.filled(length, 0x3c));
        final error = _fails(() => validateRsaPssSha384EncodedMessage(
            _encodedMessage(),
            2047,
            _digest(),
            scratch,
            RsaPssSha384Limits(256)));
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
      // is exactly the other side of the clearing branch.
      final scratch = Uint8List(207);
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(),
          2048,
          _digest(),
          scratch,
          RsaPssSha384Limits(256)));
      expect(error.kind, const Sha384InvalidPadding());
      expect(scratch[0], 0x80);
      expect(scratch.sublist(1, 158), List.filled(157, 0));
    });

    test('a set top bit is forbidden under emBits 2047 only', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      // Under byte-aligned emBits no high bit is forbidden, so
      // layout passes; the set bit exactly cancels the DB's own
      // set top bit, so the message validates.
      final scratch = Uint8List(207);
      final validated = validateRsaPssSha384EncodedMessage(
          highBit, 2048, _digest(), scratch, RsaPssSha384Limits(256));
      expect(validated.toString(), 'ValidatedRsaPssSha384EncodedMessage');
      expect(scratch.sublist(0, 158), List.filled(158, 0));
      expect(scratch[158], 0x01);
      expect(scratch.sublist(159), List.generate(48, (i) => i));
    });
  });
}
