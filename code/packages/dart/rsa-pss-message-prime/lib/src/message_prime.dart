/// Bounded RSA-PSS `M'` construction.
///
/// The Dart lane of the Rust `rsa-pss-message-prime` crate. RFC
/// 8017 EMSA-PSS verification hashes `M' = 0x00 00 00 00 00 00
/// 00 00 || mHash || salt`. This library constructs that exact
/// public byte string in a caller-provided output buffer under
/// caller-selected length policy.
///
/// It does not hash a message or `M'`, compare `H`, run MGF1,
/// interpret a PSS data block, perform RSA arithmetic, or
/// establish a signature verdict.
library;

import 'dart:typed_data';

/// The eight zero octets prefixed to `mHash || salt` by RFC 8017.
const rsaPssMessagePrimePrefixBytes = 8;

/// The reference `usize` ceiling (64-bit) for the overflow check.
final BigInt _maxUint64 = BigInt.parse('ffffffffffffffff', radix: 16);

/// Stable invalid-policy categories that retain no caller-supplied values.
sealed class RsaPssMessagePrimePolicyErrorKind {
  const RsaPssMessagePrimePolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssMessagePrimePolicyError] rendering.
  String get _debug;
}

/// A selected message hash must produce at least one octet.
final class ZeroMessageHashLength extends RsaPssMessagePrimePolicyErrorKind {
  const ZeroMessageHashLength();

  @override
  String get _debug => 'ZeroMessageHashLength';

  @override
  bool operator ==(Object other) => other is ZeroMessageHashLength;

  @override
  int get hashCode => 0;
}

/// A zero ceiling admits no `M'` value.
final class ZeroMaximumMessagePrimeBytes
    extends RsaPssMessagePrimePolicyErrorKind {
  const ZeroMaximumMessagePrimeBytes();

  @override
  String get _debug => 'ZeroMaximumMessagePrimeBytes';

  @override
  bool operator ==(Object other) => other is ZeroMaximumMessagePrimeBytes;

  @override
  int get hashCode => 1;
}

/// The prefix, selected message hash, and salt lengths overflow `usize`.
final class LengthOverflow extends RsaPssMessagePrimePolicyErrorKind {
  const LengthOverflow();

  @override
  String get _debug => 'LengthOverflow';

  @override
  bool operator ==(Object other) => other is LengthOverflow;

  @override
  int get hashCode => 2;
}

/// The ceiling cannot hold the selected canonical `M'` value.
final class MaximumMessagePrimeTooSmall
    extends RsaPssMessagePrimePolicyErrorKind {
  const MaximumMessagePrimeTooSmall();

  @override
  String get _debug => 'MaximumMessagePrimeTooSmall';

  @override
  bool operator ==(Object other) => other is MaximumMessagePrimeTooSmall;

  @override
  int get hashCode => 3;
}

/// A redacted policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssMessagePrimePolicyError>`.
final class RsaPssMessagePrimePolicyError implements Exception {
  const RsaPssMessagePrimePolicyError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssMessagePrimePolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssMessagePrimePolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS M-prime policy error ${kind._debug}';
}

/// Validated sizing policy for one selected RSA-PSS hash and salt profile.
final class RsaPssMessagePrimePolicy {
  const RsaPssMessagePrimePolicy._({
    required this.messageHashLength,
    required this.saltLength,
    required this.maximumMessagePrimeBytes,
    required this.messagePrimeLength,
  });

  /// Validate selected `mHash`/salt lengths and an `M'` byte ceiling.
  ///
  /// A zero-length salt is valid. A zero-length message hash is
  /// not a usable hash-algorithm profile. Negative lengths are
  /// unrepresentable as the reference `usize`: a negative hash
  /// or ceiling joins its zero channel, while a negative salt
  /// (whose zero is valid) throws [ArgumentError].
  factory RsaPssMessagePrimePolicy(
    int messageHashLength,
    int saltLength,
    int maximumMessagePrimeBytes,
  ) {
    if (messageHashLength <= 0) {
      throw const RsaPssMessagePrimePolicyError(ZeroMessageHashLength());
    }
    if (maximumMessagePrimeBytes <= 0) {
      throw const RsaPssMessagePrimePolicyError(ZeroMaximumMessagePrimeBytes());
    }
    if (saltLength < 0) {
      throw ArgumentError.value(
          saltLength, 'saltLength', 'must not be negative');
    }
    // The total is computed exactly: the reference's two
    // `checked_add`s fail exactly when `8 + hash + salt` exceeds
    // the `usize` ceiling, whatever the summands.
    final total = BigInt.from(rsaPssMessagePrimePrefixBytes) +
        BigInt.from(messageHashLength) +
        BigInt.from(saltLength);
    if (total > _maxUint64) {
      throw const RsaPssMessagePrimePolicyError(LengthOverflow());
    }
    if (BigInt.from(maximumMessagePrimeBytes) < total) {
      throw const RsaPssMessagePrimePolicyError(MaximumMessagePrimeTooSmall());
    }
    return RsaPssMessagePrimePolicy._(
      messageHashLength: messageHashLength,
      saltLength: saltLength,
      maximumMessagePrimeBytes: maximumMessagePrimeBytes,
      messagePrimeLength: total.toInt(),
    );
  }

