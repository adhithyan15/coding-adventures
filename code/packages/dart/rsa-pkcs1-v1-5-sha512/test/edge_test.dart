/// Edge tests: exact diagnostics, value semantics, digest
/// validation, evidence semantics, and check ordering.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pkcs1_v1_5_sha512/rsa_pkcs1_v1_5_sha512.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show abcSha512, digestInfoPrefix, encodedMessage;

void main() {
  test('error_message_text', () {
    expect(const Sha512EncodedMessageError(EncodedMessageTooShort()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error EncodedMessageTooShort');
    expect(const Sha512EncodedMessageError(InvalidBlockHeader()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error InvalidBlockHeader');
    expect(const Sha512EncodedMessageError(InvalidPadding()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error InvalidPadding');
    expect(const Sha512EncodedMessageError(InvalidSeparator()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error InvalidSeparator');
    expect(const Sha512EncodedMessageError(InvalidDigestInfo()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error InvalidDigestInfo');
    expect(const Sha512EncodedMessageError(DigestMismatch()).toString(),
        'PKCS #1 v1.5 SHA-512 encoded-message error DigestMismatch');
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
    expect(const Sha512EncodedMessageError(EncodedMessageTooShort()),
        const Sha512EncodedMessageError(EncodedMessageTooShort()));
    expect(const Sha512EncodedMessageError(EncodedMessageTooShort()).hashCode,
        const Sha512EncodedMessageError(EncodedMessageTooShort()).hashCode);
    expect(const Sha512EncodedMessageError(EncodedMessageTooShort()),
        isNot(const Sha512EncodedMessageError(InvalidBlockHeader())));
    expect(const Sha512EncodedMessageError(EncodedMessageTooShort()),
        isNot('an error'));
  });

  test('evidence_value_semantics', () {
    const a = ValidatedSha512EncodedMessage();
    const b = ValidatedSha512EncodedMessage();
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a, isNot('evidence'));
    expect(a.toString(), 'ValidatedSha512EncodedMessage');
  });

  test('expected_digest_must_be_64_bytes', () {
    // The reference's `[u8; 64]` type guarantees this statically;
    // the lane checks it, since Dart slices carry no length.
    final encoded = encodedMessage(minimumPaddingLength, abcSha512);
    for (final bad in [0, 63, 65, 128]) {
      expect(() => validateSha512EncodedMessage(encoded, Uint8List(bad)),
          throwsA(isArgumentError));
    }
  });

  test('check_order_short_before_header', () {
    // Short AND bad header: the length check fires first.
    try {
      validateSha512EncodedMessage(Uint8List.fromList([0x7d]), abcSha512);
      fail('expected EncodedMessageTooShort');
    } on Sha512EncodedMessageError catch (e) {
      expect(e.kind, const EncodedMessageTooShort());
    }
  });

  test('check_order_header_before_padding', () {
    // Bad header AND bad padding: the header check fires first.
    final encoded = encodedMessage(minimumPaddingLength, abcSha512);
    encoded[0] = 0x7d;
    encoded[5] = 0x00;
    try {
      validateSha512EncodedMessage(encoded, abcSha512);
      fail('expected InvalidBlockHeader');
    } on Sha512EncodedMessageError catch (e) {
      expect(e.kind, const InvalidBlockHeader());
    }
  });

  test('all_zero_digest_validates_when_expected', () {
    final encoded = encodedMessage(minimumPaddingLength, Uint8List(64));
    final evidence = validateSha512EncodedMessage(encoded, Uint8List(64));
    expect(evidence, const ValidatedSha512EncodedMessage());
  });

  test('minimum_length_is_exact', () {
    expect(minimumEncodedMessageLength, 2 + 8 + 1 + 83);
    expect(encodedMessage(8, abcSha512).length, minimumEncodedMessageLength);
    // One byte under the minimum, otherwise canonical shape.
    final encoded = encodedMessage(8, abcSha512);
    try {
      validateSha512EncodedMessage(
          Uint8List.fromList(encoded.sublist(0, encoded.length - 1)),
          abcSha512);
      fail('expected EncodedMessageTooShort');
    } on Sha512EncodedMessageError catch (e) {
      expect(e.kind, const EncodedMessageTooShort());
    }
  });

  test('prefix_constant_matches_mirror_table', () {
    expect(digestInfoPrefix.length, 19);
    expect(digestInfoPrefix.sublist(0, 2), [0x30, 0x51]);
    expect(digestInfoPrefix.sublist(16), [0x00, 0x04, 0x40]);
  });
}
