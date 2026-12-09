/// Edge tests: exact diagnostics, value semantics, policy
/// boundaries, check ordering, and borrow directions.
library;

import 'dart:typed_data';

import 'package:coding_adventures_rsa_pss_message_prime/rsa_pss_message_prime.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('error_message_text', () {
    expect(
        const RsaPssMessagePrimePolicyError(ZeroMessageHashLength()).toString(),
        'RSA-PSS M-prime policy error ZeroMessageHashLength');
    expect(
        const RsaPssMessagePrimePolicyError(ZeroMaximumMessagePrimeBytes())
            .toString(),
        'RSA-PSS M-prime policy error ZeroMaximumMessagePrimeBytes');
    expect(const RsaPssMessagePrimePolicyError(LengthOverflow()).toString(),
        'RSA-PSS M-prime policy error LengthOverflow');
    expect(
        const RsaPssMessagePrimePolicyError(MaximumMessagePrimeTooSmall())
            .toString(),
        'RSA-PSS M-prime policy error MaximumMessagePrimeTooSmall');
    expect(
        const RsaPssMessagePrimeError(MessageHashLengthMismatch()).toString(),
        'RSA-PSS M-prime error MessageHashLengthMismatch');
    expect(const RsaPssMessagePrimeError(SaltLengthMismatch()).toString(),
        'RSA-PSS M-prime error SaltLengthMismatch');
    expect(const RsaPssMessagePrimeError(OutputLengthMismatch()).toString(),
        'RSA-PSS M-prime error OutputLengthMismatch');
  });

  test('policy_kind_and_error_value_semantics', () {
    expect(RsaPssMessagePrimePolicy(48, 24, 128),
        RsaPssMessagePrimePolicy(48, 24, 128));
    expect(RsaPssMessagePrimePolicy(48, 24, 128).hashCode,
        RsaPssMessagePrimePolicy(48, 24, 128).hashCode);
    expect(RsaPssMessagePrimePolicy(48, 24, 128),
        isNot(RsaPssMessagePrimePolicy(47, 24, 128)));
    expect(RsaPssMessagePrimePolicy(48, 24, 128),
        isNot(RsaPssMessagePrimePolicy(48, 23, 128)));
    expect(RsaPssMessagePrimePolicy(48, 24, 128),
        isNot(RsaPssMessagePrimePolicy(48, 24, 127)));
    expect(RsaPssMessagePrimePolicy(48, 24, 128) == 'policy', isFalse);
    expect(
        RsaPssMessagePrimePolicy(48, 24, 128).toString(),
        'RsaPssMessagePrimePolicy { message_hash_length: 48, salt_length: 24, '
        'maximum_message_prime_bytes: 128, message_prime_length: 80 }');

    expect(const ZeroMessageHashLength(), const ZeroMessageHashLength());
    expect(const ZeroMaximumMessagePrimeBytes(),
        const ZeroMaximumMessagePrimeBytes());
    expect(const LengthOverflow(), const LengthOverflow());
    expect(const MaximumMessagePrimeTooSmall(),
        const MaximumMessagePrimeTooSmall());
    expect(
        const MessageHashLengthMismatch(), const MessageHashLengthMismatch());
    expect(const SaltLengthMismatch(), const SaltLengthMismatch());
    expect(const OutputLengthMismatch(), const OutputLengthMismatch());
    expect(const ZeroMessageHashLength(),
        isNot(const ZeroMaximumMessagePrimeBytes()));
    expect(
        const MessageHashLengthMismatch(), isNot(const SaltLengthMismatch()));
    expect(const ZeroMessageHashLength().hashCode,
        const ZeroMessageHashLength().hashCode);
    expect(const ZeroMaximumMessagePrimeBytes().hashCode,
        const ZeroMaximumMessagePrimeBytes().hashCode);
    expect(const LengthOverflow().hashCode, const LengthOverflow().hashCode);
    expect(const MaximumMessagePrimeTooSmall().hashCode,
        const MaximumMessagePrimeTooSmall().hashCode);
    expect(const MessageHashLengthMismatch().hashCode,
        const MessageHashLengthMismatch().hashCode);
    expect(const SaltLengthMismatch().hashCode,
        const SaltLengthMismatch().hashCode);
    expect(const OutputLengthMismatch().hashCode,
        const OutputLengthMismatch().hashCode);
    expect(const RsaPssMessagePrimePolicyError(ZeroMessageHashLength()),
        const RsaPssMessagePrimePolicyError(ZeroMessageHashLength()));
    expect(
        const RsaPssMessagePrimePolicyError(ZeroMessageHashLength()).hashCode,
        const RsaPssMessagePrimePolicyError(ZeroMessageHashLength()).hashCode);
    expect(const RsaPssMessagePrimeError(MessageHashLengthMismatch()),
        const RsaPssMessagePrimeError(MessageHashLengthMismatch()));
    expect(const RsaPssMessagePrimeError(MessageHashLengthMismatch()).hashCode,
        const RsaPssMessagePrimeError(MessageHashLengthMismatch()).hashCode);
    expect(const RsaPssMessagePrimeError(MessageHashLengthMismatch()),
        isNot(const RsaPssMessagePrimeError(SaltLengthMismatch())));
  });

  test('policy_boundaries', () {
    expect(() => RsaPssMessagePrimePolicy(-1, 0, 8),
        throwsA(const RsaPssMessagePrimePolicyError(ZeroMessageHashLength())));
    expect(
        () => RsaPssMessagePrimePolicy(1, 0, -1),
        throwsA(const RsaPssMessagePrimePolicyError(
            ZeroMaximumMessagePrimeBytes())));
    expect(() => RsaPssMessagePrimePolicy(1, -1, 9), throwsArgumentError);
    // A single int64 summand can never overflow `u64`: its
    // maximum total is `2^63 + 7`, so it maps to the too-small
    // ceiling instead.
    expect(
        () => RsaPssMessagePrimePolicy(_maxInt64, 0, _maxInt64),
        throwsA(const RsaPssMessagePrimePolicyError(
            MaximumMessagePrimeTooSmall())));
    expect(
        () => RsaPssMessagePrimePolicy(1, _maxInt64, _maxInt64),
        throwsA(const RsaPssMessagePrimePolicyError(
            MaximumMessagePrimeTooSmall())));
    // An exact-fit ceiling constructs.
    final exact = RsaPssMessagePrimePolicy(1, 0, 9);
    expect(exact.messagePrimeLength, 9);
    expect(rsaPssMessagePrimePrefixBytes, 8);
  });

  test('check_order_pins', () {
    final policy = RsaPssMessagePrimePolicy(4, 2, 14);
    final output = Uint8List(14);
    // All three wrong: the hash length reports first.
    expect(
        () => encodeRsaPssMessagePrime(Uint8List.fromList([1]),
            Uint8List.fromList([2]), Uint8List(1), policy),
        throwsA(const RsaPssMessagePrimeError(MessageHashLengthMismatch())));
    // Hash right, salt and output wrong: salt reports next.
    expect(
        () => encodeRsaPssMessagePrime(Uint8List.fromList([1, 2, 3, 4]),
            Uint8List.fromList([5]), Uint8List(1), policy),
        throwsA(const RsaPssMessagePrimeError(SaltLengthMismatch())));
    expect(output.every((octet) => octet == 0), isTrue);
  });

  test('views_borrow_the_output_not_the_inputs', () {
    final policy = RsaPssMessagePrimePolicy(2, 2, 12);
    final hash = Uint8List.fromList([1, 2]);
    final salt = Uint8List.fromList([3, 4]);
    final output = Uint8List(12);
    final encoded = encodeRsaPssMessagePrime(hash, salt, output, policy);
    // Mutating the output is visible through the views.
    output[8] = 0x09;
    expect(encoded.messageHash[0], 0x09);
    // Mutating the inputs afterwards is not: they were copied.
    hash[0] = 0x07;
    salt[0] = 0x08;
    expect(encoded.messageHash[0], 0x09);
    expect(encoded.salt[0], 3);
    expect(encoded.bytes, output);
  });
}
