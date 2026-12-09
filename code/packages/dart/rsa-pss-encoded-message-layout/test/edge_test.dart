/// Edge tests: exact diagnostics, value semantics, unused-bit
/// boundaries, policy edges, and borrow pinning.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_encoded_message_layout/rsa_pss_encoded_message_layout.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

List<int> _encodedMessage(int length, int firstOctet) {
  final encoded = List<int>.filled(length, 0);
  encoded[0] = firstOctet;
  encoded[length - 1] = rsaPssTrailerField;
  return encoded;
}

void main() {
  test('error_message_text', () {
    expect(
        const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength())
            .toString(),
        'RSA-PSS layout policy error ZeroHashLength');
    expect(
        const RsaPssEncodedMessageLayoutPolicyError(
                ZeroMaximumEncodedMessageBytes())
            .toString(),
        'RSA-PSS layout policy error ZeroMaximumEncodedMessageBytes');
    expect(
        const RsaPssEncodedMessageLayoutPolicyError(LengthOverflow())
            .toString(),
        'RSA-PSS layout policy error LengthOverflow');
    expect(
        const RsaPssEncodedMessageLayoutPolicyError(
                MaximumEncodedMessageTooSmall())
            .toString(),
        'RSA-PSS layout policy error MaximumEncodedMessageTooSmall');
    expect(
        const RsaPssEncodedMessageLayoutError(EncodedMessageTooLongForPolicy())
            .toString(),
        'RSA-PSS encoded-message layout error EncodedMessageTooLongForPolicy');
    expect(
        const RsaPssEncodedMessageLayoutError(ZeroEncodedMessageBits())
            .toString(),
        'RSA-PSS encoded-message layout error ZeroEncodedMessageBits');
    expect(
        const RsaPssEncodedMessageLayoutError(EncodedMessageLengthMismatch())
            .toString(),
        'RSA-PSS encoded-message layout error EncodedMessageLengthMismatch');
    expect(
        const RsaPssEncodedMessageLayoutError(
                EncodedMessageTooShortForParameters())
            .toString(),
        'RSA-PSS encoded-message layout error EncodedMessageTooShortForParameters');
    expect(
        const RsaPssEncodedMessageLayoutError(InvalidTrailerField()).toString(),
        'RSA-PSS encoded-message layout error InvalidTrailerField');
    expect(
        const RsaPssEncodedMessageLayoutError(NonzeroUnusedHighBits())
            .toString(),
        'RSA-PSS encoded-message layout error NonzeroUnusedHighBits');
  });

  test('policy_kind_and_error_value_semantics', () {
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66),
        RsaPssEncodedMessageLayoutPolicy(32, 32, 66));
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66).hashCode,
        RsaPssEncodedMessageLayoutPolicy(32, 32, 66).hashCode);
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66),
        isNot(RsaPssEncodedMessageLayoutPolicy(31, 32, 66)));
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66),
        isNot(RsaPssEncodedMessageLayoutPolicy(32, 31, 66)));
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66),
        isNot(RsaPssEncodedMessageLayoutPolicy(32, 32, 67)));
    expect(RsaPssEncodedMessageLayoutPolicy(32, 32, 66) == 'policy', isFalse);
    expect(
        RsaPssEncodedMessageLayoutPolicy(32, 32, 66).toString(),
        'RsaPssEncodedMessageLayoutPolicy { hash_length: 32, salt_length: 32, '
        'maximum_encoded_message_bytes: 66, minimum_encoded_message_bytes: 66 }');

    expect(const ZeroHashLength(), const ZeroHashLength());
    expect(const ZeroMaximumEncodedMessageBytes(),
        const ZeroMaximumEncodedMessageBytes());
    expect(const LengthOverflow(), const LengthOverflow());
    expect(const MaximumEncodedMessageTooSmall(),
        const MaximumEncodedMessageTooSmall());
    expect(const EncodedMessageTooLongForPolicy(),
        const EncodedMessageTooLongForPolicy());
    expect(const ZeroEncodedMessageBits(), const ZeroEncodedMessageBits());
    expect(const EncodedMessageLengthMismatch(),
        const EncodedMessageLengthMismatch());
    expect(const EncodedMessageTooShortForParameters(),
        const EncodedMessageTooShortForParameters());
    expect(const InvalidTrailerField(), const InvalidTrailerField());
    expect(const NonzeroUnusedHighBits(), const NonzeroUnusedHighBits());
    expect(const ZeroHashLength(), isNot(const LengthOverflow()));
    expect(const EncodedMessageTooLongForPolicy(),
        isNot(const EncodedMessageTooShortForParameters()));
    expect(const ZeroHashLength().hashCode, const ZeroHashLength().hashCode);
    expect(const ZeroMaximumEncodedMessageBytes().hashCode,
        const ZeroMaximumEncodedMessageBytes().hashCode);
    expect(const LengthOverflow().hashCode, const LengthOverflow().hashCode);
    expect(const MaximumEncodedMessageTooSmall().hashCode,
        const MaximumEncodedMessageTooSmall().hashCode);
    expect(const EncodedMessageTooLongForPolicy().hashCode,
        const EncodedMessageTooLongForPolicy().hashCode);
    expect(const ZeroEncodedMessageBits().hashCode,
        const ZeroEncodedMessageBits().hashCode);
    expect(const EncodedMessageLengthMismatch().hashCode,
        const EncodedMessageLengthMismatch().hashCode);
    expect(const EncodedMessageTooShortForParameters().hashCode,
        const EncodedMessageTooShortForParameters().hashCode);
    expect(const InvalidTrailerField().hashCode,
        const InvalidTrailerField().hashCode);
    expect(const NonzeroUnusedHighBits().hashCode,
        const NonzeroUnusedHighBits().hashCode);
    expect(const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength()),
        const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength()));
    expect(
        const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength()).hashCode,
        const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength()).hashCode);
    expect(
        const RsaPssEncodedMessageLayoutError(EncodedMessageTooLongForPolicy()),
        const RsaPssEncodedMessageLayoutError(
            EncodedMessageTooLongForPolicy()));
    expect(
        const RsaPssEncodedMessageLayoutError(EncodedMessageTooLongForPolicy())
            .hashCode,
        const RsaPssEncodedMessageLayoutError(EncodedMessageTooLongForPolicy())
            .hashCode);
    expect(
        const RsaPssEncodedMessageLayoutError(EncodedMessageTooLongForPolicy()),
        isNot(const RsaPssEncodedMessageLayoutError(InvalidTrailerField())));
  });

  test('policy_boundaries', () {
    expect(() => RsaPssEncodedMessageLayoutPolicy(-1, 0, 8),
        throwsA(const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength())));
    expect(
        () => RsaPssEncodedMessageLayoutPolicy(32, 0, -1),
        throwsA(const RsaPssEncodedMessageLayoutPolicyError(
            ZeroMaximumEncodedMessageBytes())));
    expect(() => RsaPssEncodedMessageLayoutPolicy(32, -1, 64),
        throwsArgumentError);
    // Single int64 summands never overflow `u64`.
    expect(
        () => RsaPssEncodedMessageLayoutPolicy(_maxInt64, 0, _maxInt64),
        throwsA(const RsaPssEncodedMessageLayoutPolicyError(
            MaximumEncodedMessageTooSmall())));
    expect(
        () => RsaPssEncodedMessageLayoutPolicy(1, _maxInt64, _maxInt64),
        throwsA(const RsaPssEncodedMessageLayoutPolicyError(
            MaximumEncodedMessageTooSmall())));
    final exact = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    expect(exact.minimumEncodedMessageBytes, 66);
    expect(rsaPssTrailerField, 0xbc);
  });

  test('every_unused_bit_count_boundary', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    // `emBits % 8 == k` forbids the top `8 - k` bits: the octet
    // with the low `k` bits set passes, while bit `k` set fails.
    for (var k = 1; k <= 7; k++) {
      final bits = 520 + k;
      final passing = _encodedMessage(66, (1 << k) - 1);
      final layout = decodeRsaPssEncodedMessageLayout(
          Uint8List.fromList(passing), bits, policy);
      expect(layout.unusedHighBits, 8 - k);
      final failing = _encodedMessage(66, 1 << k);
      expect(
          () => decodeRsaPssEncodedMessageLayout(
              Uint8List.fromList(failing), bits, policy),
          throwsA(
              const RsaPssEncodedMessageLayoutError(NonzeroUnusedHighBits())));
    }
    // Whole bytes forbid nothing: `0xff` passes.
    final whole = decodeRsaPssEncodedMessageLayout(
        Uint8List.fromList(_encodedMessage(66, 0xff)), 528, policy);
    expect(whole.unusedHighBits, 0);
  });

  test('negative_and_huge_bit_counts', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    expect(
        () => decodeRsaPssEncodedMessageLayout(
            Uint8List.fromList(_encodedMessage(66, 0)), -1, policy),
        throwsA(
            const RsaPssEncodedMessageLayoutError(ZeroEncodedMessageBits())));
    // A huge count takes the mismatch path without any wrapping.
    expect(
        () => decodeRsaPssEncodedMessageLayout(
            Uint8List.fromList(_encodedMessage(66, 0)), _maxInt64, policy),
        throwsA(const RsaPssEncodedMessageLayoutError(
            EncodedMessageLengthMismatch())));
  });

  test('views_borrow_the_validated_input', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(2, 2, 8);
    final input = Uint8List.fromList([0, 0, 0, 0, 0, 0xaa, 0xbb, 0xbc]);
    final layout = decodeRsaPssEncodedMessageLayout(input, 64, policy);
    expect(layout.maskedDataBlock.length, 5);
    expect(layout.hash, orderedEquals([0xaa, 0xbb]));
    input[5] = 0xcc;
    expect(layout.hash[0], 0xcc);
    input[0] = 0x01;
    expect(layout.maskedDataBlock[0], 0x01);
  });
}
