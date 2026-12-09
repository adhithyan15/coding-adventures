/// Bounded RSA-PSS encoded-message layout.
///
/// The Dart lane of the Rust `rsa-pss-encoded-message-layout`
/// crate. RFC 8017 EMSA-PSS verification first interprets the
/// complete recovered encoded message as `maskedDB || H ||
/// 0xbc`. This library validates only that public outer layout
/// using caller-selected hash and salt lengths.
///
/// It does not unmask `DB`, run MGF1, hash a message, compare
/// `H`, perform RSA arithmetic, or establish a signature
/// verdict.
library;

import 'dart:typed_data';

/// RFC 8017 EMSA-PSS's required final octet.
const rsaPssTrailerField = 0xbc;

/// The reference `usize` ceiling (64-bit) for the overflow check.
final BigInt _maxUint64 = BigInt.parse('ffffffffffffffff', radix: 16);

/// Stable invalid-policy categories that retain no caller-supplied values.
sealed class RsaPssEncodedMessageLayoutPolicyErrorKind {
  const RsaPssEncodedMessageLayoutPolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssEncodedMessageLayoutPolicyError] rendering.
  String get _debug;
}

/// A selected hash must produce at least one octet.
final class ZeroHashLength extends RsaPssEncodedMessageLayoutPolicyErrorKind {
  const ZeroHashLength();

  @override
  String get _debug => 'ZeroHashLength';

  @override
  bool operator ==(Object other) => other is ZeroHashLength;

  @override
  int get hashCode => 0;
}

/// A zero ceiling admits no encoded message.
final class ZeroMaximumEncodedMessageBytes
    extends RsaPssEncodedMessageLayoutPolicyErrorKind {
  const ZeroMaximumEncodedMessageBytes();

  @override
  String get _debug => 'ZeroMaximumEncodedMessageBytes';

  @override
  bool operator ==(Object other) => other is ZeroMaximumEncodedMessageBytes;

  @override
  int get hashCode => 1;
}

/// The selected lengths cannot be represented by `usize`.
final class LengthOverflow extends RsaPssEncodedMessageLayoutPolicyErrorKind {
  const LengthOverflow();

  @override
  String get _debug => 'LengthOverflow';

  @override
  bool operator ==(Object other) => other is LengthOverflow;

  @override
  int get hashCode => 2;
}

/// The ceiling cannot hold the selected hash, salt, delimiter, and trailer.
final class MaximumEncodedMessageTooSmall
    extends RsaPssEncodedMessageLayoutPolicyErrorKind {
  const MaximumEncodedMessageTooSmall();

  @override
  String get _debug => 'MaximumEncodedMessageTooSmall';

  @override
  bool operator ==(Object other) => other is MaximumEncodedMessageTooSmall;

  @override
  int get hashCode => 3;
}

/// A redacted policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssEncodedMessageLayoutPolicyError>`.
final class RsaPssEncodedMessageLayoutPolicyError implements Exception {
  const RsaPssEncodedMessageLayoutPolicyError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssEncodedMessageLayoutPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssEncodedMessageLayoutPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS layout policy error ${kind._debug}';
}

/// Validated public sizing policy for one selected RSA-PSS algorithm profile.
final class RsaPssEncodedMessageLayoutPolicy {
  const RsaPssEncodedMessageLayoutPolicy._({
    required this.hashLength,
    required this.saltLength,
    required this.maximumEncodedMessageBytes,
    required this.minimumEncodedMessageBytes,
  });

  /// Validate selected hash/salt lengths and an encoded-message work ceiling.
  ///
  /// A zero-length salt is valid. The minimum follows RFC 8017's
  /// `emLen >= hLen + sLen + 2` requirement. Negative lengths
  /// are unrepresentable as the reference `usize`: a negative
  /// hash or ceiling joins its zero channel, while a negative
  /// salt (whose zero is valid) throws [ArgumentError].
  factory RsaPssEncodedMessageLayoutPolicy(
    int hashLength,
    int saltLength,
    int maximumEncodedMessageBytes,
  ) {
    if (hashLength <= 0) {
      throw const RsaPssEncodedMessageLayoutPolicyError(ZeroHashLength());
    }
    if (maximumEncodedMessageBytes <= 0) {
      throw const RsaPssEncodedMessageLayoutPolicyError(
          ZeroMaximumEncodedMessageBytes());
    }
    if (saltLength < 0) {
      throw ArgumentError.value(
          saltLength, 'saltLength', 'must not be negative');
    }
    // The minimum is computed exactly: the reference's two
    // `checked_add`s fail exactly when `hash + salt + 2` exceeds
    // the `usize` ceiling, whatever the summands.
    final minimum =
        BigInt.from(hashLength) + BigInt.from(saltLength) + BigInt.from(2);
    if (minimum > _maxUint64) {
      throw const RsaPssEncodedMessageLayoutPolicyError(LengthOverflow());
    }
    if (BigInt.from(maximumEncodedMessageBytes) < minimum) {
      throw const RsaPssEncodedMessageLayoutPolicyError(
          MaximumEncodedMessageTooSmall());
    }
    return RsaPssEncodedMessageLayoutPolicy._(
      hashLength: hashLength,
      saltLength: saltLength,
      maximumEncodedMessageBytes: maximumEncodedMessageBytes,
      minimumEncodedMessageBytes: minimum.toInt(),
    );
  }

