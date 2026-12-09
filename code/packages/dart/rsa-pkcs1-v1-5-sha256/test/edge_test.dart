/// Edge tests: exact diagnostics, value semantics, digest
/// validation, evidence semantics, and check ordering.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pkcs1_v1_5_sha256/rsa_pkcs1_v1_5_sha256.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show abcSha256, digestInfoPrefix, encodedMessage;

void main() {
  test('error_message_text', () {
    expect(const Sha256EncodedMessageError(EncodedMessageTooShort()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error EncodedMessageTooShort');
    expect(const Sha256EncodedMessageError(InvalidBlockHeader()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error InvalidBlockHeader');
    expect(const Sha256EncodedMessageError(InvalidPadding()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error InvalidPadding');
    expect(const Sha256EncodedMessageError(InvalidSeparator()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error InvalidSeparator');
    expect(const Sha256EncodedMessageError(InvalidDigestInfo()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error InvalidDigestInfo');
    expect(const Sha256EncodedMessageError(DigestMismatch()).toString(),
        'PKCS #1 v1.5 SHA-256 encoded-message error DigestMismatch');
  });

  test('kind_value_semantics', () {
    expect(const EncodedMessageTooShort(), const EncodedMessageTooShort());
    expect(const InvalidBlockHeader(), const InvalidBlockHeader());
    expect(const InvalidPadding(), const InvalidPadding());
    expect(const InvalidSeparator(), const InvalidSeparator());
    expect(const InvalidDigestInfo(), const InvalidDigestInfo());
    expect(const DigestMismatch(), const DigestMismatch());
    expect(const EncodedMessageTooShort(), isNot(const InvalidBlockHeader()));
    expect(const EncodedMessageTooShort().hashCode,
        const EncodedMessageTooShort().hashCode);
    expect(const InvalidBlockHeader().hashCode,
        const InvalidBlockHeader().hashCode);
    expect(const InvalidPadding().hashCode, const InvalidPadding().hashCode);
    expect(
        const InvalidSeparator().hashCode, const InvalidSeparator().hashCode);
    expect(
        const InvalidDigestInfo().hashCode, const InvalidDigestInfo().hashCode);
    expect(const DigestMismatch().hashCode, const DigestMismatch().hashCode);
  });

  test('error_value_semantics', () {
    expect(const Sha256EncodedMessageError(EncodedMessageTooShort()),
        const Sha256EncodedMessageError(EncodedMessageTooShort()));
    expect(const Sha256EncodedMessageError(EncodedMessageTooShort()).hashCode,
        const Sha256EncodedMessageError(EncodedMessageTooShort()).hashCode);
    expect(const Sha256EncodedMessageError(EncodedMessageTooShort()),
        isNot(const Sha256EncodedMessageError(InvalidBlockHeader())));
    expect(const Sha256EncodedMessageError(EncodedMessageTooShort()),
        isNot('an error'));
  });

  test('evidence_value_semantics', () {
    const a = ValidatedSha256EncodedMessage();
    const b = ValidatedSha256EncodedMessage();
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a, isNot('evidence'));
    expect(a.toString(), 'ValidatedSha256EncodedMessage');
  });

  test('expected_digest_must_be_64_bytes', () {
    // The reference's `[u8; 32]` type guarantees this statically;
    // the lane checks it, since Dart slices carry no length.
    final encoded = encodedMessage(minimumPaddingLength, abcSha256);
    for (final bad in [0, 31, 33, 64]) {
      expect(() => validateSha256EncodedMessage(encoded, Uint8List(bad)),
          throwsA(isArgumentError));
    }
  });

  test('check_order_short_before_header', () {
    // Short AND bad header: the length check fires first.
    try {
      validateSha256EncodedMessage(Uint8List.fromList([0x7d]), abcSha256);
      fail('expected EncodedMessageTooShort');
    } on Sha256EncodedMessageError catch (e) {
      expect(e.kind, const EncodedMessageTooShort());
    }
  });

  test('check_order_header_before_padding', () {
    // Bad header AND bad padding: the header check fires first.
    final encoded = encodedMessage(minimumPaddingLength, abcSha256);
    encoded[0] = 0x7d;
    encoded[5] = 0x00;
    try {
      validateSha256EncodedMessage(encoded, abcSha256);
      fail('expected InvalidBlockHeader');
    } on Sha256EncodedMessageError catch (e) {
      expect(e.kind, const InvalidBlockHeader());
    }
  });

  test('all_zero_digest_validates_when_expected', () {
    final encoded = encodedMessage(minimumPaddingLength, Uint8List(32));
    final evidence = validateSha256EncodedMessage(encoded, Uint8List(32));
    expect(evidence, const ValidatedSha256EncodedMessage());
  });

  test('minimum_length_is_exact', () {
    expect(minimumEncodedMessageLength, 2 + 8 + 1 + 51);
    expect(encodedMessage(8, abcSha256).length, minimumEncodedMessageLength);
    // One byte under the minimum, otherwise canonical shape.
    final encoded = encodedMessage(8, abcSha256);
    try {
      validateSha256EncodedMessage(
          Uint8List.fromList(encoded.sublist(0, encoded.length - 1)),
          abcSha256);
      fail('expected EncodedMessageTooShort');
    } on Sha256EncodedMessageError catch (e) {
      expect(e.kind, const EncodedMessageTooShort());
    }
  });

  test('prefix_constant_matches_mirror_table', () {
    expect(digestInfoPrefix.length, 19);
    expect(digestInfoPrefix.sublist(0, 2), [0x30, 0x31]);
    expect(digestInfoPrefix.sublist(16), [0x00, 0x04, 0x20]);
  });
}
