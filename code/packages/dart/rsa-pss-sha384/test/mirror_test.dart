/// Mirror tests for `coding_adventures_rsa_pss_sha384`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind (including payload combinations the
/// reference's fixed profile cannot reach through `validate`).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha384/rsa_pss_mgf1_sha384.dart'
    as mgf1;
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

// Independently generated using Python hashlib:
// mHash = SHA-384("abc"), salt = 00..2f, emBits = 2047, emLen = 256.
// SHA-384(EM) = c1a1b4236090da92309a9ca918f819dec4f5d8e642cae4a59e81b85f44611e8443c8e1f4db2fd9a60c49e11cc70c1da2.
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

RsaPssSha384Limits _limits() => RsaPssSha384Limits(256);

RsaPssSha384Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha384Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha384Error');
}

RsaPssSha384LimitsError _limitsFails(int maximum) {
  try {
    RsaPssSha384Limits(maximum);
  } on RsaPssSha384LimitsError catch (e) {
    return e;
  }
  fail('expected RsaPssSha384LimitsError');
}

void main() {
  group('reference mirrors', () {
    test('validates the independent vector and exposes the full DB', () {
      final encoded = _encodedMessage();
      final scratch = Uint8List.fromList(List.filled(207, 0xa5));

      final validated = validateRsaPssSha384EncodedMessage(
          encoded, 2047, _digest(), scratch, _limits());

      expect(validated.toString(), 'ValidatedRsaPssSha384EncodedMessage');
      expect(scratch.sublist(0, 158), List.filled(158, 0));
      expect(scratch[158], 0x01);
      expect(scratch.sublist(159), List.generate(48, (i) => i));
      expect(_limits().maximumEncodedMessageBytes, 256);
    });

    test('rejects layout and scratch lengths before scratch mutation', () {
      final wrongTrailer = _encodedMessage();
      wrongTrailer[wrongTrailer.length - 1] = 0xbd;
      final scratch = Uint8List.fromList(List.filled(207, 0xa5));
      final layoutError = _fails(() => validateRsaPssSha384EncodedMessage(
          wrongTrailer, 2047, _digest(), scratch, _limits()));
      expect(
          layoutError.kind, const Sha384Layout(layout.InvalidTrailerField()));
      expect(scratch, List.filled(207, 0xa5));

      final shortScratch = Uint8List.fromList(List.filled(206, 0x5a));
      final scratchError = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(), 2047, _digest(), shortScratch, _limits()));
      expect(scratchError.kind, const DataBlockScratchLengthMismatch());
      expect(shortScratch, List.filled(206, 0x5a));
    });

    test('rejects high bits, padding, delimiter, and hash mismatch', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      final scratch = Uint8List(207);
      final highBitError = _fails(() => validateRsaPssSha384EncodedMessage(
          highBit, 2047, _digest(), scratch, _limits()));
      expect(highBitError.kind,
          const Sha384Layout(layout.NonzeroUnusedHighBits()));

      final invalidPadding = _encodedMessage();
      invalidPadding[0] ^= 0x01;
      final paddingError = _fails(() => validateRsaPssSha384EncodedMessage(
          invalidPadding, 2047, _digest(), scratch, _limits()));
      expect(paddingError.kind, const Sha384InvalidPadding());

      final invalidDelimiter = _encodedMessage();
      invalidDelimiter[158] ^= 0x01;
      final delimiterError = _fails(() => validateRsaPssSha384EncodedMessage(
          invalidDelimiter, 2047, _digest(), scratch, _limits()));
      expect(delimiterError.kind, const Sha384InvalidDelimiter());

      final wrongDigest = _digest();
      wrongDigest[47] ^= 0x01;
      final digestError = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(), 2047, wrongDigest, scratch, _limits()));
      expect(digestError.kind, const Sha384HashMismatch());
    });

    test('validates limits and redacts all failures', () {
      final tooSmall = _limitsFails(97);
      expect(tooSmall.kind,
          const Sha384LimitsLayout(layout.MaximumEncodedMessageTooSmall()));

      // The reference pins `usize::MAX` on 64-bit targets; Dart's
      // widest integer is the int64 maximum, which still exceeds
      // the MGF1 domain by far.
      final tooLarge = _limitsFails(0x7fffffffffffffff);
      expect(tooLarge.kind,
          const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong()));

      final scratch = Uint8List(207);
      final error = _fails(() => validateRsaPssSha384EncodedMessage(
          _encodedMessage(),
          2047,
          Uint8List.fromList(List.filled(48, 0x7d)),
          scratch,
          _limits()));
      // Dart has a single rendering channel carrying the
      // reference's `Display` text; both reference renderings
      // carry exactly the kind.
      for (final rendered in [tooSmall.toString(), error.toString()]) {
        expect(rendered, isNot(contains('97')));
        expect(rendered, isNot(contains('0x7d')));
        expect(rendered, isNot(contains('207')));
      }
    });
  });

  group('limits kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha384LimitsErrorKind, String>{
        const Sha384LimitsLayout(layout.ZeroHashLength()):
            'RSA-PSS SHA-384 limits error Layout(ZeroHashLength)',
        const Sha384LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()):
            'RSA-PSS SHA-384 limits error '
                'Layout(ZeroMaximumEncodedMessageBytes)',
        const Sha384LimitsLayout(layout.LengthOverflow()):
            'RSA-PSS SHA-384 limits error Layout(LengthOverflow)',
        const Sha384LimitsLayout(layout.MaximumEncodedMessageTooSmall()):
            'RSA-PSS SHA-384 limits error '
                'Layout(MaximumEncodedMessageTooSmall)',
        const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()):
            'RSA-PSS SHA-384 limits error '
                'MaskGeneration(ZeroMaximumMaskBytes)',
        const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong()):
            'RSA-PSS SHA-384 limits error '
                'MaskGeneration(MaximumMaskTooLong)',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha384LimitsError(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha384LimitsLayout(layout.ZeroHashLength()),
          const Sha384LimitsLayout(layout.ZeroHashLength()));
      expect(const Sha384LimitsLayout(layout.ZeroHashLength()).hashCode,
          const Sha384LimitsLayout(layout.ZeroHashLength()).hashCode);
      expect(const Sha384LimitsLayout(layout.ZeroHashLength()),
          isNot(const Sha384LimitsLayout(layout.LengthOverflow())));
      expect(const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()));
      expect(
          const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode,
          const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode);
      expect(const Sha384LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          isNot(const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha384LimitsLayout(layout.LengthOverflow()),
          isNot(const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong()),
          isNot(const Sha384LimitsLayout(layout.LengthOverflow())));
      expect(
          RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow())),
          isTrue);
      expect(
          RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow()))
              .hashCode,
          RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow()))
              .hashCode);
      expect(
          RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha384LimitsError(
                  const Sha384LimitsMaskGeneration(mgf1.MaximumMaskTooLong())),
          isFalse);
      expect(
          RsaPssSha384LimitsError(
                  const Sha384LimitsLayout(layout.LengthOverflow())) ==
              'x',
          isFalse);
    });

    test('limits values compare and render the nested policies', () {
      final a = RsaPssSha384Limits(256);
      final b = RsaPssSha384Limits(256);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(RsaPssSha384Limits(257)));
      expect(a == 'x', isFalse);
      expect(a.toString(),
          'RsaPssSha384Limits { layout: RsaPssEncodedMessageLayoutPolicy { hash_length: 48, salt_length: 48, maximum_encoded_message_bytes: 256, minimum_encoded_message_bytes: 98 }, mask_generation: Mgf1Sha384Limits { maximum_mask_bytes: 256 } }');
    });
  });

  group('error kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha384ErrorKind, String>{
        const Sha384Layout(layout.EncodedMessageTooLongForPolicy()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(EncodedMessageTooLongForPolicy)',
        const Sha384Layout(layout.ZeroEncodedMessageBits()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(ZeroEncodedMessageBits)',
        const Sha384Layout(layout.EncodedMessageLengthMismatch()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(EncodedMessageLengthMismatch)',
        const Sha384Layout(layout.EncodedMessageTooShortForParameters()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(EncodedMessageTooShortForParameters)',
        const Sha384Layout(layout.InvalidTrailerField()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(InvalidTrailerField)',
        const Sha384Layout(layout.NonzeroUnusedHighBits()):
            'RSA-PSS SHA-384 encoded-message error '
                'Layout(NonzeroUnusedHighBits)',
        const DataBlockScratchLengthMismatch():
            'RSA-PSS SHA-384 encoded-message error '
                'DataBlockScratchLengthMismatch',
        const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()):
            'RSA-PSS SHA-384 encoded-message error '
                'MaskGeneration(MaskTooLongForPolicy)',
        const Sha384InvalidPadding():
            'RSA-PSS SHA-384 encoded-message error InvalidPadding',
        const Sha384InvalidDelimiter():
            'RSA-PSS SHA-384 encoded-message error InvalidDelimiter',
        const Sha384HashMismatch():
            'RSA-PSS SHA-384 encoded-message error HashMismatch',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha384Error(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha384Layout(layout.InvalidTrailerField()),
          const Sha384Layout(layout.InvalidTrailerField()));
      expect(const Sha384Layout(layout.InvalidTrailerField()).hashCode,
          const Sha384Layout(layout.InvalidTrailerField()).hashCode);
      expect(const Sha384Layout(layout.InvalidTrailerField()),
          isNot(const Sha384Layout(layout.NonzeroUnusedHighBits())));
      expect(const Sha384Layout(layout.InvalidTrailerField()),
          isNot(const Sha384InvalidPadding()));
      expect(const DataBlockScratchLengthMismatch(),
          const DataBlockScratchLengthMismatch());
      expect(const DataBlockScratchLengthMismatch().hashCode,
          const DataBlockScratchLengthMismatch().hashCode);
      expect(const DataBlockScratchLengthMismatch(),
          isNot(const Sha384InvalidPadding()));
      expect(const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()),
          const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()));
      expect(const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode,
          const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode);
      expect(const Sha384MaskGeneration(mgf1.MaskTooLongForPolicy()),
          isNot(const Sha384InvalidPadding()));
      expect(const Sha384InvalidPadding(), const Sha384InvalidPadding());
      expect(const Sha384InvalidPadding().hashCode,
          const Sha384InvalidPadding().hashCode);
      expect(const Sha384InvalidDelimiter(), const Sha384InvalidDelimiter());
      expect(const Sha384InvalidDelimiter().hashCode,
          const Sha384InvalidDelimiter().hashCode);
      expect(
          const Sha384InvalidDelimiter(), isNot(const Sha384InvalidPadding()));
      expect(const Sha384HashMismatch(), const Sha384HashMismatch());
      expect(const Sha384HashMismatch().hashCode,
          const Sha384HashMismatch().hashCode);
      expect(const Sha384HashMismatch(), isNot(const Sha384InvalidPadding()));
      expect(
          const Sha384InvalidPadding(), isNot(const Sha384InvalidDelimiter()));
      expect(const Sha384InvalidPadding(), isNot('x'));
      expect(
          RsaPssSha384Error(const Sha384InvalidPadding()) ==
              RsaPssSha384Error(const Sha384InvalidPadding()),
          isTrue);
      expect(RsaPssSha384Error(const Sha384InvalidPadding()).hashCode,
          RsaPssSha384Error(const Sha384InvalidPadding()).hashCode);
      expect(
          RsaPssSha384Error(const Sha384InvalidPadding()) ==
              RsaPssSha384Error(const Sha384HashMismatch()),
          isFalse);
      expect(RsaPssSha384Error(const Sha384InvalidPadding()) == 'x', isFalse);
    });

    test('verdicts compare and render bare', () {
      final scratch = Uint8List(207);
      final first = validateRsaPssSha384EncodedMessage(
          _encodedMessage(), 2047, _digest(), scratch, _limits());
      final second = validateRsaPssSha384EncodedMessage(
          _encodedMessage(), 2047, _digest(), Uint8List(207), _limits());
      expect(first, second);
      expect(first.hashCode, second.hashCode);
      expect(first == 'x', isFalse);
    });
  });
}
