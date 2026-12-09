/// Mirror tests for `coding_adventures_rsa_pss_sha256`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind (including payload combinations the
/// reference's fixed profile cannot reach through `validate`).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart'
    as layout;
import 'package:coding_adventures_rsa_pss_mgf1_sha256/rsa_pss_mgf1_sha256.dart'
    as mgf1;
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

// Independently generated from RFC 8017's algorithm using Python hashlib:
// mHash = SHA-256("abc"), salt = 00..1f, emBits = 2047, emLen = 256.
// SHA-256(EM) = 943a9713b79c1f8412971478372b475f61734faca8306f5e3eefe91a288abf83.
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

RsaPssSha256Limits _limits() => RsaPssSha256Limits(256);

RsaPssSha256Error _fails(void Function() run) {
  try {
    run();
  } on RsaPssSha256Error catch (e) {
    return e;
  }
  fail('expected RsaPssSha256Error');
}

RsaPssSha256LimitsError _limitsFails(int maximum) {
  try {
    RsaPssSha256Limits(maximum);
  } on RsaPssSha256LimitsError catch (e) {
    return e;
  }
  fail('expected RsaPssSha256LimitsError');
}

void main() {
  group('reference mirrors', () {
    test('validates the independent vector and exposes the full DB', () {
      final encoded = _encodedMessage();
      final scratch = Uint8List.fromList(List.filled(223, 0xa5));

      final validated = validateRsaPssSha256EncodedMessage(
          encoded, 2047, _digest(), scratch, _limits());

      expect(validated.toString(), 'ValidatedRsaPssSha256EncodedMessage');
      expect(scratch.sublist(0, 190), List.filled(190, 0));
      expect(scratch[190], 0x01);
      expect(scratch.sublist(191), List.generate(32, (i) => i));
      expect(_limits().maximumEncodedMessageBytes, 256);
    });

    test('rejects layout and scratch lengths before scratch mutation', () {
      final wrongTrailer = _encodedMessage();
      wrongTrailer[wrongTrailer.length - 1] = 0xbd;
      final scratch = Uint8List.fromList(List.filled(223, 0xa5));
      final layoutError = _fails(() => validateRsaPssSha256EncodedMessage(
          wrongTrailer, 2047, _digest(), scratch, _limits()));
      expect(
          layoutError.kind, const Sha256Layout(layout.InvalidTrailerField()));
      expect(scratch, List.filled(223, 0xa5));

      final shortScratch = Uint8List.fromList(List.filled(222, 0x5a));
      final scratchError = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(), 2047, _digest(), shortScratch, _limits()));
      expect(scratchError.kind, const DataBlockScratchLengthMismatch());
      expect(shortScratch, List.filled(222, 0x5a));
    });

    test('rejects high bits, padding, delimiter, and hash mismatch', () {
      final highBit = _encodedMessage();
      highBit[0] |= 0x80;
      final scratch = Uint8List(223);
      final highBitError = _fails(() => validateRsaPssSha256EncodedMessage(
          highBit, 2047, _digest(), scratch, _limits()));
      expect(highBitError.kind,
          const Sha256Layout(layout.NonzeroUnusedHighBits()));

      final invalidPadding = _encodedMessage();
      invalidPadding[0] ^= 0x01;
      final paddingError = _fails(() => validateRsaPssSha256EncodedMessage(
          invalidPadding, 2047, _digest(), scratch, _limits()));
      expect(paddingError.kind, const Sha256InvalidPadding());

      final invalidDelimiter = _encodedMessage();
      invalidDelimiter[190] ^= 0x01;
      final delimiterError = _fails(() => validateRsaPssSha256EncodedMessage(
          invalidDelimiter, 2047, _digest(), scratch, _limits()));
      expect(delimiterError.kind, const Sha256InvalidDelimiter());

      final wrongDigest = _digest();
      wrongDigest[31] ^= 0x01;
      final digestError = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(), 2047, wrongDigest, scratch, _limits()));
      expect(digestError.kind, const Sha256HashMismatch());
    });

    test('validates limits and redacts all failures', () {
      final tooSmall = _limitsFails(65);
      expect(tooSmall.kind,
          const Sha256LimitsLayout(layout.MaximumEncodedMessageTooSmall()));

      // The reference pins `usize::MAX` on 64-bit targets; Dart's
      // widest integer is the int64 maximum, which still exceeds
      // the MGF1 domain by far.
      final tooLarge = _limitsFails(0x7fffffffffffffff);
      expect(tooLarge.kind,
          const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong()));

      final scratch = Uint8List(223);
      final error = _fails(() => validateRsaPssSha256EncodedMessage(
          _encodedMessage(),
          2047,
          Uint8List.fromList(List.filled(32, 0x7d)),
          scratch,
          _limits()));
      // Dart has a single rendering channel carrying the
      // reference's `Display` text; both reference renderings
      // carry exactly the kind.
      for (final rendered in [tooSmall.toString(), error.toString()]) {
        expect(rendered, isNot(contains('65')));
        expect(rendered, isNot(contains('0x7d')));
        expect(rendered, isNot(contains('223')));
      }
    });
  });

  group('limits kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha256LimitsErrorKind, String>{
        const Sha256LimitsLayout(layout.ZeroHashLength()):
            'RSA-PSS SHA-256 limits error Layout(ZeroHashLength)',
        const Sha256LimitsLayout(layout.ZeroMaximumEncodedMessageBytes()):
            'RSA-PSS SHA-256 limits error '
                'Layout(ZeroMaximumEncodedMessageBytes)',
        const Sha256LimitsLayout(layout.LengthOverflow()):
            'RSA-PSS SHA-256 limits error Layout(LengthOverflow)',
        const Sha256LimitsLayout(layout.MaximumEncodedMessageTooSmall()):
            'RSA-PSS SHA-256 limits error '
                'Layout(MaximumEncodedMessageTooSmall)',
        const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()):
            'RSA-PSS SHA-256 limits error '
                'MaskGeneration(ZeroMaximumMaskBytes)',
        const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong()):
            'RSA-PSS SHA-256 limits error '
                'MaskGeneration(MaximumMaskTooLong)',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha256LimitsError(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha256LimitsLayout(layout.ZeroHashLength()),
          const Sha256LimitsLayout(layout.ZeroHashLength()));
      expect(const Sha256LimitsLayout(layout.ZeroHashLength()).hashCode,
          const Sha256LimitsLayout(layout.ZeroHashLength()).hashCode);
      expect(const Sha256LimitsLayout(layout.ZeroHashLength()),
          isNot(const Sha256LimitsLayout(layout.LengthOverflow())));
      expect(const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()));
      expect(
          const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode,
          const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes())
              .hashCode);
      expect(const Sha256LimitsMaskGeneration(mgf1.ZeroMaximumMaskBytes()),
          isNot(const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha256LimitsLayout(layout.LengthOverflow()),
          isNot(const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong())));
      expect(const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong()),
          isNot(const Sha256LimitsLayout(layout.LengthOverflow())));
      expect(
          RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow())),
          isTrue);
      expect(
          RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow()))
              .hashCode,
          RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow()))
              .hashCode);
      expect(
          RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow())) ==
              RsaPssSha256LimitsError(
                  const Sha256LimitsMaskGeneration(mgf1.MaximumMaskTooLong())),
          isFalse);
      expect(
          RsaPssSha256LimitsError(
                  const Sha256LimitsLayout(layout.LengthOverflow())) ==
              'x',
          isFalse);
    });

    test('limits values compare and render the nested policies', () {
      final a = RsaPssSha256Limits(256);
      final b = RsaPssSha256Limits(256);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(RsaPssSha256Limits(257)));
      expect(a == 'x', isFalse);
      expect(a.toString(),
          'RsaPssSha256Limits { layout: RsaPssEncodedMessageLayoutPolicy { hash_length: 32, salt_length: 32, maximum_encoded_message_bytes: 256, minimum_encoded_message_bytes: 66 }, mask_generation: Mgf1Sha256Limits { maximum_mask_bytes: 256 } }');
    });
  });

  group('error kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <RsaPssSha256ErrorKind, String>{
        const Sha256Layout(layout.EncodedMessageTooLongForPolicy()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(EncodedMessageTooLongForPolicy)',
        const Sha256Layout(layout.ZeroEncodedMessageBits()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(ZeroEncodedMessageBits)',
        const Sha256Layout(layout.EncodedMessageLengthMismatch()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(EncodedMessageLengthMismatch)',
        const Sha256Layout(layout.EncodedMessageTooShortForParameters()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(EncodedMessageTooShortForParameters)',
        const Sha256Layout(layout.InvalidTrailerField()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(InvalidTrailerField)',
        const Sha256Layout(layout.NonzeroUnusedHighBits()):
            'RSA-PSS SHA-256 encoded-message error '
                'Layout(NonzeroUnusedHighBits)',
        const DataBlockScratchLengthMismatch():
            'RSA-PSS SHA-256 encoded-message error '
                'DataBlockScratchLengthMismatch',
        const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()):
            'RSA-PSS SHA-256 encoded-message error '
                'MaskGeneration(MaskTooLongForPolicy)',
        const Sha256InvalidPadding():
            'RSA-PSS SHA-256 encoded-message error InvalidPadding',
        const Sha256InvalidDelimiter():
            'RSA-PSS SHA-256 encoded-message error InvalidDelimiter',
        const Sha256HashMismatch():
            'RSA-PSS SHA-256 encoded-message error HashMismatch',
      };
      cases.forEach((kind, rendering) {
        expect(RsaPssSha256Error(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Sha256Layout(layout.InvalidTrailerField()),
          const Sha256Layout(layout.InvalidTrailerField()));
      expect(const Sha256Layout(layout.InvalidTrailerField()).hashCode,
          const Sha256Layout(layout.InvalidTrailerField()).hashCode);
      expect(const Sha256Layout(layout.InvalidTrailerField()),
          isNot(const Sha256Layout(layout.NonzeroUnusedHighBits())));
      expect(const Sha256Layout(layout.InvalidTrailerField()),
          isNot(const Sha256InvalidPadding()));
      expect(const DataBlockScratchLengthMismatch(),
          const DataBlockScratchLengthMismatch());
      expect(const DataBlockScratchLengthMismatch().hashCode,
          const DataBlockScratchLengthMismatch().hashCode);
      expect(const DataBlockScratchLengthMismatch(),
          isNot(const Sha256InvalidPadding()));
      expect(const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()),
          const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()));
      expect(const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode,
          const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()).hashCode);
      expect(const Sha256MaskGeneration(mgf1.MaskTooLongForPolicy()),
          isNot(const Sha256InvalidPadding()));
      expect(const Sha256InvalidPadding(), const Sha256InvalidPadding());
      expect(const Sha256InvalidPadding().hashCode,
          const Sha256InvalidPadding().hashCode);
      expect(const Sha256InvalidDelimiter(), const Sha256InvalidDelimiter());
      expect(const Sha256InvalidDelimiter().hashCode,
          const Sha256InvalidDelimiter().hashCode);
      expect(
          const Sha256InvalidDelimiter(), isNot(const Sha256InvalidPadding()));
      expect(const Sha256HashMismatch(), const Sha256HashMismatch());
      expect(const Sha256HashMismatch().hashCode,
          const Sha256HashMismatch().hashCode);
      expect(const Sha256HashMismatch(), isNot(const Sha256InvalidPadding()));
      expect(
          const Sha256InvalidPadding(), isNot(const Sha256InvalidDelimiter()));
      expect(const Sha256InvalidPadding(), isNot('x'));
      expect(
          RsaPssSha256Error(const Sha256InvalidPadding()) ==
              RsaPssSha256Error(const Sha256InvalidPadding()),
          isTrue);
      expect(RsaPssSha256Error(const Sha256InvalidPadding()).hashCode,
          RsaPssSha256Error(const Sha256InvalidPadding()).hashCode);
      expect(
          RsaPssSha256Error(const Sha256InvalidPadding()) ==
              RsaPssSha256Error(const Sha256HashMismatch()),
          isFalse);
      expect(RsaPssSha256Error(const Sha256InvalidPadding()) == 'x', isFalse);
    });

    test('verdicts compare and render bare', () {
      final scratch = Uint8List(223);
      final first = validateRsaPssSha256EncodedMessage(
          _encodedMessage(), 2047, _digest(), scratch, _limits());
      final second = validateRsaPssSha256EncodedMessage(
          _encodedMessage(), 2047, _digest(), Uint8List(223), _limits());
      expect(first, second);
      expect(first.hashCode, second.hashCode);
      expect(first == 'x', isFalse);
    });
  });
}
