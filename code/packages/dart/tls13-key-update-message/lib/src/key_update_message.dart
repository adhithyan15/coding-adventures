// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 `KeyUpdate` handshake-body framing: decode one
// complete body into a typed response requirement, and encode
// one typed request back into caller-owned output. This library
// does not rotate traffic secrets or sequence post-handshake
// messages.

import 'dart:typed_data';

/// The exact RFC 8446 `KeyUpdate` body length.
const int keyUpdateBodyLength = 1;

/// The complete RFC 8446 `KeyUpdateRequest` enum.
enum KeyUpdateRequest {
  /// Rotate the receive keys without sending a reciprocal update.
  updateNotRequested(0),

  /// Rotate the receive keys and send one reciprocal non-requesting update.
  updateRequested(1);

  const KeyUpdateRequest(this.wireValue);

  /// The exact RFC wire value.
  final int wireValue;

  /// Whether this request requires a reciprocal `KeyUpdate`.
  bool get requiresResponse => this == KeyUpdateRequest.updateRequested;

  /// The exact reciprocal request required before later application data.
  ///
  /// The later state machine still owns response scheduling and coalescing.
  KeyUpdateRequest? get requiredResponse => switch (this) {
        KeyUpdateRequest.updateNotRequested => null,
        KeyUpdateRequest.updateRequested => KeyUpdateRequest.updateNotRequested,
      };
}

/// Stable, payload-free `KeyUpdate` framing failures.
sealed class KeyUpdateErrorKind {
  const KeyUpdateErrorKind();
}

/// The body was shorter or longer than exactly one byte.
final class InvalidBodyLength extends KeyUpdateErrorKind {
  const InvalidBodyLength();

  @override
  bool operator ==(Object other) => other is InvalidBodyLength;

  @override
  int get hashCode => 0;
}

/// The request byte was neither zero nor one.
final class InvalidRequest extends KeyUpdateErrorKind {
  const InvalidRequest();

  @override
  bool operator ==(Object other) => other is InvalidRequest;

  @override
  int get hashCode => 1;
}

/// Caller-owned output could not hold the complete body.
final class OutputTooSmall extends KeyUpdateErrorKind {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 2;
}

/// One redacted `KeyUpdate` body failure.
final class KeyUpdateError implements Exception {
  const KeyUpdateError(this.kind);

  final KeyUpdateErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is KeyUpdateError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind).
  @override
  String toString() => 'TLS 1.3 KeyUpdate error ${_kindName(kind)}';

  static String _kindName(KeyUpdateErrorKind kind) => switch (kind) {
        InvalidBodyLength() => 'InvalidBodyLength',
        InvalidRequest() => 'InvalidRequest',
        OutputTooSmall() => 'OutputTooSmall',
      };
}

/// Decode exactly one complete RFC 8446 section 4.6.3 `KeyUpdate` body.
KeyUpdateRequest decodeKeyUpdate(Uint8List body) {
  if (body.length != keyUpdateBodyLength) {
    throw const KeyUpdateError(InvalidBodyLength());
  }
  return switch (body[0]) {
    0 => KeyUpdateRequest.updateNotRequested,
    1 => KeyUpdateRequest.updateRequested,
    _ => throw const KeyUpdateError(InvalidRequest()),
  };
}

/// Encode one typed `KeyUpdate` body into caller-owned output.
///
/// Capacity is validated before the single output byte is changed.
/// Extra caller capacity remains untouched. Returns the number of
/// bytes used ([keyUpdateBodyLength]).
int encodeKeyUpdate(KeyUpdateRequest request, Uint8List output) {
  if (output.isEmpty) {
    throw const KeyUpdateError(OutputTooSmall());
  }
  output[0] = request.wireValue;
  return keyUpdateBodyLength;
}
