library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded decoding for one TLS 1.3 `ServerHello` handshake body.
//
// `decodeTls13ServerHello` validates the fixed RFC 8446 legacy fields,
// retains the random, session-id echo, and cipher-suite identifier as exact
// borrowed or scalar wire values, classifies the exact RFC 8446
// `HelloRetryRequest` random, and delegates the final extension vector to
// `tls13-extension-block` under caller-owned byte and entry-count ceilings.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

/// TLS 1.3's fixed legacy version value in `ServerHello`.
const int tls13ServerHelloLegacyVersion = 0x0303;

/// TLS 1.3's fixed legacy compression method in `ServerHello`.
const int tls13ServerHelloLegacyCompressionMethod = 0;

/// Exact random-field length in bytes.
const int tls13ServerHelloRandomLength = 32;

/// RFC 8446's exact random value identifying a `HelloRetryRequest`.
///
/// Bytes extracted mechanically from the reference const (never
/// retyped); edge tests pin the length plus the first and last
/// eight bytes against the RFC value.
const List<int> tls13HelloRetryRequestRandom = [
  0xcf,
  0x21,
  0xad,
  0x74,
  0xe5,
  0x9a,
  0x61,
  0x11,
  0xbe,
  0x1d,
  0x8c,
  0x02,
  0x1e,
  0x65,
  0xb8,
  0x91,
  0xc2,
  0xa2,
  0x11,
  0x16,
  0x7a,
  0xbb,
  0x8c,
  0x5e,
  0x07,
  0x9e,
  0x09,
  0xe2,
  0xc8,
  0xa8,
  0x33,
  0x9c,
];

/// Largest session-id echo representable by the TLS 1.3 structure.
const int tls13ServerHelloMaxSessionIdEchoLength = 32;

/// Smallest extension-vector payload admitted by the TLS 1.3 structure.
const int tls13ServerHelloMinExtensionsPayloadLength = 6;

/// Largest complete `ServerHello` body representable by the structure.
const int tls13ServerHelloMaxMessageLength = 65607;

/// Smallest complete `ServerHello` body representable by the structure.
const int tls13ServerHelloMinMessageLength = 46;

/// Caller-owned resource ceilings for one `ServerHello` body.
final class Tls13ServerHelloLimits {
  const Tls13ServerHelloLimits._(this._maxMessageLength, this._extensionLimits);

  /// Validate body, extension-payload, and extension-count ceilings.
  ///
  /// A body ceiling outside 46..=65607, a payload ceiling
  /// below 6, or extension limits the dependency lane
  /// rejects (including a zero count) all join the invalid
  /// channel at offset 0, exactly as in the reference (the
  /// dependency failure kind is swallowed there too).
  /// Negative ceilings are unrepresentable as the reference
  /// `usize` values and join the same channel.
  factory Tls13ServerHelloLimits(
    int maxMessageLength,
    int maxExtensionsPayloadLength,
    int maxExtensions,
  ) {
    if (maxMessageLength < tls13ServerHelloMinMessageLength ||
        maxMessageLength > tls13ServerHelloMaxMessageLength ||
        maxExtensionsPayloadLength <
            tls13ServerHelloMinExtensionsPayloadLength) {
      throw Tls13ServerHelloError._(const InvalidLimits(), 0);
    }
    final ExtensionBlockLimits extensionLimits;
    try {
      extensionLimits = ExtensionBlockLimits(
        maxExtensionsPayloadLength,
        maxExtensions,
      );
    } on ExtensionBlockError {
      throw Tls13ServerHelloError._(const InvalidLimits(), 0);
    }
    return Tls13ServerHelloLimits._(maxMessageLength, extensionLimits);
  }

  final int _maxMessageLength;
  final ExtensionBlockLimits _extensionLimits;

  /// Return the maximum accepted complete body length.
  int get maxMessageLength => _maxMessageLength;

  /// Return the maximum accepted extension-vector payload length.
  int get maxExtensionsPayloadLength => _extensionLimits.maxPayloadLength;

  /// Return the maximum accepted number of extension entries.
  int get maxExtensions => _extensionLimits.maxExtensions;

  @override
  bool operator ==(Object other) =>
      other is Tls13ServerHelloLimits &&
      other._maxMessageLength == _maxMessageLength &&
      other._extensionLimits == _extensionLimits;

  @override
  int get hashCode => Object.hash(_maxMessageLength, _extensionLimits);

