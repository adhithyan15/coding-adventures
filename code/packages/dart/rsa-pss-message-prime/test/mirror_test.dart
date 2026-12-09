/// Mirror tests for `coding_adventures_rsa_pss_message_prime`:
/// the reference
/// `rsa-pss-message-prime/tests/rsa_pss_message_prime.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_message_prime/rsa_pss_message_prime.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('encodes_typical_sha256_profile_and_exact_borrows', () {
    final messageHash = [for (var byte = 0; byte < 32; byte++) byte];
    final salt = [for (var byte = 32; byte < 64; byte++) byte];
    final policy = RsaPssMessagePrimePolicy(32, 32, 72);
    final output = Uint8List.fromList(List<int>.filled(72, 0xff));

    final encoded = encodeRsaPssMessagePrime(Uint8List.fromList(messageHash),
        Uint8List.fromList(salt), output, policy);
    expect(encoded.bytes.sublist(0, 8), orderedEquals(List<int>.filled(8, 0)));
    expect(encoded.messageHash, orderedEquals(messageHash));
    expect(encoded.salt, orderedEquals(salt));
    expect(encoded.bytes.length, 72);
    expect(encoded.toString(), 'EncodedRsaPssMessagePrime');
  });

  test('supports_zero_length_salt', () {
    final policy = RsaPssMessagePrimePolicy(64, 0, 72);
    final output = Uint8List.fromList(List<int>.filled(72, 0xff));
    final encoded = encodeRsaPssMessagePrime(
        Uint8List.fromList(List<int>.filled(64, 0x5a)),
        Uint8List(0),
        output,
        policy);
    expect(encoded.bytes.sublist(0, 8), orderedEquals(List<int>.filled(8, 0)));
    expect(encoded.messageHash, orderedEquals(List<int>.filled(64, 0x5a)));
    expect(encoded.salt.isEmpty, isTrue);
  });

  test('supports_data_driven_hash_and_salt_lengths', () {
    for (final (hashLength, saltLength) in [
      (1, 0),
      (28, 8),
      (32, 32),
      (48, 20),
      (64, 64),
    ]) {
      final length = rsaPssMessagePrimePrefixBytes + hashLength + saltLength;
      final policy = RsaPssMessagePrimePolicy(hashLength, saltLength, length);
      final messageHash = List<int>.filled(hashLength, 0x11);
      final salt = List<int>.filled(saltLength, 0x22);
      final output = Uint8List.fromList(List<int>.filled(length, 0xff));
      final encoded = encodeRsaPssMessagePrime(Uint8List.fromList(messageHash),
          Uint8List.fromList(salt), output, policy);
      expect(encoded.messageHash, orderedEquals(messageHash));
      expect(encoded.salt, orderedEquals(salt));
    }
  });

  test('policy_reports_public_bounds', () {
    final policy = RsaPssMessagePrimePolicy(48, 24, 128);
    expect(policy.messageHashLength, 48);
    expect(policy.saltLength, 24);
    expect(policy.maximumMessagePrimeBytes, 128);
    expect(policy.messagePrimeLength, 80);
  });

  test('policy_rejects_zero_hash_and_zero_ceiling', () {
    try {
      RsaPssMessagePrimePolicy(0, 0, 8);
      fail('expected an error');
    } on RsaPssMessagePrimePolicyError catch (e) {
      expect(e.kind, const ZeroMessageHashLength());
    }

    try {
      RsaPssMessagePrimePolicy(1, 0, 0);
      fail('expected an error');
    } on RsaPssMessagePrimePolicyError catch (e) {
      expect(e.kind, const ZeroMaximumMessagePrimeBytes());
    }
  });

  test('policy_rejects_each_overflow_and_an_unusable_ceiling', () {
    // The reference drives both overflow cases with `usize::MAX`,
    // which Dart's `int` cannot represent. The ported overflow
    // case uses the int64 ceiling twice, whose exact total still
    // exceeds `u64::MAX` — and the reference agrees with the
    // LengthOverflow verdict there. A single int64 summand can
    // never overflow `u64` (its maximum total is `2^63 + 7`),
    // so it maps to the too-small ceiling instead.
    try {
      RsaPssMessagePrimePolicy(_maxInt64, _maxInt64, _maxInt64);
      fail('expected an error');
    } on RsaPssMessagePrimePolicyError catch (e) {
      expect(e.kind, const LengthOverflow());
    }

    try {
      RsaPssMessagePrimePolicy(32, 32, 71);
      fail('expected an error');
    } on RsaPssMessagePrimePolicyError catch (e) {
      expect(e.kind, const MaximumMessagePrimeTooSmall());
    }
  });

  test('rejects_message_hash_length_before_modifying_output', () {
    final policy = RsaPssMessagePrimePolicy(4, 2, 14);
    final output = Uint8List.fromList(List<int>.filled(14, 0xa5));
    try {
      encodeRsaPssMessagePrime(Uint8List.fromList([1, 2, 3]),
          Uint8List.fromList([4, 5]), output, policy);
      fail('expected an error');
    } on RsaPssMessagePrimeError catch (e) {
      expect(e.kind, const MessageHashLengthMismatch());
    }
    expect(output, orderedEquals(List<int>.filled(14, 0xa5)));
  });

  test('rejects_salt_length_before_modifying_output', () {
    final policy = RsaPssMessagePrimePolicy(4, 2, 14);
    final output = Uint8List.fromList(List<int>.filled(14, 0xa5));
    try {
      encodeRsaPssMessagePrime(Uint8List.fromList([1, 2, 3, 4]),
          Uint8List.fromList([5]), output, policy);
      fail('expected an error');
    } on RsaPssMessagePrimeError catch (e) {
      expect(e.kind, const SaltLengthMismatch());
    }
    expect(output, orderedEquals(List<int>.filled(14, 0xa5)));
  });

  test('rejects_short_and_long_output_before_modifying_it', () {
    final policy = RsaPssMessagePrimePolicy(4, 2, 15);
    for (final outputLength in [13, 15]) {
      final output = Uint8List.fromList(List<int>.filled(outputLength, 0xa5));
      try {
        encodeRsaPssMessagePrime(Uint8List.fromList([1, 2, 3, 4]),
            Uint8List.fromList([5, 6]), output, policy);
        fail('expected an error');
      } on RsaPssMessagePrimeError catch (e) {
        expect(e.kind, const OutputLengthMismatch());
      }
      expect(output.every((octet) => octet == 0xa5), isTrue);
    }
  });

  test('errors_are_stable_and_redacted', () {
    late final RsaPssMessagePrimePolicyError policyError;
    try {
      RsaPssMessagePrimePolicy(125, 16, 32);
      fail('expected an error');
    } on RsaPssMessagePrimePolicyError catch (e) {
      policyError = e;
    }
    expect(policyError.toString(),
        'RSA-PSS M-prime policy error MaximumMessagePrimeTooSmall');

    final policy = RsaPssMessagePrimePolicy(4, 2, 14);
    final output = Uint8List.fromList(List<int>.filled(14, 0xa5));
    late final RsaPssMessagePrimeError error;
    try {
      encodeRsaPssMessagePrime(Uint8List.fromList([0x7d, 0x7d, 0x7d]),
          Uint8List.fromList([1, 2]), output, policy);
      fail('expected an error');
    } on RsaPssMessagePrimeError catch (e) {
      error = e;
    }
    expect(error.toString(), 'RSA-PSS M-prime error MessageHashLengthMismatch');
    for (final rendered in [
      policyError.toString(),
      error.toString(),
    ]) {
      expect(rendered.contains('125'), isFalse);
      expect(rendered.contains('0x7d'), isFalse);
    }
  });
}
