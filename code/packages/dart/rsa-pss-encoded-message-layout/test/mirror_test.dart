/// Mirror tests for `coding_adventures_rsa_pss_encoded_message_layout`:
/// the reference
/// `rsa-pss-encoded-message-layout/tests/rsa_pss_encoded_message_layout.rs`
/// suite, ported 1:1.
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
  test('validates_typical_sha256_layout_and_exact_borrows', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 256);
    final encoded = _encodedMessage(256, 0x7f);
    for (var index = 0; index < 32; index++) {
      encoded[223 + index] = index;
    }

    final layout = decodeRsaPssEncodedMessageLayout(
        Uint8List.fromList(encoded), 2047, policy);
    expect(layout.encodedMessage, orderedEquals(encoded));
    expect(layout.maskedDataBlock, orderedEquals(encoded.sublist(0, 223)));
    expect(layout.hash, orderedEquals(encoded.sublist(223, 255)));
    expect(layout.encodedMessageBits, 2047);
    expect(layout.saltLength, 32);
    expect(layout.unusedHighBits, 1);
    expect(layout.toString(), 'ValidatedRsaPssEncodedMessageLayout');
  });

  test('supports_data_driven_hash_salt_and_bit_boundaries', () {
    for (final (hashLength, saltLength, encodedBits, firstOctet, unusedBits)
        in [
      (48, 0, 399, 0x7f, 1),
      (64, 64, 1039, 0x7f, 1),
      (32, 32, 521, 0x01, 7),
      (32, 32, 528, 0xff, 0),
    ]) {
      final encodedLength = encodedBits ~/ 8 + (encodedBits % 8 != 0 ? 1 : 0);
      final policy = RsaPssEncodedMessageLayoutPolicy(
          hashLength, saltLength, encodedLength);
      final encoded = _encodedMessage(encodedLength, firstOctet);
      final layout = decodeRsaPssEncodedMessageLayout(
          Uint8List.fromList(encoded), encodedBits, policy);
      expect(layout.hash.length, hashLength);
      expect(layout.saltLength, saltLength);
      expect(layout.unusedHighBits, unusedBits);
      expect(layout.maskedDataBlock.length, encodedLength - hashLength - 1);
    }
  });

  test('policy_accepts_zero_salt_and_reports_public_bounds', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(48, 0, 512);
    expect(policy.hashLength, 48);
    expect(policy.saltLength, 0);
    expect(policy.maximumEncodedMessageBytes, 512);
    expect(policy.minimumEncodedMessageBytes, 50);
  });

  test('policy_rejects_zero_lengths_overflow_and_unusable_ceiling', () {
    try {
      RsaPssEncodedMessageLayoutPolicy(0, 0, 1);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutPolicyError catch (e) {
      expect(e.kind, const ZeroHashLength());
    }

    try {
      RsaPssEncodedMessageLayoutPolicy(32, 0, 0);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutPolicyError catch (e) {
      expect(e.kind, const ZeroMaximumEncodedMessageBytes());
    }

    // The reference drives both overflow cases with `usize::MAX`,
    // which Dart's `int` cannot represent. The ported overflow
    // case uses the int64 ceiling twice, whose exact total still
    // exceeds `u64::MAX` — and the reference agrees with the
    // LengthOverflow verdict there.
    try {
      RsaPssEncodedMessageLayoutPolicy(_maxInt64, _maxInt64, _maxInt64);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutPolicyError catch (e) {
      expect(e.kind, const LengthOverflow());
    }

    try {
      RsaPssEncodedMessageLayoutPolicy(32, 32, 65);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutPolicyError catch (e) {
      expect(e.kind, const MaximumEncodedMessageTooSmall());
    }
  });

  test('rejects_input_over_ceiling_before_other_layout_checks', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    final encoded = _encodedMessage(67, 0);
    try {
      decodeRsaPssEncodedMessageLayout(Uint8List.fromList(encoded), 0, policy);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutError catch (e) {
      expect(e.kind, const EncodedMessageTooLongForPolicy());
    }
  });

  test('rejects_zero_bits_and_exact_length_mismatches', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 128);
    try {
      decodeRsaPssEncodedMessageLayout(Uint8List(0), 0, policy);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutError catch (e) {
      expect(e.kind, const ZeroEncodedMessageBits());
    }

    for (final encoded in [
      _encodedMessage(65, 0),
      _encodedMessage(67, 0),
    ]) {
      try {
        decodeRsaPssEncodedMessageLayout(
            Uint8List.fromList(encoded), 528, policy);
        fail('expected an error');
      } on RsaPssEncodedMessageLayoutError catch (e) {
        expect(e.kind, const EncodedMessageLengthMismatch());
      }
    }
  });

  test('rejects_exact_width_that_cannot_hold_selected_parameters', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 128);
    final encoded = _encodedMessage(65, 0);
    try {
      decodeRsaPssEncodedMessageLayout(
          Uint8List.fromList(encoded), 520, policy);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutError catch (e) {
      expect(e.kind, const EncodedMessageTooShortForParameters());
    }
  });

  test('rejects_wrong_trailer_without_returning_fields', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    final encoded = _encodedMessage(66, 0);
    encoded[65] = 0xbd;
    try {
      decodeRsaPssEncodedMessageLayout(
          Uint8List.fromList(encoded), 528, policy);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutError catch (e) {
      expect(e.kind, const InvalidTrailerField());
    }
  });

  test('rejects_every_forbidden_high_bit_boundary', () {
    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    for (final (encodedBits, forbiddenOctet) in [
      (527, 0x80),
      (521, 0x02),
      (521, 0xfe),
    ]) {
      final encoded = _encodedMessage(66, forbiddenOctet);
      try {
        decodeRsaPssEncodedMessageLayout(
            Uint8List.fromList(encoded), encodedBits, policy);
        fail('expected an error');
      } on RsaPssEncodedMessageLayoutError catch (e) {
        expect(e.kind, const NonzeroUnusedHighBits());
      }
    }
  });

  test('errors_are_stable_and_redacted', () {
    late final RsaPssEncodedMessageLayoutPolicyError policyError;
    try {
      RsaPssEncodedMessageLayoutPolicy(0, 125, 512);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutPolicyError catch (e) {
      policyError = e;
    }
    expect(
        policyError.toString(), 'RSA-PSS layout policy error ZeroHashLength');

    final policy = RsaPssEncodedMessageLayoutPolicy(32, 32, 66);
    late final RsaPssEncodedMessageLayoutError error;
    try {
      decodeRsaPssEncodedMessageLayout(
          Uint8List.fromList(List<int>.filled(66, 0x7d)), 528, policy);
      fail('expected an error');
    } on RsaPssEncodedMessageLayoutError catch (e) {
      error = e;
    }
    expect(error.toString(),
        'RSA-PSS encoded-message layout error InvalidTrailerField');
    for (final rendered in [
      policyError.toString(),
      error.toString(),
    ]) {
      expect(rendered.contains('125'), isFalse);
      expect(rendered.contains('0x7d'), isFalse);
    }
  });
}
