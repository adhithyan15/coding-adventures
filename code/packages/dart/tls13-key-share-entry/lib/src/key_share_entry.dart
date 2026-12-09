/// Bounded TLS 1.3 `KeyShareEntry` framing.
///
/// The Dart lane of the Rust `tls13-key-share-entry` crate.
/// [KeyShareEntry] owns no key bytes. It borrows one non-empty
/// key-exchange payload, preserves its exact two-byte
/// named-group identifier, and validates the payload against a
/// caller-supplied [KeyShareLimits] value. Unknown and reserved
/// group identifiers remain data for a later group policy.
///
/// Encoding and prefix decoding implement only the RFC 8446
/// structure shared by ClientHello and ServerHello key-share
/// extension data. This library does not build an extension
/// vector, authorize a named group, generate a secret, perform
/// key agreement, validate a public key, process a handshake,
/// perform I/O, or provide TLS or HTTPS.
library;

import 'dart:typed_data';

/// Bytes before the key-exchange payload in one encoded entry.
const keyShareEntryHeaderLength = 4;

/// Largest key-exchange payload representable by the RFC 8446 structure.
const maxKeyExchangeLength = 65535;

/// Largest complete entry representable by the RFC 8446 structure.
const maxEncodedKeyShareEntryLength =
    keyShareEntryHeaderLength + maxKeyExchangeLength;

/// Stable failures that retain no named-group identifier or key bytes.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, KeyShareEntryError>`.
sealed class KeyShareEntryError implements Exception {
  const KeyShareEntryError();
}

/// A configured maximum was zero or exceeded the wire-format maximum.
final class InvalidMaximumKeyExchangeLength extends KeyShareEntryError {
  const InvalidMaximumKeyExchangeLength();

  @override
  bool operator ==(Object other) => other is InvalidMaximumKeyExchangeLength;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid maximum TLS key-share payload length';
}

/// The key-exchange payload or declared payload length was zero.
final class EmptyKeyExchange extends KeyShareEntryError {
  const EmptyKeyExchange();

  @override
  bool operator ==(Object other) => other is EmptyKeyExchange;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'empty TLS key-share payload';
}

/// The payload exceeded the caller's reviewed maximum.
final class KeyExchangeTooLong extends KeyShareEntryError {
  const KeyExchangeTooLong();

  @override
  bool operator ==(Object other) => other is KeyExchangeTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'TLS key-share payload exceeds the configured limit';
}

/// Caller-owned output could not hold the complete encoded entry.
final class OutputTooSmall extends KeyShareEntryError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'output is too small for the TLS key-share entry';
}

/// Input ended before the group and length fields were complete.
final class TruncatedHeader extends KeyShareEntryError {
  const TruncatedHeader();

  @override
  bool operator ==(Object other) => other is TruncatedHeader;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'truncated TLS key-share entry header';
}

/// Input ended before the complete declared payload was available.
final class TruncatedKeyExchange extends KeyShareEntryError {
  const TruncatedKeyExchange();

  @override
  bool operator ==(Object other) => other is TruncatedKeyExchange;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'truncated TLS key-share payload';
}

/// Whether a ceiling exceeds the wire format (checked outside
/// the class because the field shadows the package constant).
bool _exceedsWireMaximum(int maximum) => maximum > maxKeyExchangeLength;

/// Caller-selected public work and buffering bound for one entry.
final class KeyShareLimits {
  const KeyShareLimits._(this.maxKeyExchangeLength);

  /// Construct a reviewed non-zero maximum that fits the wire format.
  ///
  /// Throws [InvalidMaximumKeyExchangeLength] when the maximum
  /// is zero or exceeds [maxKeyExchangeLength] (negatives are
  /// unrepresentable as the reference `usize` and rejected here
  /// the same way).
  factory KeyShareLimits(int maximum) {
    if (maximum <= 0 || _exceedsWireMaximum(maximum)) {
      throw const InvalidMaximumKeyExchangeLength();
    }
    return KeyShareLimits._(maximum);
  }

  /// Return the caller-selected maximum payload length.
  final int maxKeyExchangeLength;

