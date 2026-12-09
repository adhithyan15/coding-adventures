library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free TLS 1.3 handshake-message framing.
//
// A TLS handshake message is a one-byte type, a three-byte network-order body
// length, and that many body bytes.  The complete representation is later
// hashed into the handshake transcript, so decoding returns both the body and
// the exact encoded bytes.  This library does not reassemble messages across
// records, interpret bodies, or own protocol state.
//
// Recognition and authorization are deliberately separate.  The enum lists
// the core RFC 8446 wire message types, while each caller constructs an
// explicit policy for the types and body size appropriate to its current
// state.  Synthetic transcript-only `message_hash` is not a wire type here.

import 'dart:typed_data';

/// Bytes in the TLS handshake-message header.
const int tls13HandshakeHeaderLength = 4;

/// Largest body representable by RFC 8446's `uint24` length.
const int tls13MaxHandshakeBodyLength = 0x00ffffff;

/// A recognized core TLS 1.3 wire handshake-message type.
///
/// The synthetic `message_hash(254)` transcript value is intentionally absent:
/// RFC 8446 inserts it into a transcript for HelloRetryRequest processing, but
/// it is never received or emitted as a handshake wire message.
enum Tls13HandshakeType {
  /// Initial client parameters and key shares.
  clientHello(1),

  /// Server selection, including the HelloRetryRequest encoding.
  serverHello(2),

  /// Post-handshake resumption ticket.
  newSessionTicket(4),

  /// Zero-length marker ending accepted early data.
  endOfEarlyData(5),

  /// Encrypted server extensions.
  encryptedExtensions(8),

  /// Certificate chain message.
  certificate(11),

  /// Certificate-request parameters.
  certificateRequest(13),

  /// Certificate-key proof over the transcript.
  certificateVerify(15),

  /// Finished verification data.
  finished(20),

  /// Post-handshake traffic-secret update request.
  keyUpdate(24);

  const Tls13HandshakeType(this.wireValue);

  /// Return the one-byte RFC 8446 wire value.
  final int wireValue;

  int get _policyBit => switch (this) {
        Tls13HandshakeType.clientHello => 1 << 0,
        Tls13HandshakeType.serverHello => 1 << 1,
        Tls13HandshakeType.newSessionTicket => 1 << 2,
        Tls13HandshakeType.endOfEarlyData => 1 << 3,
        Tls13HandshakeType.encryptedExtensions => 1 << 4,
        Tls13HandshakeType.certificate => 1 << 5,
        Tls13HandshakeType.certificateRequest => 1 << 6,
        Tls13HandshakeType.certificateVerify => 1 << 7,
        Tls13HandshakeType.finished => 1 << 8,
        Tls13HandshakeType.keyUpdate => 1 << 9,
      };

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        Tls13HandshakeType.clientHello => 'ClientHello',
        Tls13HandshakeType.serverHello => 'ServerHello',
        Tls13HandshakeType.newSessionTicket => 'NewSessionTicket',
        Tls13HandshakeType.endOfEarlyData => 'EndOfEarlyData',
        Tls13HandshakeType.encryptedExtensions => 'EncryptedExtensions',
        Tls13HandshakeType.certificate => 'Certificate',
        Tls13HandshakeType.certificateRequest => 'CertificateRequest',
        Tls13HandshakeType.certificateVerify => 'CertificateVerify',
        Tls13HandshakeType.finished => 'Finished',
        Tls13HandshakeType.keyUpdate => 'KeyUpdate',
      };

  static Tls13HandshakeType _fromWire(int value) => switch (value) {
        1 => Tls13HandshakeType.clientHello,
        2 => Tls13HandshakeType.serverHello,
        4 => Tls13HandshakeType.newSessionTicket,
        5 => Tls13HandshakeType.endOfEarlyData,
        8 => Tls13HandshakeType.encryptedExtensions,
        11 => Tls13HandshakeType.certificate,
        13 => Tls13HandshakeType.certificateRequest,
        15 => Tls13HandshakeType.certificateVerify,
        20 => Tls13HandshakeType.finished,
        24 => Tls13HandshakeType.keyUpdate,
        _ => throw const HandshakeError(
            HandshakeErrorKind.unknownHandshakeType,
          ),
      };
}

/// Stable, payload-free failure categories for policy, decoding, and encoding.
enum HandshakeErrorKind {
  /// A policy allowed no handshake-message type.
  emptyHandshakeTypePolicy,

  /// A policy repeated one handshake-message type.
  duplicateHandshakeType,

  /// A caller body ceiling exceeded the RFC 8446 `uint24` maximum.
  bodyLimitOutOfRange,

  /// Fewer than four bytes were available for a message header.
  truncatedHeader,

  /// The type byte is not a core TLS 1.3 wire handshake type.
  unknownHandshakeType,