  /// Byte-exact with the reference's derived `Debug`, nesting
  /// the dependency lane's own `Debug` mirror.
  @override
  String toString() =>
      'Tls13ServerHelloLimits { max_message_length: $_maxMessageLength, '
      'extension_limits: $_extensionLimits }';
}

/// The field whose bytes were absent or incomplete.
enum Tls13ServerHelloField {
  /// The two-byte legacy version.
  legacyVersion,

  /// The 32-byte random.
  random,

  /// The one-byte session-id echo length.
  sessionIdEchoLength,

  /// The session-id echo bytes.
  sessionIdEcho,

  /// The two-byte cipher-suite identifier.
  cipherSuite,

  /// The one-byte legacy compression method.
  legacyCompressionMethod;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        Tls13ServerHelloField.legacyVersion => 'LegacyVersion',
        Tls13ServerHelloField.random => 'Random',
        Tls13ServerHelloField.sessionIdEchoLength => 'SessionIdEchoLength',
        Tls13ServerHelloField.sessionIdEcho => 'SessionIdEcho',
        Tls13ServerHelloField.cipherSuite => 'CipherSuite',
        Tls13ServerHelloField.legacyCompressionMethod =>
          'LegacyCompressionMethod',
      };
}

/// Stable payload-free failure categories.
sealed class Tls13ServerHelloErrorKind {
  const Tls13ServerHelloErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// A caller-owned ceiling was outside reviewed bounds.
final class InvalidLimits extends Tls13ServerHelloErrorKind {
  const InvalidLimits();

  @override
  String get debugName => 'InvalidLimits';

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;
}

/// The complete body exceeded the caller-owned byte ceiling.
final class MessageTooLong extends Tls13ServerHelloErrorKind {
  const MessageTooLong();

  @override
  String get debugName => 'MessageTooLong';

  @override
  bool operator ==(Object other) => other is MessageTooLong;

  @override
  int get hashCode => 1;
}

/// One field's bytes were absent or incomplete.
final class Truncated extends Tls13ServerHelloErrorKind {
  const Truncated(this.field);

  /// The field whose bytes were absent or incomplete.
  final Tls13ServerHelloField field;

  @override
  String get debugName => 'Truncated(${field.debugName})';

  @override
  bool operator ==(Object other) => other is Truncated && other.field == field;

  @override
  int get hashCode => Object.hash(2, field);
}

/// The legacy version was not `0x0303`.
final class InvalidLegacyVersion extends Tls13ServerHelloErrorKind {
  const InvalidLegacyVersion();

  @override
  String get debugName => 'InvalidLegacyVersion';

  @override
  bool operator ==(Object other) => other is InvalidLegacyVersion;

  @override
  int get hashCode => 3;
}

/// The declared session-id echo exceeded 32 bytes.
final class SessionIdEchoTooLong extends Tls13ServerHelloErrorKind {
  const SessionIdEchoTooLong();

  @override
  String get debugName => 'SessionIdEchoTooLong';

  @override
  bool operator ==(Object other) => other is SessionIdEchoTooLong;

  @override
  int get hashCode => 4;
}

/// The legacy compression method was not the null method.
final class InvalidLegacyCompressionMethod extends Tls13ServerHelloErrorKind {
  const InvalidLegacyCompressionMethod();

  @override
  String get debugName => 'InvalidLegacyCompressionMethod';

  @override
  bool operator ==(Object other) => other is InvalidLegacyCompressionMethod;

  @override
  int get hashCode => 5;
}

/// The decoded extension payload was shorter than the minimum.
final class ExtensionsTooShort extends Tls13ServerHelloErrorKind {
  const ExtensionsTooShort();

  @override
  String get debugName => 'ExtensionsTooShort';

  @override
  bool operator ==(Object other) => other is ExtensionsTooShort;

  @override
  int get hashCode => 6;
}

/// Extension-vector framing or resource validation failed.
final class InvalidExtensions extends Tls13ServerHelloErrorKind {
  const InvalidExtensions(this.cause);

  /// The dependency failure, retained for exact diagnosis.
  final ExtensionBlockError cause;

