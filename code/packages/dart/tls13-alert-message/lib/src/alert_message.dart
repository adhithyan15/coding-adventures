/// Allocation-free TLS 1.3 alert message framing and disposition.
///
/// The Dart lane of the Rust `tls13-alert-message` crate. RFC
/// 8446 section 6 gives every alert exactly two octets: one
/// legacy level and one description. TLS 1.3 derives severity
/// from the description, not the received level. Decoding
/// preserves every wire value, while encoding admits only
/// standard descriptions and requires `fatal` for standard
/// error alerts.
library;

import 'dart:typed_data';

/// The exact encoded length of one RFC 8446 alert message.
const alertMessageLength = 2;

/// A standard legacy alert level available to an encoder.
///
/// A decoder deliberately retains the received level as an
/// unclassified byte: TLS 1.3 says that byte can safely be
/// ignored when deciding severity.
enum AlertLevel {
  /// The legacy warning level.
  warning(1),

  /// The legacy fatal level.
  fatal(2);

  const AlertLevel(this.wireValue);

  /// Return the RFC wire value.
  final int wireValue;
}

/// One received alert's TLS 1.3 disposition.
enum AlertDisposition {
  /// Orderly closure of the sender's write side.
  closeNotify,

  /// User cancellation unrelated to a protocol failure.
  userCanceled,

  /// Abortive closure, including every unknown description.
  error,
}

String _dispositionDebug(AlertDisposition disposition) => switch (disposition) {
      AlertDisposition.closeNotify => 'CloseNotify',
      AlertDisposition.userCanceled => 'UserCanceled',
      AlertDisposition.error => 'Error',
    };

/// The RFC 8446 section 6 standard description values.
const _standardDescriptions = <int>{
  0, 10, 20, 22, 40, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, //
  70, 71, 80, 86, 90, 109, 110, 112, 113, 115, 116, 120,
};

/// One exact alert-description wire value.
///
/// The private representation prevents callers from confusing a
/// named standard constant with a differently labelled value.
/// [AlertDescription.fromWire] remains total because TLS 1.3
/// requires unknown descriptions to be treated as errors.
final class AlertDescription {
  const AlertDescription._(this._value);

  /// Orderly closure of one connection direction.
  static const closeNotify = AlertDescription._(0);

  /// An inappropriate protocol message was received.
  static const unexpectedMessage = AlertDescription._(10);

  /// Record deprotection failed.
  static const badRecordMac = AlertDescription._(20);

  /// A record exceeded the protocol or negotiated limit.
  static const recordOverflow = AlertDescription._(22);

  /// No acceptable security-parameter set was negotiated.
  static const handshakeFailure = AlertDescription._(40);

  /// A certificate was corrupt or failed verification.
  static const badCertificate = AlertDescription._(42);

  /// A certificate type was unsupported.
  static const unsupportedCertificate = AlertDescription._(43);

  /// A certificate was revoked.
  static const certificateRevoked = AlertDescription._(44);

  /// A certificate was expired or not yet valid.
  static const certificateExpired = AlertDescription._(45);

  /// An otherwise unspecified certificate failure occurred.
  static const certificateUnknown = AlertDescription._(46);

  /// A syntactically valid field was semantically invalid.
  static const illegalParameter = AlertDescription._(47);

  /// No acceptable trust anchor was found.
  static const unknownCa = AlertDescription._(48);

  /// Access control rejected an otherwise valid credential.
  static const accessDenied = AlertDescription._(49);

  /// Protocol syntax or a length was invalid.
  static const decodeError = AlertDescription._(50);

  /// A handshake cryptographic operation failed.
  static const decryptError = AlertDescription._(51);

  /// The attempted protocol version was unsupported.
  static const protocolVersion = AlertDescription._(70);

  /// Negotiation did not meet the required security level.
  static const insufficientSecurity = AlertDescription._(71);

  /// An internal failure occurred.
  static const internalError = AlertDescription._(80);

  /// A prohibited fallback was detected.
  static const inappropriateFallback = AlertDescription._(86);

  /// A user canceled the handshake without a protocol failure.
  static const userCanceled = AlertDescription._(90);

  /// A mandatory extension was absent.
  static const missingExtension = AlertDescription._(109);

  /// A prohibited or unsupported extension was received.
  static const unsupportedExtension = AlertDescription._(110);

  /// No certificate name matched the requested name.
  static const unrecognizedName = AlertDescription._(112);

  /// A certificate-status response was invalid.
  static const badCertificateStatusResponse = AlertDescription._(113);

  /// A PSK identity was unknown.
  static const unknownPskIdentity = AlertDescription._(115);

  /// A client certificate was required but unavailable.
  static const certificateRequired = AlertDescription._(116);

  /// No application protocol could be negotiated.
  static const noApplicationProtocol = AlertDescription._(120);

  /// Retain any received description value, including an unknown one.
  ///
  /// Values outside `0..255` are unrepresentable as the
  /// reference `u8` and throw [ArgumentError].
  factory AlertDescription.fromWire(int value) {
    if (value < 0 || value > 255) {
      throw ArgumentError.value(
          value, 'value', 'must be a u8 description value');
    }
    return AlertDescription._(value);
  }

  final int _value;