  @override
  bool operator ==(Object other) =>
      other is KeyShareLimits &&
      other.maxKeyExchangeLength == maxKeyExchangeLength;

  @override
  int get hashCode => maxKeyExchangeLength.hashCode;

  @override
  String toString() =>
      'KeyShareLimits { max_key_exchange_length: $maxKeyExchangeLength }';
}

void _validateKeyExchangeLength(int length, KeyShareLimits limits) {
  if (length == 0) {
    throw const EmptyKeyExchange();
  }
  if (length > limits.maxKeyExchangeLength) {
    throw const KeyExchangeTooLong();
  }
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// One validated borrowed TLS 1.3 key-share entry.
///
/// The payload view borrows the caller input (never copied), like
/// the reference's borrows.
final class KeyShareEntry {
  const KeyShareEntry._({
    required this.group,
    required this.keyExchange,
  });

  /// Validate one exact named-group identifier and borrowed payload.
  ///
  /// Group identifiers outside `0..65535` are unrepresentable as
  /// the reference `u16` and throw [ArgumentError].
  factory KeyShareEntry(
    int group,
    Uint8List keyExchange,
    KeyShareLimits limits,
  ) {
    if (group < 0 || group > 65535) {
      throw ArgumentError.value(
          group, 'group', 'must be a u16 group identifier');
    }
    _validateKeyExchangeLength(keyExchange.length, limits);
    return KeyShareEntry._(group: group, keyExchange: keyExchange);
  }

  /// Decode one complete entry prefix and return the unconsumed input.
  ///
  /// An over-policy declared length is rejected before payload
  /// availability is checked, so a caller never needs to buffer
  /// bytes beyond its limit.
  static (KeyShareEntry, Uint8List) decodePrefix(
    Uint8List input,
    KeyShareLimits limits,
  ) {
    if (input.length < keyShareEntryHeaderLength) {
      throw const TruncatedHeader();
    }

    final group = (input[0] << 8) | input[1];
    final keyExchangeLength = (input[2] << 8) | input[3];
    _validateKeyExchangeLength(keyExchangeLength, limits);

    final encodedLength = keyShareEntryHeaderLength + keyExchangeLength;
    if (input.length < encodedLength) {
      throw const TruncatedKeyExchange();
    }
    return (
      KeyShareEntry._(
        group: group,
        keyExchange: Uint8List.view(input.buffer,
            input.offsetInBytes + keyShareEntryHeaderLength, keyExchangeLength),
      ),
      Uint8List.view(input.buffer, input.offsetInBytes + encodedLength,
          input.length - encodedLength),
    );
  }

  /// Return the exact two-byte named-group identifier.
  final int group;

  /// Return the exact borrowed key-exchange payload.
  final Uint8List keyExchange;

  /// Return the complete encoded entry length.
  int get encodedLength => keyShareEntryHeaderLength + keyExchange.length;

  /// Encode the complete entry into caller-owned output.
  ///
  /// Capacity is validated before any output byte changes. Bytes
  /// after the returned length remain untouched. Returns the
  /// number of bytes written.
  int encode(Uint8List output) {
    final encodedLength = this.encodedLength;
    if (output.length < encodedLength) {
      throw const OutputTooSmall();
    }

    output[0] = (group >> 8) & 0xff;
    output[1] = group & 0xff;
    output[2] = (keyExchange.length >> 8) & 0xff;
    output[3] = keyExchange.length & 0xff;
    output.setRange(keyShareEntryHeaderLength, encodedLength, keyExchange);
    return encodedLength;
  }

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the payload length escapes.
  @override
  String toString() => 'KeyShareEntry { group: "[OPAQUE GROUP ID]", '
      'key_exchange_length: ${keyExchange.length}, '
      'key_exchange: "[OPAQUE PUBLIC KEY DATA]", .. }';

  @override
  bool operator ==(Object other) =>
      other is KeyShareEntry &&
      other.group == group &&
      _bytesEqual(other.keyExchange, keyExchange);

  @override
  int get hashCode => Object.hash(group, Object.hashAll(keyExchange));
}