  @override
  String get debugName => 'InvalidExtensions(${switch (cause) {
        ExtensionBlockError.invalidLimits => 'InvalidLimits',
        ExtensionBlockError.missingBlockLength => 'MissingBlockLength',
        ExtensionBlockError.blockLengthMismatch => 'BlockLengthMismatch',
        ExtensionBlockError.blockTooLong => 'BlockTooLong',
        ExtensionBlockError.truncatedExtensionHeader =>
          'TruncatedExtensionHeader',
        ExtensionBlockError.truncatedExtensionData => 'TruncatedExtensionData',
        ExtensionBlockError.tooManyExtensions => 'TooManyExtensions',
        ExtensionBlockError.duplicateExtension => 'DuplicateExtension',
      }})';

  @override
  bool operator ==(Object other) =>
      other is InvalidExtensions && other.cause == cause;

  @override
  int get hashCode => Object.hash(7, cause);
}

/// A redacted failure at an offset local to the `ServerHello` body.
final class Tls13ServerHelloError implements Exception {
  const Tls13ServerHelloError._(this._kind, this._offset);

  final Tls13ServerHelloErrorKind _kind;
  final int _offset;

  /// Return the stable payload-free failure category.
  Tls13ServerHelloErrorKind get kind => _kind;

  /// Return the byte offset at which validation failed.
  int get offset => _offset;

  /// The reference `{:?}` spelling.
  String get debugName =>
      'Tls13ServerHelloError { kind: ${_kind.debugName}, offset: $_offset }';

  /// The reference's `Display` rendering.
  @override
  String toString() =>
      'TLS 1.3 ServerHello error ${_kind.debugName} at byte $_offset';

  @override
  bool operator ==(Object other) =>
      other is Tls13ServerHelloError &&
      other._kind == _kind &&
      other._offset == _offset;

  @override
  int get hashCode => Object.hash(_kind, _offset);
}

/// One exact unclassified cipher-suite wire identifier.
final class CipherSuiteId {
  const CipherSuiteId._(this._wireValue);

  /// Retain a wire identifier without claiming support or selection validity.
  ///
  /// Values outside `0..65535` are unrepresentable as the
  /// reference `u16` and join the failure channel.
  factory CipherSuiteId.fromWireValue(int value) {
    if (value < 0 || value > 0xffff) {
      throw ArgumentError.value(value, 'value', 'must fit in 16 bits');
    }
    return CipherSuiteId._(value);
  }

  final int _wireValue;

  /// Return the exact two-byte wire identifier.
  int get wireValue => _wireValue;

  @override
  bool operator ==(Object other) =>
      other is CipherSuiteId && other._wireValue == _wireValue;

  @override
  int get hashCode => _wireValue;

  /// Byte-exact with the reference's tuple `Debug`.
  @override
  String toString() => 'CipherSuiteId($_wireValue)';
}

/// Exact RFC 8446 classification of the ServerHello wire shape.
enum Tls13ServerHelloKind {
  /// An ordinary ServerHello random value.
  serverHello,

  /// The exact RFC 8446 HelloRetryRequest random sentinel.
  helloRetryRequest;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        Tls13ServerHelloKind.serverHello => 'ServerHello',
        Tls13ServerHelloKind.helloRetryRequest => 'HelloRetryRequest',
      };
}

/// One structurally valid borrowed TLS 1.3 `ServerHello` body.
///
/// Borrowed bytes are views into the decoded input: callers
/// must not mutate them.
final class Tls13ServerHello {
  const Tls13ServerHello._(
    this._encoded,
    this._random,
    this._kind,
    this._sessionIdEcho,
    this._cipherSuite,
    this._extensions,
  );

  final Uint8List _encoded;
  final Uint8List _random;
  final Tls13ServerHelloKind _kind;
  final Uint8List _sessionIdEcho;
  final CipherSuiteId _cipherSuite;
  final ExtensionBlock _extensions;

  /// Borrow the exact already-delimited body bytes.
  Uint8List get encoded => _encoded;

  /// Borrow the exact 32-byte random field.
  Uint8List get random => _random;

  /// Return whether the exact random denotes ServerHello or HelloRetryRequest.
  Tls13ServerHelloKind get kind => _kind;

  /// Borrow the exact legacy session-id echo.
  Uint8List get sessionIdEcho => _sessionIdEcho;

  /// Return the exact unclassified cipher-suite identifier.
  CipherSuiteId get cipherSuite => _cipherSuite;

  /// Borrow the structurally decoded extension vector.
  ExtensionBlock get extensions => _extensions;