  /// The recognized type was not allowed by caller policy.
  disallowedHandshakeType,

  /// The declared or supplied body exceeded caller policy.
  bodyTooLong,

  /// The input ended before the complete declared body.
  truncatedBody,

  /// Exact decoding found bytes after the declared message.
  trailingData,

  /// Caller-provided encoding storage could not hold the complete message.
  outputTooSmall;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        HandshakeErrorKind.emptyHandshakeTypePolicy =>
          'EmptyHandshakeTypePolicy',
        HandshakeErrorKind.duplicateHandshakeType => 'DuplicateHandshakeType',
        HandshakeErrorKind.bodyLimitOutOfRange => 'BodyLimitOutOfRange',
        HandshakeErrorKind.truncatedHeader => 'TruncatedHeader',
        HandshakeErrorKind.unknownHandshakeType => 'UnknownHandshakeType',
        HandshakeErrorKind.disallowedHandshakeType => 'DisallowedHandshakeType',
        HandshakeErrorKind.bodyTooLong => 'BodyTooLong',
        HandshakeErrorKind.truncatedBody => 'TruncatedBody',
        HandshakeErrorKind.trailingData => 'TrailingData',
        HandshakeErrorKind.outputTooSmall => 'OutputTooSmall',
      };
}

/// One redacted TLS handshake-framing failure.
///
/// The value retains only a stable category.  It never stores a wire type,
/// declared length, message body, transcript byte, or caller output buffer.
final class HandshakeError implements Exception {
  const HandshakeError(this.kind);

  final HandshakeErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is HandshakeError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() => 'TLS 1.3 handshake framing error ${kind.debugName}';
}

/// Caller-owned message recognition and body-work policy.
///
/// Construction rejects empty and duplicate allowlists.  A zero body ceiling
/// is valid because `EndOfEarlyData` has an empty body; body-specific rules for
/// every other type belong to later parsers and the handshake state machine.
final class Tls13HandshakePolicy {
  const Tls13HandshakePolicy._({
    required int allowedHandshakeTypes,
    required this.maximumBodyLength,
  }) : _allowedHandshakeTypes = allowedHandshakeTypes;

  /// Validate one explicit handshake-message policy. A negative
  /// ceiling is unrepresentable as the reference `usize` and
  /// joins the out-of-range channel.
  factory Tls13HandshakePolicy(
    List<Tls13HandshakeType> allowedHandshakeTypes,
    int maximumBodyLength,
  ) {
    if (allowedHandshakeTypes.isEmpty) {
      throw const HandshakeError(
        HandshakeErrorKind.emptyHandshakeTypePolicy,
      );
    }
    if (maximumBodyLength < 0 ||
        maximumBodyLength > tls13MaxHandshakeBodyLength) {
      throw const HandshakeError(HandshakeErrorKind.bodyLimitOutOfRange);
    }

    var allowed = 0;
    for (final handshakeType in allowedHandshakeTypes) {
      final bit = handshakeType._policyBit;
      if (allowed & bit != 0) {
        throw const HandshakeError(
          HandshakeErrorKind.duplicateHandshakeType,
        );
      }
      allowed |= bit;
    }

    return Tls13HandshakePolicy._(
      allowedHandshakeTypes: allowed,
      maximumBodyLength: maximumBodyLength,
    );
  }

  final int _allowedHandshakeTypes;

  /// Return the caller's validated body ceiling.
  final int maximumBodyLength;

  /// Return whether this policy allows one recognized wire type.
  bool allows(Tls13HandshakeType handshakeType) =>
      _allowedHandshakeTypes & handshakeType._policyBit != 0;

  @override
  bool operator ==(Object other) =>
      other is Tls13HandshakePolicy &&
      other._allowedHandshakeTypes == _allowedHandshakeTypes &&
      other.maximumBodyLength == maximumBodyLength;

  @override
  int get hashCode => Object.hash(_allowedHandshakeTypes, maximumBodyLength);

  /// Byte-exact with the reference's derived `Debug`. The
  /// bitmask prints as the dependency-free integer the
  /// reference stores.
  @override
  String toString() =>
      'Tls13HandshakePolicy { allowed_handshake_types: $_allowedHandshakeTypes, '
      'maximum_body_length: $maximumBodyLength }';
}

/// One validated borrowed TLS 1.3 handshake message.
///
/// Private fields make the value constructible only through the checked
/// decoder.  `encoded` is exactly the header plus declared body, which is the
/// representation a future transcript owner must hash.
///
/// There is deliberately no custom rendering: the reference's derived `Debug`
/// prints the full body bytes, which is unpinned and unbounded, so mirroring
/// it would turn any log line into a multi-megabyte dump.
final class Tls13HandshakeMessage {
  const Tls13HandshakeMessage._({
    required this.handshakeType,
    required this.body,
    required this.encoded,
  });