  /// Return the selected message-hash output length.
  final int messageHashLength;

  /// Return the selected salt length.
  final int saltLength;

  /// Return the caller-owned `M'` work ceiling.
  final int maximumMessagePrimeBytes;

  /// Return the exact canonical output length for this profile.
  final int messagePrimeLength;

  @override
  bool operator ==(Object other) =>
      other is RsaPssMessagePrimePolicy &&
      other.messageHashLength == messageHashLength &&
      other.saltLength == saltLength &&
      other.maximumMessagePrimeBytes == maximumMessagePrimeBytes &&
      other.messagePrimeLength == messagePrimeLength;

  @override
  int get hashCode => Object.hash(messageHashLength, saltLength,
      maximumMessagePrimeBytes, messagePrimeLength);

  @override
  String toString() =>
      'RsaPssMessagePrimePolicy { message_hash_length: $messageHashLength, '
      'salt_length: $saltLength, '
      'maximum_message_prime_bytes: $maximumMessagePrimeBytes, '
      'message_prime_length: $messagePrimeLength }';
}

/// Stable construction-failure categories that retain no caller values.
sealed class RsaPssMessagePrimeErrorKind {
  const RsaPssMessagePrimeErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssMessagePrimeError] rendering.
  String get _debug;
}

/// The supplied `mHash` length differs from the selected hash profile.
final class MessageHashLengthMismatch extends RsaPssMessagePrimeErrorKind {
  const MessageHashLengthMismatch();

  @override
  String get _debug => 'MessageHashLengthMismatch';

  @override
  bool operator ==(Object other) => other is MessageHashLengthMismatch;

  @override
  int get hashCode => 0;
}

/// The supplied salt length differs from the selected salt profile.
final class SaltLengthMismatch extends RsaPssMessagePrimeErrorKind {
  const SaltLengthMismatch();

  @override
  String get _debug => 'SaltLengthMismatch';

  @override
  bool operator ==(Object other) => other is SaltLengthMismatch;

  @override
  int get hashCode => 1;
}

/// The output buffer is not exactly the canonical `M'` length.
final class OutputLengthMismatch extends RsaPssMessagePrimeErrorKind {
  const OutputLengthMismatch();

  @override
  String get _debug => 'OutputLengthMismatch';

  @override
  bool operator ==(Object other) => other is OutputLengthMismatch;

  @override
  int get hashCode => 2;
}

/// A redacted RSA-PSS `M'` construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssMessagePrimeError>`.
final class RsaPssMessagePrimeError implements Exception {
  const RsaPssMessagePrimeError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssMessagePrimeErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssMessagePrimeError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS M-prime error ${kind._debug}';
}

/// Borrowed evidence retaining one exact canonical RSA-PSS `M'` value.
final class EncodedRsaPssMessagePrime {
  const EncodedRsaPssMessagePrime._({
    required this.bytes,
    required this.messageHash,
    required this.salt,
  });

  /// Return the complete exact `M'` bytes.
  final Uint8List bytes;

  /// Return the copied `mHash` field inside `M'`.
  final Uint8List messageHash;

  /// Return the copied salt field inside `M'`.
  final Uint8List salt;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'EncodedRsaPssMessagePrime';
}

/// Construct exact RFC 8017 `M'` bytes in a caller-provided output buffer.
///
/// All input lengths and the exact output length are checked
/// before the output is modified. The successful output is
/// `zeroes(8) || message_hash || salt`.
EncodedRsaPssMessagePrime encodeRsaPssMessagePrime(
  Uint8List messageHash,
  Uint8List salt,
  Uint8List output,
  RsaPssMessagePrimePolicy policy,
) {
  if (messageHash.length != policy.messageHashLength) {
    throw const RsaPssMessagePrimeError(MessageHashLengthMismatch());
  }
  if (salt.length != policy.saltLength) {
    throw const RsaPssMessagePrimeError(SaltLengthMismatch());
  }
  if (output.length != policy.messagePrimeLength) {
    throw const RsaPssMessagePrimeError(OutputLengthMismatch());
  }

  final messageHashStart = rsaPssMessagePrimePrefixBytes;
  final saltStart = messageHashStart + policy.messageHashLength;
  output.fillRange(0, messageHashStart, 0);
  output.setRange(messageHashStart, saltStart, messageHash);
  output.setRange(saltStart, output.length, salt);

  return EncodedRsaPssMessagePrime._(
    bytes: output,
    messageHash: Uint8List.sublistView(output, messageHashStart, saltStart),
    salt: Uint8List.sublistView(output, saltStart),
  );
}
