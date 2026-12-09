/// Mirror tests for `coding_adventures_rsa_pss_sha512`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind (including payload combinations the
/// reference's fixed profile cannot reach through `validate`).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha512/rsa_pss_mgf1_sha512.dart'
    as mgf1;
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

// Independently generated from RFC 8017's algorithm using Python hashlib:
// mHash = SHA-512("abc"), salt = 00..3f, emBits = 2047, emLen = 256.
// SHA-512(EM) = 9279f1d6241807d80035d2b3150e031a7e0e8be635673806d351dda43f0db5a6
//               fbdc05729dc964693baf9582e3ebd369f90dce40b345e269ce7b56dc0fece522.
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

RsaPssSha512Limits _limits() => RsaPssSha512Limits(256);

RsaPssSha512Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha512Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha512Error');
}

RsaPssSha512LimitsError _limitsFails(int maximum) {
  try {
    RsaPssSha512Limits(maximum);
  } on RsaPssSha512LimitsError catch (e) {
    return e;
  }
  fail('expected RsaPssSha512LimitsError');
}

void main() {
  group('reference mirrors', () {
    test('validates the independent vector and exposes the full DB', () {
      final encoded = _encodedMessage();
      final scratch = Uint8List.fromList(List.filled(191, 0xa5));

      final validated = validateRsaPssSha512EncodedMessage(
          encoded, 2047, _digest(), scratch, _limits());

      expect(validated.toString(), 'ValidatedRsaPssSha512EncodedMessage');
      expect(scratch.sublist(0, 126), List.filled(126, 0));
      expect(scratch[126], 0x01);
      expect(scratch.sublist(127), List.generate(64, (i) => i));
      expect(_limits().maximumEncodedMessageBytes, 256);
    });

    test('rejects layout and scratch lengths before scratch mutation', () {
      final wrongTrailer = _encodedMessage();
      wrongTrailer[wrongTrailer.length - 1] = 0xbd;
      final scratch = Uint8List.fromList(List.filled(191, 0xa5));
      final layoutError = _fails(() => validateRsaPssSha512EncodedMessage(
          wrongTrailer, 2047, _digest(), scratch, _limits()));
      expect(
          layoutError.kind, const Sha512Layout(layout.InvalidTrailerField()));
      expect(scratch, List.filled(191, 0xa5));

      final shortScratch = Uint8List.fromList(List.filled(190, 0x5a));
      final scratchError = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(), 2047, _digest(), shortScratch, _limits()));
      expect(scratchError.kind, const DataBlockScratchLengthMismatch());
      expect(shortScratch, List.filled(190, 0x5a));
    });

    test('rejects high bits, padding, delimiter, and hash mismatch', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      final scratch = Uint8List(191);
      final highBitError = _fails(() => validateRsaPssSha512EncodedMessage(
          highBit, 2047, _digest(), scratch, _limits()));
      expect(highBitError.kind,
          const Sha512Layout(layout.NonzeroUnusedHighBits()));

      final invalidPadding = _encodedMessage();
      invalidPadding[0] ^= 0x01;
      final paddingError = _fails(() => validateRsaPssSha512EncodedMessage(
          invalidPadding, 2047, _digest(), scratch, _limits()));
      expect(paddingError.kind, const Sha512InvalidPadding());

      final invalidDelimiter = _encodedMessage();
      invalidDelimiter[126] ^= 0x01;
      final delimiterError = _fails(() => validateRsaPssSha512EncodedMessage(
          invalidDelimiter, 2047, _digest(), scratch, _limits()));
      expect(delimiterError.kind, const Sha512InvalidDelimiter());

      final wrongDigest = _digest();
      wrongDigest[63] ^= 0x01;
      final digestError = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(), 2047, wrongDigest, scratch, _limits()));
      expect(digestError.kind, const Sha512HashMismatch());
    });

    test('validates limits and redacts all failures', () {
      final tooSmall = _limitsFails(129);
      expect(tooSmall.kind,
          const Sha512LimitsLayout(layout.MaximumEncodedMessageTooSmall()));

      // The reference pins `usize::MAX` on 64-bit targets; Dart's
      // widest integer is the int64 maximum, which still exceeds
      // the MGF1 domain by far.
      final tooLarge = _limitsFails(0x7fffffffffffffff);
      expect(tooLarge.kind,
          const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong()));

      final scratch = Uint8List(191);
      final error = _fails(() => validateRsaPssSha512EncodedMessage(
          _encodedMessage(),
          2047,
          Uint8List.fromList(List.filled(64, 0x7d)),
          scratch,
          _limits()));
      // Dart has a single rendering channel carrying the
      // reference's `Display` text; both reference renderings
      // carry exactly the kind.
      for (final rendered in [tooSmall.toString(), error.toString()]) {
        expect(rendered, isNot(contains('129')));
        expect(rendered, isNot(contains('0x7d')));
        expect(rendered, isNot(contains('191')));
      }
    });
  });

  group('limits kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha512LimitsErrorKind, String>{
        const Sha512LimitsLayout(layout.ZeroHashLength()):
            'RSA-PSS SHA-512 limits error Layout(ZeroHashLength)',
        const Sha512LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()):
            'RSA-PSS SHA-512 limits error '
                'Layout(ZeroMaximumEncodedMessageBytes)',
        const Sha512LimitsLayout(layout.LengthOverflow()):
            'RSA-PSS SHA-512 limits error Layout(LengthOverflow)',
        const Sha512LimitsLayout(layout.MaximumEncodedMessageTooSmall()):
            'RSA-PSS SHA-512 limits error '
                'Layout(MaximumEncodedMessageTooSmall)',
        const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()):
            'RSA-PSS SHA-512 limits error '
                'MaskGeneration(ZeroMaximumMaskBytes)',
        const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong()):
            'RSA-PSS SHA-512 limits error '
                'MaskGeneration(MaximumMaskTooLong)',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha512LimitsError(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha512LimitsLayout(layout.ZeroHashLength()),
          const Sha512LimitsLayout(layout.ZeroHashLength()));
      expect(const Sha512LimitsLayout(layout.ZeroHashLength()).hashCode,
          const Sha512LimitsLayout(layout.ZeroHashLength()).hashCode);
      expect(const Sha512LimitsLayout(layout.ZeroHashLength()),
          isNot(const Sha512LimitsLayout(layout.LengthOverflow())));
      expect(const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()));
      expect(
          const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode,
          const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode);
      expect(const Sha512LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          isNot(const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha512LimitsLayout(layout.LengthOverflow()),
          isNot(const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong()),
          isNot(const Sha512LimitsLayout(layout.LengthOverflow())));
      expect(
          RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow())),
          isTrue);
      expect(
          RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow()))
              .hashCode,
          RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow()))
              .hashCode);
      expect(
          RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha512LimitsError(
                  const Sha512LimitsMaskGeneration(mgf1.MaximumMaskTooLong())),
          isFalse);
      expect(
          RsaPssSha512LimitsError(
                  const Sha512LimitsLayout(layout.LengthOverflow())) ==
              'x',
          isFalse);
    });

    test('limits values compare and render the nested policies', () {
      final a = RsaPssSha512Limits(256);
      final b = RsaPssSha512Limits(256);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(RsaPssSha512Limits(257)));
      expect(a == 'x', isFalse);
      expect(a.toString(),
          'RsaPssSha512Limits { layout: RsaPssEncodedMessageLayoutPolicy { hash_length: 64, salt_length: 64, maximum_encoded_message_bytes: 256, minimum_encoded_message_bytes: 130 }, mask_generation: Mgf1Sha512Limits { maximum_mask_bytes: 256 } }');
    });
  });

  group('error kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha512ErrorKind, String>{
        const Sha512Layout(layout.EncodedMessageTooLongForPolicy()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(EncodedMessageTooLongForPolicy)',
        const Sha512Layout(layout.ZeroEncodedMessageBits()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(ZeroEncodedMessageBits)',
        const Sha512Layout(layout.EncodedMessageLengthMismatch()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(EncodedMessageLengthMismatch)',
        const Sha512Layout(layout.EncodedMessageTooShortForParameters()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(EncodedMessageTooShortForParameters)',
        const Sha512Layout(layout.InvalidTrailerField()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(InvalidTrailerField)',
        const Sha512Layout(layout.NonzeroUnusedHighBits()):
            'RSA-PSS SHA-512 encoded-message error '
                'Layout(NonzeroUnusedHighBits)',
        const DataBlockScratchLengthMismatch():
            'RSA-PSS SHA-512 encoded-message error '
                'DataBlockScratchLengthMismatch',
        const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()):
            'RSA-PSS SHA-512 encoded-message error '
                'MaskGeneration(MaskTooLongForPolicy)',
        const Sha512InvalidPadding():
            'RSA-PSS SHA-512 encoded-message error InvalidPadding',
        const Sha512InvalidDelimiter():
            'RSA-PSS SHA-512 encoded-message error InvalidDelimiter',
        const Sha512HashMismatch():
            'RSA-PSS SHA-512 encoded-message error HashMismatch',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha512Error(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha512Layout(layout.InvalidTrailerField()),
          const Sha512Layout(layout.InvalidTrailerField()));
      expect(const Sha512Layout(layout.InvalidTrailerField()).hashCode,
          const Sha512Layout(layout.InvalidTrailerField()).hashCode);
      expect(const Sha512Layout(layout.InvalidTrailerField()),
          isNot(const Sha512Layout(layout.NonzeroUnusedHighBits())));
      expect(const Sha512Layout(layout.InvalidTrailerField()),
          isNot(const Sha512InvalidPadding()));
      expect(const DataBlockScratchLengthMismatch(),
          const DataBlockScratchLengthMismatch());
      expect(const DataBlockScratchLengthMismatch().hashCode,
          const DataBlockScratchLengthMismatch().hashCode);
      expect(const DataBlockScratchLengthMismatch(),
          isNot(const Sha512InvalidPadding()));
      expect(const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()),
          const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()));
      expect(const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode,
          const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode);
      expect(const Sha512MaskGeneration(mgf1.MaskTooLongForPolicy()),
          isNot(const Sha512InvalidPadding()));
      expect(const Sha512InvalidPadding(), const Sha512InvalidPadding());
      expect(const Sha512InvalidPadding().hashCode,
          const Sha512InvalidPadding().hashCode);
      expect(const Sha512InvalidDelimiter(), const Sha512InvalidDelimiter());
      expect(const Sha512InvalidDelimiter().hashCode,
          const Sha512InvalidDelimiter().hashCode);
      expect(
          const Sha512InvalidDelimiter(), isNot(const Sha512InvalidPadding()));
      expect(const Sha512HashMismatch(), const Sha512HashMismatch());
      expect(const Sha512HashMismatch().hashCode,
          const Sha512HashMismatch().hashCode);
      expect(const Sha512HashMismatch(), isNot(const Sha512InvalidPadding()));
      expect(
          const Sha512InvalidPadding(), isNot(const Sha512InvalidDelimiter()));
      expect(const Sha512InvalidPadding(), isNot('x'));
      expect(
          RsaPssSha512Error(const Sha512InvalidPadding()) ==
              RsaPssSha512Error(const Sha512InvalidPadding()),
          isTrue);
      expect(RsaPssSha512Error(const Sha512InvalidPadding()).hashCode,
          RsaPssSha512Error(const Sha512InvalidPadding()).hashCode);
      expect(
          RsaPssSha512Error(const Sha512InvalidPadding()) ==
              RsaPssSha512Error(const Sha512HashMismatch()),
          isFalse);
      expect(RsaPssSha512Error(const Sha512InvalidPadding()) == 'x', isFalse);
    });

    test('verdicts compare and render bare', () {
      final scratch = Uint8List(191);
      final first = validateRsaPssSha512EncodedMessage(
          _encodedMessage(), 2047, _digest(), scratch, _limits());
      final second = validateRsaPssSha512EncodedMessage(
          _encodedMessage(), 2047, _digest(), Uint8List(191), _limits());
      expect(first, second);
      expect(first.hashCode, second.hashCode);
      expect(first == 'x', isFalse);
    });
  });
}