  /// Byte-exact with the reference's manual `Debug`, nesting
  /// the dependency lane's own `Debug` mirror.
  @override
  String toString() => 'Tls13ServerHello { encoded_length: ${_encoded.length}, '
      'random: "[OPAQUE]", kind: ${_kind.debugName}, '
      'session_id_echo_length: ${_sessionIdEcho.length}, '
      'session_id_echo: "[OPAQUE]", cipher_suite: $_cipherSuite, '
      'extensions: $_extensions }';
}

/// Decode one exact already-delimited TLS 1.3 `ServerHello` body.
///
/// The fixed legacy fields and structural vector bounds are enforced. The
/// cipher-suite identifier, random value, and extension contents remain data
/// for later context-specific handshake policy.
Tls13ServerHello decodeTls13ServerHello(
  Uint8List input,
  Tls13ServerHelloLimits limits,
) {
  if (input.length > limits.maxMessageLength) {
    throw const Tls13ServerHelloError._(MessageTooLong(), 0);
  }

  var offset = 0;
  Uint8List take(int length, Tls13ServerHelloField field) {
    final start = offset;
    // The cursor never exceeds the input length and takes are
    // at most 32 bytes, so on 64-bit ints the sum cannot
    // overflow: the reference's `checked_add` arm is dead and
    // only truncation is live.
    final end = start + length;
    if (end > input.length) {
      throw Tls13ServerHelloError._(Truncated(field), start);
    }
    offset = end;
    return Uint8List.view(input.buffer, input.offsetInBytes + start, length);
  }

  final legacyVersion = take(2, Tls13ServerHelloField.legacyVersion);
  if ((legacyVersion[0] << 8) | legacyVersion[1] !=
      tls13ServerHelloLegacyVersion) {
    throw const Tls13ServerHelloError._(InvalidLegacyVersion(), 0);
  }

  // Infallible: `take` guarantees exactly 32 bytes, so the
  // reference's `try_into` error arm is dead here.
  final random =
      take(tls13ServerHelloRandomLength, Tls13ServerHelloField.random);
  final kind = _isHelloRetryRequest(random)
      ? Tls13ServerHelloKind.helloRetryRequest
      : Tls13ServerHelloKind.serverHello;

  final sessionLengthOffset = offset;
  final sessionIdEchoLength =
      take(1, Tls13ServerHelloField.sessionIdEchoLength)[0];
  if (sessionIdEchoLength > tls13ServerHelloMaxSessionIdEchoLength) {
    throw Tls13ServerHelloError._(
      const SessionIdEchoTooLong(),
      sessionLengthOffset,
    );
  }
  final sessionIdEcho =
      take(sessionIdEchoLength, Tls13ServerHelloField.sessionIdEcho);

  final cipherSuiteBytes = take(2, Tls13ServerHelloField.cipherSuite);
  final cipherSuite = CipherSuiteId.fromWireValue(
    (cipherSuiteBytes[0] << 8) | cipherSuiteBytes[1],
  );

  final compressionOffset = offset;
  final compression = take(1, Tls13ServerHelloField.legacyCompressionMethod)[0];
  if (compression != tls13ServerHelloLegacyCompressionMethod) {
    throw Tls13ServerHelloError._(
      const InvalidLegacyCompressionMethod(),
      compressionOffset,
    );
  }

  final extensionsOffset = offset;
  final ExtensionBlock extensions;
  try {
    extensions = decodeExtensionBlock(
      Uint8List.view(
        input.buffer,
        input.offsetInBytes + extensionsOffset,
        input.length - extensionsOffset,
      ),
      limits._extensionLimits,
    );
  } on ExtensionBlockError catch (cause) {
    throw Tls13ServerHelloError._(InvalidExtensions(cause), extensionsOffset);
  }
  if (extensions.payloadLength < tls13ServerHelloMinExtensionsPayloadLength) {
    throw Tls13ServerHelloError._(
      const ExtensionsTooShort(),
      extensionsOffset,
    );
  }

  return Tls13ServerHello._(
    input,
    random,
    kind,
    sessionIdEcho,
    cipherSuite,
    extensions,
  );
}

// `take` guarantees exactly 32 bytes, so no length guard is
// needed here: every caller passes the retained random view.
bool _isHelloRetryRequest(Uint8List random) {
  for (var i = 0; i < tls13ServerHelloRandomLength; i++) {
    if (random[i] != tls13HelloRetryRequestRandom[i]) {
      return false;
    }
  }
  return true;
}
