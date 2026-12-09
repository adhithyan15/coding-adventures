/// Mirror tests for `coding_adventures_rsa_pkcs1_v1_5_sha512`: the
/// reference `rsa-pkcs1-v1-5-sha512/tests/rsa_pkcs1_v1_5_sha512.rs`
/// suite, ported 1:1.
///
/// Two adaptations: the error `toString`s carry the `Display`
/// text (Dart has a single rendering channel; both reference
/// renderings carry exactly the kind), and the zero-size
/// assertion is dropped (Dart has no layout introspection; the
/// evidence class is fieldless by construction).
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pkcs1_v1_5_sha512/rsa_pkcs1_v1_5_sha512.dart';
import 'package:test/test.dart';

// SHA-512("abc"), independently confirmed with `shasum -a 512`.
final Uint8List abcSha512 = Uint8List.fromList([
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
]);

const List<int> digestInfoPrefix = [
  0x30,
  0x51,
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
  0x03,
  0x05,
  0x00,
  0x04,
  0x40,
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

void assertKind(Uint8List encoded, Sha512EncodedMessageErrorKind kind) {
  try {
    validateSha512EncodedMessage(encoded, abcSha512);
    fail('expected $kind');
  } on Sha512EncodedMessageError catch (e) {
    expect(e.kind, kind);
  }
}

void main() {
  test('validates_minimum_and_longer_exact_messages', () {
    for (final paddingLength in [minimumPaddingLength, 9, 170]) {
      final encoded = encodedMessage(paddingLength, abcSha512);
      final evidence = validateSha512EncodedMessage(encoded, abcSha512);
      expect(evidence.toString(), 'ValidatedSha512EncodedMessage');
    }
  });

  test('public_lengths_match_the_rfc_shape', () {
    expect(sha512DigestLength, 64);
    expect(sha512DigestInfoLength, 83);
    expect(minimumPaddingLength, 8);
    expect(minimumEncodedMessageLength, 94);
  });

  test('rejects_every_input_shorter_than_the_minimum', () {
    for (var length = 0; length < minimumEncodedMessageLength; length++) {
      assertKind(Uint8List.fromList(List.filled(length, 0xff)),
          const EncodedMessageTooShort());
    }
  });

  test('rejects_either_invalid_header_octet', () {
    for (final index in [0, 1]) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha512);
      encoded[index] ^= 0x01;
      assertKind(encoded, const InvalidBlockHeader());
    }
  });

  test('rejects_every_non_ff_padding_position', () {
    final canonical = encodedMessage(32, abcSha512);
    for (var index = 2; index < 34; index++) {
      final encoded = Uint8List.fromList(canonical);
      encoded[index] = index % 2 == 0 ? 0x00 : 0xfe;
      assertKind(encoded, const InvalidPadding());
    }
  });

  test('rejects_missing_or_displaced_separator', () {
    final missing = encodedMessage(minimumPaddingLength, abcSha512);
    missing[2 + minimumPaddingLength] = 0xff;
    assertKind(missing, const InvalidSeparator());

    final early = encodedMessage(minimumPaddingLength + 1, abcSha512);
    early[2 + minimumPaddingLength] = 0x00;
    assertKind(early, const InvalidPadding());
  });

  test('rejects_every_single_byte_digest_info_prefix_mutation', () {
    final canonical = encodedMessage(minimumPaddingLength, abcSha512);
    final prefixStart = 3 + minimumPaddingLength;
    for (var offset = 0; offset < digestInfoPrefix.length; offset++) {
      final encoded = Uint8List.fromList(canonical);
      encoded[prefixStart + offset] ^= 0x01;
      assertKind(encoded, const InvalidDigestInfo());
    }
  });

  test('rejects_every_digest_mismatch_without_an_index', () {
    for (var digestIndex = 0; digestIndex < sha512DigestLength; digestIndex++) {
      final encoded = encodedMessage(minimumPaddingLength, abcSha512);
      final encodedIndex = encoded.length - sha512DigestLength + digestIndex;
      encoded[encodedIndex] ^= 0x80;
      assertKind(encoded, const DigestMismatch());
    }
  });

  test('rejects_appended_and_truncated_data', () {
    final canonical = encodedMessage(minimumPaddingLength + 1, abcSha512);
    final appended = Uint8List.fromList([...canonical, 0x00]);
    assertKind(appended, const InvalidPadding());
    assertKind(Uint8List.fromList(canonical.sublist(0, canonical.length - 1)),
        const InvalidSeparator());
  });

  test('errors_are_stable_and_redacted', () {
    final encoded = encodedMessage(minimumPaddingLength, abcSha512);
    encoded[0] = 0x7d;
    try {
      validateSha512EncodedMessage(encoded, abcSha512);
      fail('expected InvalidBlockHeader');
    } on Sha512EncodedMessageError catch (e) {
      expect(e.kind, const InvalidBlockHeader());
      expect(e.toString(),
          'PKCS #1 v1.5 SHA-512 encoded-message error InvalidBlockHeader');
      expect(e.toString(), isNot(contains('125')));
    }
  });
}