  /// Return the exact received or standard wire value.
  int get wireValue => _value;

  /// Return whether RFC 8446 section 6 names this description.
  bool get isStandard => _standardDescriptions.contains(_value);

  /// Classify this description under TLS 1.3 rules.
  ///
  /// Unknown descriptions fail closed as errors. The legacy
  /// level is not an input because RFC 8446 requires error
  /// classification regardless of it.
  AlertDisposition get disposition => switch (_value) {
        0 => AlertDisposition.closeNotify,
        90 => AlertDisposition.userCanceled,
        _ => AlertDisposition.error,
      };

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the standard flag and disposition escape.
  @override
  String toString() => 'AlertDescription { standard: $isStandard, '
      'disposition: ${_dispositionDebug(disposition)}, .. }';

  @override
  bool operator ==(Object other) =>
      other is AlertDescription && other._value == _value;

  @override
  int get hashCode => _value.hashCode;
}

/// One decoded two-octet TLS 1.3 alert.
final class ReceivedAlert {
  const ReceivedAlert._({
    required this.legacyLevel,
    required this.description,
  });

  /// Return the exact untrusted legacy level byte.
  final int legacyLevel;

  /// Return the exact recognized-or-unknown description value.
  final AlertDescription description;

  /// Return a named level only when the peer sent a standard value.
  AlertLevel? get recognizedLegacyLevel => switch (legacyLevel) {
        1 => AlertLevel.warning,
        2 => AlertLevel.fatal,
        _ => null,
      };

  /// Return the TLS 1.3 disposition, ignoring the unreliable legacy level.
  AlertDisposition get disposition => description.disposition;

  /// Rendering, byte-exact with the reference's derived `Debug`
  /// impl (which nests the redacted description rendering).
  @override
  String toString() =>
      'ReceivedAlert { legacy_level: $legacyLevel, description: $description }';

  @override
  bool operator ==(Object other) =>
      other is ReceivedAlert &&
      other.legacyLevel == legacyLevel &&
      other.description == description;

  @override
  int get hashCode => Object.hash(legacyLevel, description);
}

/// Stable, payload-free alert framing and encoding failures.
sealed class AlertErrorKind {
  const AlertErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact [AlertError]
  /// rendering.
  String get _debug;
}

/// A decoded value was shorter or longer than two octets.
final class InvalidMessageLength extends AlertErrorKind {
  const InvalidMessageLength();

  @override
  String get _debug => 'InvalidMessageLength';

  @override
  bool operator ==(Object other) => other is InvalidMessageLength;

  @override
  int get hashCode => 0;
}

/// An encoder was asked to send an unknown description.
final class UnknownDescriptionForEncoding extends AlertErrorKind {
  const UnknownDescriptionForEncoding();

  @override
  String get _debug => 'UnknownDescriptionForEncoding';

  @override
  bool operator ==(Object other) => other is UnknownDescriptionForEncoding;

  @override
  int get hashCode => 1;
}

/// A standard error alert was not assigned the required fatal level.
final class ErrorAlertMustBeFatal extends AlertErrorKind {
  const ErrorAlertMustBeFatal();

  @override
  String get _debug => 'ErrorAlertMustBeFatal';

  @override
  bool operator ==(Object other) => other is ErrorAlertMustBeFatal;

  @override
  int get hashCode => 2;
}

/// Caller-owned output could not hold the complete two-octet alert.
final class OutputTooSmall extends AlertErrorKind {
  const OutputTooSmall();

  @override
  String get _debug => 'OutputTooSmall';

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 3;
}

/// One redacted alert failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, AlertError>`.
final class AlertError implements Exception {
  const AlertError(this.kind);

  /// Return the stable failure category.
  final AlertErrorKind kind;

  @override
  bool operator ==(Object other) => other is AlertError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'TLS 1.3 alert error ${kind._debug}';
}

/// Decode exactly one complete RFC 8446 section 6 alert message.
///
/// Every description byte is accepted because an unknown
/// description has the defined fail-closed error disposition.
/// Every level byte is retained but is excluded from
/// disposition classification.
ReceivedAlert decodeAlertMessage(Uint8List input) {
  if (input.length != alertMessageLength) {
    throw const AlertError(InvalidMessageLength());
  }

  return ReceivedAlert._(
    legacyLevel: input[0],
    description: AlertDescription.fromWire(input[1]),
  );
}

/// Encode one standard TLS 1.3 alert into caller-owned output.
///
/// Section 6.2 error alerts require the fatal legacy level.
/// Closure alerts may retain either standard level because their
/// disposition comes from the description. Validation completes
/// before output is changed. Returns the number of bytes written.
int encodeAlertMessage(
  AlertLevel level,
  AlertDescription description,
  Uint8List output,
) {
  if (!description.isStandard) {
    throw const AlertError(UnknownDescriptionForEncoding());
  }
  if (description.disposition == AlertDisposition.error &&
      level != AlertLevel.fatal) {
    throw const AlertError(ErrorAlertMustBeFatal());
  }
  if (output.length < alertMessageLength) {
    throw const AlertError(OutputTooSmall());
  }

  output[0] = level.wireValue;
  output[1] = description.wireValue;
  return alertMessageLength;
}