  /// Return the selected hash output length.
  final int hashLength;

  /// Return the selected salt length.
  final int saltLength;

  /// Return the caller-owned encoded-message work ceiling.
  final int maximumEncodedMessageBytes;

  /// Return the minimum encoded width allowed by the selected parameters.
  final int minimumEncodedMessageBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssEncodedMessageLayoutPolicy &&
      other.hashLength == hashLength &&
      other.saltLength == saltLength &&
      other.maximumEncodedMessageBytes == maximumEncodedMessageBytes &&
      other.minimumEncodedMessageBytes == minimumEncodedMessageBytes;

  @override
  int get hashCode => Object.hash(hashLength, saltLength,
      maximumEncodedMessageBytes, minimumEncodedMessageBytes);

  @override
  String toString() =>
      'RsaPssEncodedMessageLayoutPolicy { hash_length: $hashLength, '
      'salt_length: $saltLength, '
      'maximum_encoded_message_bytes: $maximumEncodedMessageBytes, '
      'minimum_encoded_message_bytes: $minimumEncodedMessageBytes }';
}

/// Stable layout-failure categories that retain no caller bytes or lengths.
sealed class RsaPssEncodedMessageLayoutErrorKind {
  const RsaPssEncodedMessageLayoutErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssEncodedMessageLayoutError] rendering.
  String get _debug;
}

/// The encoded input exceeds the caller-owned work ceiling.
final class EncodedMessageTooLongForPolicy
    extends RsaPssEncodedMessageLayoutErrorKind {
  const EncodedMessageTooLongForPolicy();

  @override
  String get _debug => 'EncodedMessageTooLongForPolicy';

  @override
  bool operator ==(Object other) => other is EncodedMessageTooLongForPolicy;

  @override
  int get hashCode => 0;
}

/// RFC 8017 requires a positive encoded-message bit length.
final class ZeroEncodedMessageBits extends RsaPssEncodedMessageLayoutErrorKind {
  const ZeroEncodedMessageBits();

  @override
  String get _debug => 'ZeroEncodedMessageBits';

  @override
  bool operator ==(Object other) => other is ZeroEncodedMessageBits;

  @override
  int get hashCode => 1;
}

/// The recovered octet count differs from `ceil(emBits / 8)`.
final class EncodedMessageLengthMismatch
    extends RsaPssEncodedMessageLayoutErrorKind {
  const EncodedMessageLengthMismatch();

  @override
  String get _debug => 'EncodedMessageLengthMismatch';

  @override
  bool operator ==(Object other) => other is EncodedMessageLengthMismatch;

  @override
  int get hashCode => 2;
}

/// The exact width cannot hold the selected hash and salt parameters.
final class EncodedMessageTooShortForParameters
    extends RsaPssEncodedMessageLayoutErrorKind {
  const EncodedMessageTooShortForParameters();

  @override
  String get _debug => 'EncodedMessageTooShortForParameters';

  @override
  bool operator ==(Object other) =>
      other is EncodedMessageTooShortForParameters;

  @override
  int get hashCode => 3;
}

/// The final octet is not RFC 8017's `0xbc` trailer field.
final class InvalidTrailerField extends RsaPssEncodedMessageLayoutErrorKind {
  const InvalidTrailerField();

  @override
  String get _debug => 'InvalidTrailerField';

  @override
  bool operator ==(Object other) => other is InvalidTrailerField;

  @override
  int get hashCode => 4;
}

/// Bits above the declared `emBits` domain are nonzero in `maskedDB`.
final class NonzeroUnusedHighBits extends RsaPssEncodedMessageLayoutErrorKind {
  const NonzeroUnusedHighBits();