  /// Return the recognized and caller-authorized wire type.
  final Tls13HandshakeType handshakeType;

  /// Borrow the exact declared message body. This view aliases
  /// the caller's input, matching the reference borrow.
  final Uint8List body;

  /// Borrow the exact header-plus-body bytes covered by this message.
  /// This view aliases the caller's input, matching the reference borrow.
  final Uint8List encoded;

  @override
  bool operator ==(Object other) =>
      other is Tls13HandshakeMessage &&
      other.handshakeType == handshakeType &&
      _bytesEqual(other.body, body) &&
      _bytesEqual(other.encoded, encoded);

  @override
  int get hashCode => Object.hash(
        handshakeType,
        Object.hashAll(body),
        Object.hashAll(encoded),
      );
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Decode one exact TLS 1.3 handshake message.
///
/// This entry point rejects any trailing bytes.  Use
/// [decodeTls13HandshakePrefix] for a stream containing multiple complete
/// messages or a complete message followed by a partial next message.
Tls13HandshakeMessage decodeTls13Handshake(
  Tls13HandshakePolicy policy,
  Uint8List input,
) {
  final (message: message, remainder: remainder) =
      decodeTls13HandshakePrefix(policy, input);
  if (remainder.isNotEmpty) {
    throw const HandshakeError(HandshakeErrorKind.trailingData);
  }
  return message;
}

/// Decode the first complete TLS 1.3 handshake message and return the stream
/// tail without copying either slice.
///
/// A truncated result means the caller must retain the bytes and reassemble
/// more authenticated record content before retrying.  This function owns no
/// buffering and consumes no input on failure.
({Tls13HandshakeMessage message, Uint8List remainder})
    decodeTls13HandshakePrefix(
  Tls13HandshakePolicy policy,
  Uint8List input,
) {
  if (input.length < tls13HandshakeHeaderLength) {
    throw const HandshakeError(HandshakeErrorKind.truncatedHeader);
  }

  final handshakeType = Tls13HandshakeType._fromWire(input[0]);
  if (!policy.allows(handshakeType)) {
    throw const HandshakeError(
      HandshakeErrorKind.disallowedHandshakeType,
    );
  }

  final bodyLength = _decodeU24(input[1], input[2], input[3]);
  if (bodyLength > policy.maximumBodyLength) {
    throw const HandshakeError(HandshakeErrorKind.bodyTooLong);
  }
  final encodedLength = tls13HandshakeHeaderLength + bodyLength;
  if (input.length < encodedLength) {
    throw const HandshakeError(HandshakeErrorKind.truncatedBody);
  }

  final encoded = Uint8List.sublistView(input, 0, encodedLength);
  final body = Uint8List.sublistView(encoded, tls13HandshakeHeaderLength);
  final remainder = Uint8List.sublistView(input, encodedLength);
  return (
    message: Tls13HandshakeMessage._(
      handshakeType: handshakeType,
      body: body,
      encoded: encoded,
    ),
    remainder: remainder,
  );
}

/// Encode one complete TLS 1.3 handshake message into caller-owned storage.
///
/// Every policy, length, and capacity check happens before the first output
/// byte changes.  Success returns the exact initialized prefix length.
int encodeTls13Handshake(
  Tls13HandshakePolicy policy,
  Tls13HandshakeType handshakeType,
  Uint8List body,
  Uint8List output,
) {
  if (!policy.allows(handshakeType)) {
    throw const HandshakeError(
      HandshakeErrorKind.disallowedHandshakeType,
    );
  }
  if (body.length > policy.maximumBodyLength) {
    throw const HandshakeError(HandshakeErrorKind.bodyTooLong);
  }

  final encodedLength = tls13HandshakeHeaderLength + body.length;
  if (output.length < encodedLength) {
    throw const HandshakeError(HandshakeErrorKind.outputTooSmall);
  }

  output[0] = handshakeType.wireValue;
  final lengthBytes = _encodeU24(body.length);
  output.setRange(1, tls13HandshakeHeaderLength, lengthBytes);
  output.setRange(tls13HandshakeHeaderLength, encodedLength, body);
  return encodedLength;
}

int _decodeU24(int high, int middle, int low) =>
    (high << 16) | (middle << 8) | low;

Uint8List _encodeU24(int value) {
  // The caller proved `value <= TLS13_MAX_HANDSHAKE_BODY_LEN`
  // through the policy ceiling, so the reference's
  // `debug_assert` holds here too.
  assert(value <= tls13MaxHandshakeBodyLength);
  return Uint8List.fromList([
    (value >> 16) & 0xff,
    (value >> 8) & 0xff,
    value & 0xff,
  ]);
}
