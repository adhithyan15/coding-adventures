/// Mirror tests for `coding_adventures_rsa_pkcs1_v1_5_sha256`: the
/// reference `rsa-pkcs1-v1-5-sha256/tests/rsa_pkcs1_v1_5_sha256.rs`
/// suite, ported 1:1.
///
/// Two adaptations: the error `toString`s carry the `Display`
/// text (Dart has a single rendering channel; both reference
/// renderings carry exactly the kind), and the zero-size
/// assertion is dropped (Dart has no layout introspection; the
/// evidence class is fieldless by construction).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pkcs1_v1_5_sha256/rsa_pkcs1_v1_5_sha256.dart';
import 'package:test/test.dart';

// SHA-256("abc").
final Uint8List abcSha256 = Uint8List.fromList([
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
]);

const List<int> digestInfoPrefix = [
  0x30,
  0x31,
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
  0x01,
  0x05,
  0x00,
  0x04,
  0x20,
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

void assertKind(Uint8List encoded, Sha256EncodedMessageErrorKind kind) {
  try {
    validateSha256EncodedMessage(encoded, abcSha256);
    fail('expected $kind');
  } on Sha256EncodedMessageError catch (e) {
    expect(e.kind, kind);
  }
}

void main() {
  test('validates_minimum_and_longer_exact_messages', () {
    for (final paddingLength in [minimumPaddingLength, 9, 202]) {
      final encoded = encodedMessage(paddingLength, abcSha256);
      final evidence = validateSha256EncodedMessage(encoded, abcSha256);
      expect(evidence.toString(), 'ValidatedSha256EncodedMessage');
    }
  });

  test('public_lengths_match_the_rfc_shape', () {
    expect(sha256DigestLength, 32);
    expect(sha256DigestInfoLength, 51);
    expect(minimumPaddingLength, 8);
    expect(minimumEncodedMessageLength, 62);
  });

  test('rejects_every_input_shorter_than_the_minimum', () {
    for (var length = 0; length < minimumEncodedMessageLength; length++) {
      assertKind(Uint8List.fromList(List.filled(length, 0xff)),
          const EncodedMessageTooShort());
    }
  });

  test('rejects_either_invalid_header_octet', () {
    for (final index in [0, 1]) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha256);
      encoded[index] ^= 0x01;
      assertKind(encoded, const InvalidBlockHeader());
    }
  });

  test('rejects_every_non_ff_padding_position', () {
    final canonical = encodedMessage(32, abcSha256);
    for (var index = 2; index < 34; index++) {
      final encoded = Uint8List.fromList(canonical);
      encoded[index] = index % 2 == 0 ? 0x00 : 0xfe;
      assertKind(encoded, const InvalidPadding());
    }
  });

  test('rejects_missing_or_displaced_separator', () {
    final missing = encodedMessage(minimumPaddingLength, abcSha256);
    final separator = 2 + minimumPaddingLength;
    missing[separator] = 0xff;
    assertKind(missing, const InvalidSeparator());

    final early = encodedMessage(minimumPaddingLength + 1, abcSha256);
    early[2 + minimumPaddingLength] = 0x00;
    assertKind(early, const InvalidPadding());
  });

  test('rejects_every_single_byte_digest_info_prefix_mutation', () {
    final canonical = encodedMessage(minimumPaddingLength, abcSha256);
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
      sha256DigestLength ~/ 2,
      sha256DigestLength - 1
    ]) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha256);
      final encodedIndex = encoded.length - sha256DigestLength + digestIndex;
      encoded[encodedIndex] ^= 0x80;
      assertKind(encoded, const DigestMismatch());
    }
  });

  test('rejects_appended_and_truncated_data', () {
    final canonical = encodedMessage(minimumPaddingLength + 1, abcSha256);
    final appended = Uint8List.fromList([...canonical, 0x00]);
    assertKind(appended, const InvalidPadding());
    assertKind(Uint8List.fromList(canonical.sublist(0, canonical.length - 1)),
        const InvalidSeparator());
  });

  test('errors_are_stable_and_redacted', () {
    const secretMarker = 'decafbad';
    final encoded = encodedMessage(minimumPaddingLength, abcSha256);
    encoded[0] = 0x7d;
    try {
      validateSha256EncodedMessage(encoded, abcSha256);
      fail('expected InvalidBlockHeader');
    } on Sha256EncodedMessageError catch (e) {
      expect(e.kind, const InvalidBlockHeader());
      expect(e.toString(),
          'PKCS #1 v1.5 SHA-256 encoded-message error InvalidBlockHeader');
      expect(e.toString(), isNot(contains(secretMarker)));
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