  @override
  String get _debug => 'NonzeroUnusedHighBits';

  @override
  bool operator ==(Object other) => other is NonzeroUnusedHighBits;

  @override
  int get hashCode => 5;
}

/// A redacted RSA-PSS encoded-message layout failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssEncodedMessageLayoutError>`.
final class RsaPssEncodedMessageLayoutError implements Exception {
  const RsaPssEncodedMessageLayoutError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssEncodedMessageLayoutErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssEncodedMessageLayoutError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS encoded-message layout error ${kind._debug}';
}

/// Borrowed evidence that one public encoded message has an accepted layout.
final class ValidatedRsaPssEncodedMessageLayout {
  const ValidatedRsaPssEncodedMessageLayout._({
    required this.encodedMessage,
    required this.maskedDataBlock,
    required this.hash,
    required this.encodedMessageBits,
    required this.saltLength,
    required this.unusedHighBits,
  });

  /// Return the complete exact recovered encoded message.
  final Uint8List encodedMessage;

  /// Return the exact borrowed `maskedDB` field.
  final Uint8List maskedDataBlock;

  /// Return the exact borrowed `H` field.
  final Uint8List hash;

  /// Return the caller-declared public `emBits`.
  final int encodedMessageBits;

  /// Return the policy-selected salt length for the later DB validator.
  final int saltLength;

  /// Return the number of forbidden high bits already proven zero.
  final int unusedHighBits;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssEncodedMessageLayout';
}

/// Validate the public outer layout of one exact RFC 8017 EMSA-PSS value.
///
/// `encodedMessageBits` is `emBits`, normally one less than the
/// validated RSA modulus bit length. This function validates
/// only `maskedDB || H || 0xbc`; it does not run MGF1, interpret
/// the unmasked data block, hash, or verify RSA. Negative bit
/// counts are unrepresentable as the reference `usize` and join
/// the zero channel.
ValidatedRsaPssEncodedMessageLayout decodeRsaPssEncodedMessageLayout(
  Uint8List encodedMessage,
  int encodedMessageBits,
  RsaPssEncodedMessageLayoutPolicy policy,
) {
  if (encodedMessage.length > policy.maximumEncodedMessageBytes) {
    throw const RsaPssEncodedMessageLayoutError(
        EncodedMessageTooLongForPolicy());
  }
  if (encodedMessageBits <= 0) {
    throw const RsaPssEncodedMessageLayoutError(ZeroEncodedMessageBits());
  }

  // Division first, exactly like the reference: `bits + 7` would
  // wrap a 64-bit top value, while this form cannot overflow.
  final encodedMessageLength =
      encodedMessageBits ~/ 8 + (encodedMessageBits % 8 == 0 ? 0 : 1);
  if (encodedMessage.length != encodedMessageLength) {
    throw const RsaPssEncodedMessageLayoutError(EncodedMessageLengthMismatch());
  }
  if (encodedMessage.length < policy.minimumEncodedMessageBytes) {
    throw const RsaPssEncodedMessageLayoutError(
        EncodedMessageTooShortForParameters());
  }
  if (encodedMessage.last != rsaPssTrailerField) {
    throw const RsaPssEncodedMessageLayoutError(InvalidTrailerField());
  }

  final hashStart = encodedMessage.length - policy.hashLength - 1;
  final maskedDataBlock = Uint8List.sublistView(encodedMessage, 0, hashStart);
  final hash = Uint8List.sublistView(
      encodedMessage, hashStart, encodedMessage.length - 1);
  final remainderBits = encodedMessageBits % 8;
  final unusedHighBits = remainderBits == 0 ? 0 : 8 - remainderBits;
  if (unusedHighBits != 0) {
    // Masked explicitly: Rust's `<<` discards shifted-out value
    // bits (verified: `0xFFu8 << 7 == 0x80` even in debug
    // builds), which is exactly this `& 0xff`.
    final forbiddenHighBits = (0xff << (8 - unusedHighBits)) & 0xff;
    if (maskedDataBlock[0] & forbiddenHighBits != 0) {
      throw const RsaPssEncodedMessageLayoutError(NonzeroUnusedHighBits());
    }
  }

  return ValidatedRsaPssEncodedMessageLayout._(
    encodedMessage: encodedMessage,
    maskedDataBlock: maskedDataBlock,
    hash: hash,
    encodedMessageBits: encodedMessageBits,
    saltLength: policy.saltLength,
    unusedHighBits: unusedHighBits,
  );
}
