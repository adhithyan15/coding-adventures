/// Mirror tests for `coding_adventures_rsa_pkcs1_v1_5_sha384`: the
/// reference `rsa-pkcs1-v1-5-sha384/tests/rsa_pkcs1_v1_5_sha384.rs`
/// suite, ported 1:1.
///
/// Two adaptations: the error `toString`s carry the `Display`
/// text (Dart has a single rendering channel; both reference
/// renderings carry exactly the kind), and the zero-size
/// assertion is dropped (Dart has no layout introspection; the
/// evidence class is fieldless by construction).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pkcs1_v1_5_sha384/rsa_pkcs1_v1_5_sha384.dart';
import 'package:test/test.dart';

// SHA-384("abc"), independently confirmed with `shasum -a 384`.
final Uint8List abcSha384 = Uint8List.fromList([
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
]);

const List<int> digestInfoPrefix = [
  0x30,
  0x41,
  0x30,
  0x0d,
  0x06,
  0x09,
  0x60,
  0x86,
  0x48,
  0x01,
  0x65,
  0x03,
  0x04,
  0x02,
  0x02,
  0x05,
  0x00,
  0x04,
  0x30,
];

Uint8List encodedMessage(int paddingLength, Uint8List digest) =>
    Uint8List.fromList([
      0x00,
      0x01,
      for (var i = 0; i < paddingLength; i++) 0xff,
      0x00,
      ...digestInfoPrefix,
      ...digest,
    ]);

void assertKind(Uint8List encoded, Sha384EncodedMessageErrorKind kind) {
  try {
    validateSha384EncodedMessage(encoded, abcSha384);
    fail('expected $kind');
  } on Sha384EncodedMessageError catch (e) {
    expect(e.kind, kind);
  }
}

void main() {
  test('validates_minimum_and_longer_exact_messages', () {
    for (final paddingLength in [minimumPaddingLength, 9, 186]) {
      final encoded = encodedMessage(paddingLength, abcSha384);
      final evidence = validateSha384EncodedMessage(encoded, abcSha384);
      expect(evidence.toString(), 'ValidatedSha384EncodedMessage');
    }
  });

  test('public_lengths_match_the_rfc_shape', () {
    expect(sha384DigestLength, 48);
    expect(sha384DigestInfoLength, 67);
    expect(minimumPaddingLength, 8);
    expect(minimumEncodedMessageLength, 78);
  });

  test('rejects_every_input_shorter_than_the_minimum', () {
    for (var length = 0; length < minimumEncodedMessageLength; length++) {
      assertKind(Uint8List.fromList(List.filled(length, 0xff)),
          const EncodedMessageTooShort());
    }
  });

  test('rejects_either_invalid_header_octet', () {
    for (final index in [0, 1]) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha384);
      encoded[index] ^= 0x01;
      assertKind(encoded, const InvalidBlockHeader());
    }
  });

  test('rejects_every_non_ff_padding_position', () {
    final canonical = encodedMessage(32, abcSha384);
    for (var index = 2; index < 34; index++) {
      final encoded = Uint8List.fromList(canonical);
      encoded[index] = index % 2 == 0 ? 0x00 : 0xfe;
      assertKind(encoded, const InvalidPadding());
    }
  });

  test('rejects_missing_or_displaced_separator', () {
    final missing = encodedMessage(minimumPaddingLength, abcSha384);
    final separator = 2 + minimumPaddingLength;
    missing[separator] = 0xff;
    assertKind(missing, const InvalidSeparator());

    final early = encodedMessage(minimumPaddingLength + 1, abcSha384);
    early[2 + minimumPaddingLength] = 0x00;
    assertKind(early, const InvalidPadding());
  });

  test('rejects_every_single_byte_digest_info_prefix_mutation', () {
    final canonical = encodedMessage(minimumPaddingLength, abcSha384);
    final prefixStart = 3 + minimumPaddingLength;
    for (var offset = 0; offset < digestInfoPrefix.length; offset++) {
      final encoded = Uint8List.fromList(canonical);
      encoded[prefixStart + offset] ^= 0x01;
      assertKind(encoded, const InvalidDigestInfo());
    }
  });

  test('rejects_digest_mismatches_without_an_index', () {
    for (final digestIndex in [
      0,
      sha384DigestLength ~/ 2,
      sha384DigestLength - 1
    ]) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha384);
      final encodedIndex = encoded.length - sha384DigestLength + digestIndex;
      encoded[encodedIndex] ^= 0x80;
      assertKind(encoded, const DigestMismatch());
    }
  });

  test('rejects_appended_and_truncated_data', () {
    final canonical = encodedMessage(minimumPaddingLength + 1, abcSha384);
    final appended = Uint8List.fromList([...canonical, 0x00]);
    assertKind(appended, const InvalidPadding());
    assertKind(Uint8List.fromList(canonical.sublist(0, canonical.length - 1)),
        const InvalidSeparator());
  });

  test('errors_are_stable_and_redacted', () {
    const payloadMarker = 'decafbad';
    final encoded = encodedMessage(minimumPaddingLength, abcSha384);
    encoded[0] = 0x7d;
    try {
      validateSha384EncodedMessage(encoded, abcSha384);
      fail('expected InvalidBlockHeader');
    } on Sha384EncodedMessageError catch (e) {
      expect(e.kind, const InvalidBlockHeader());
      expect(e.toString(),
          'PKCS #1 v1.5 SHA-384 encoded-message error InvalidBlockHeader');
      expect(e.toString(), isNot(contains(payloadMarker)));
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
