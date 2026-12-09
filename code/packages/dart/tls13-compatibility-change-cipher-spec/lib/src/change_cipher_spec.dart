/// Exact TLS 1.3 compatibility ChangeCipherSpec body framing.
///
/// The Dart lane of the Rust
/// `tls13-compatibility-change-cipher-spec` crate. RFC 8446
/// permits a narrow, unprotected compatibility record whose
/// complete body is the single octet `0x01`. This library owns
/// only that canonical body. A later handshake state machine
/// must decide whether the record occurs in an allowed
/// compatibility window and silently discard it outside the
/// transcript.
library;

import 'dart:typed_data';

/// The exact RFC 8446 compatibility ChangeCipherSpec body length.
const compatibilityChangeCipherSpecBodyLength = 1;

/// Typed evidence that one exact compatibility body was canonical.
///
/// The private constructor prevents callers from forging this
/// value without passing through
/// [decodeCompatibilityChangeCipherSpec]. The value retains no
/// caller bytes and grants no handshake-state or transcript
/// authority.
final class CompatibilityChangeCipherSpec {
  const CompatibilityChangeCipherSpec._();

  /// Return the single canonical RFC wire octet.
  int get wireValue => 1;

  /// Bare rendering, byte-exact with the reference's `Debug` impl.
  @override
  String toString() => 'CompatibilityChangeCipherSpec';

  @override
  bool operator ==(Object other) => other is CompatibilityChangeCipherSpec;

  @override
  int get hashCode => 0;
}

/// Stable, payload-free compatibility-body failures.
sealed class CompatibilityChangeCipherSpecErrorKind {
  const CompatibilityChangeCipherSpecErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [CompatibilityChangeCipherSpecError] rendering.
  String get _debug;
}

/// The body was shorter or longer than exactly one byte.
final class InvalidBodyLength extends CompatibilityChangeCipherSpecErrorKind {
  const InvalidBodyLength();

  @override
  String get _debug => 'InvalidBodyLength';

  @override
  bool operator ==(Object other) => other is InvalidBodyLength;

  @override
  int get hashCode => 0;
}

/// The single body octet was not the canonical value `0x01`.
final class InvalidBody extends CompatibilityChangeCipherSpecErrorKind {
  const InvalidBody();

  @override
  String get _debug => 'InvalidBody';

  @override
  bool operator ==(Object other) => other is InvalidBody;

  @override
  int get hashCode => 1;
}

/// Caller-owned output could not hold the complete body.
final class OutputTooSmall extends CompatibilityChangeCipherSpecErrorKind {
  const OutputTooSmall();

  @override
  String get _debug => 'OutputTooSmall';

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 2;
}

/// One redacted compatibility-body failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, CompatibilityChangeCipherSpecError>`.
final class CompatibilityChangeCipherSpecError implements Exception {
  const CompatibilityChangeCipherSpecError(this.kind);

  /// Return the stable failure category.
  final CompatibilityChangeCipherSpecErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is CompatibilityChangeCipherSpecError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() =>
      'TLS 1.3 compatibility ChangeCipherSpec error ${kind._debug}';
}

/// Decode one exact RFC 8446 compatibility ChangeCipherSpec body.
CompatibilityChangeCipherSpec decodeCompatibilityChangeCipherSpec(
    Uint8List body) {
  if (body.length != compatibilityChangeCipherSpecBodyLength) {
    throw const CompatibilityChangeCipherSpecError(InvalidBodyLength());
  }
  if (body[0] != 1) {
    throw const CompatibilityChangeCipherSpecError(InvalidBody());
  }

  return const CompatibilityChangeCipherSpec._();
}

/// Encode one canonical compatibility body into caller-owned output.
///
/// Capacity is validated before the output byte changes. Extra
/// caller capacity remains untouched. Returns the number of
/// bytes written.
int encodeCompatibilityChangeCipherSpec(
  CompatibilityChangeCipherSpec message,
  Uint8List output,
) {
  if (output.isEmpty) {
    throw const CompatibilityChangeCipherSpecError(OutputTooSmall());
  }

  output[0] = message.wireValue;
  return compatibilityChangeCipherSpecBodyLength;
}
