/// Edge tests: exact diagnostics, value semantics, disposition
/// tables, and encoder matrices.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_alert_message/tls13_alert_message.dart';
import 'package:test/test.dart';

const _standardDescriptions = [
  AlertDescription.closeNotify,
  AlertDescription.unexpectedMessage,
  AlertDescription.badRecordMac,
  AlertDescription.recordOverflow,
  AlertDescription.handshakeFailure,
  AlertDescription.badCertificate,
  AlertDescription.unsupportedCertificate,
  AlertDescription.certificateRevoked,
  AlertDescription.certificateExpired,
  AlertDescription.certificateUnknown,
  AlertDescription.illegalParameter,
  AlertDescription.unknownCa,
  AlertDescription.accessDenied,
  AlertDescription.decodeError,
  AlertDescription.decryptError,
  AlertDescription.protocolVersion,
  AlertDescription.insufficientSecurity,
  AlertDescription.internalError,
  AlertDescription.inappropriateFallback,
  AlertDescription.userCanceled,
  AlertDescription.missingExtension,
  AlertDescription.unsupportedExtension,
  AlertDescription.unrecognizedName,
  AlertDescription.badCertificateStatusResponse,
  AlertDescription.unknownPskIdentity,
  AlertDescription.certificateRequired,
  AlertDescription.noApplicationProtocol,
];

void main() {
  test('error_message_text', () {
    expect(const AlertError(InvalidMessageLength()).toString(),
        'TLS 1.3 alert error InvalidMessageLength');
    expect(const AlertError(UnknownDescriptionForEncoding()).toString(),
        'TLS 1.3 alert error UnknownDescriptionForEncoding');
    expect(const AlertError(ErrorAlertMustBeFatal()).toString(),
        'TLS 1.3 alert error ErrorAlertMustBeFatal');
    expect(const AlertError(OutputTooSmall()).toString(),
        'TLS 1.3 alert error OutputTooSmall');
  });

  test('kind_error_and_value_semantics', () {
    expect(const InvalidMessageLength(), const InvalidMessageLength());
    expect(const UnknownDescriptionForEncoding(),
        const UnknownDescriptionForEncoding());
    expect(const ErrorAlertMustBeFatal(), const ErrorAlertMustBeFatal());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const InvalidMessageLength(), isNot(const OutputTooSmall()));
    expect(const InvalidMessageLength().hashCode,
        const InvalidMessageLength().hashCode);
    expect(const UnknownDescriptionForEncoding().hashCode,
        const UnknownDescriptionForEncoding().hashCode);
    expect(const ErrorAlertMustBeFatal().hashCode,
        const ErrorAlertMustBeFatal().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(const AlertError(InvalidMessageLength()),
        const AlertError(InvalidMessageLength()));
    expect(const AlertError(InvalidMessageLength()).hashCode,
        const AlertError(InvalidMessageLength()).hashCode);
    expect(const AlertError(InvalidMessageLength()),
        isNot(const AlertError(OutputTooSmall())));

    expect(AlertDescription.decodeError, AlertDescription.decodeError);
    expect(AlertDescription.decodeError.hashCode,
        AlertDescription.decodeError.hashCode);
    expect(AlertDescription.decodeError, isNot(AlertDescription.decryptError));
    expect(AlertDescription.decodeError == 'decode', isFalse);
    expect(AlertDescription.decodeError.wireValue, 50);
    expect(AlertLevel.warning.wireValue, 1);
    expect(AlertLevel.fatal.wireValue, 2);

    final first = decodeAlertMessage(Uint8List.fromList([1, 50]));
    final second = decodeAlertMessage(Uint8List.fromList([1, 50]));
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(decodeAlertMessage(Uint8List.fromList([2, 50]))));
    expect(first, isNot(decodeAlertMessage(Uint8List.fromList([1, 51]))));
    expect(first == 'alert', isFalse);
  });

  test('renderings_are_exact', () {
    expect(AlertDescription.decodeError.toString(),
        'AlertDescription { standard: true, disposition: Error, .. }');
    expect(AlertDescription.closeNotify.toString(),
        'AlertDescription { standard: true, disposition: CloseNotify, .. }');
    expect(AlertDescription.userCanceled.toString(),
        'AlertDescription { standard: true, disposition: UserCanceled, .. }');
    expect(AlertDescription.fromWire(255).toString(),
        'AlertDescription { standard: false, disposition: Error, .. }');
    expect(
        decodeAlertMessage(Uint8List.fromList([1, 50])).toString(),
        'ReceivedAlert { legacy_level: 1, description: AlertDescription '
        '{ standard: true, disposition: Error, .. } }');
  });

  test('from_wire_edges', () {
    expect(() => AlertDescription.fromWire(-1), throwsArgumentError);
    expect(() => AlertDescription.fromWire(256), throwsArgumentError);
    expect(AlertDescription.fromWire(0), AlertDescription.closeNotify);
    expect(AlertDescription.fromWire(255).isStandard, isFalse);
    expect(alertMessageLength, 2);
  });

  test('disposition_table', () {
    for (final description in _standardDescriptions) {
      final expected = switch (description.wireValue) {
        0 => AlertDisposition.closeNotify,
        90 => AlertDisposition.userCanceled,
        _ => AlertDisposition.error,
      };
      expect(description.disposition, expected,
          reason: 'wire ${description.wireValue}');
    }
    for (final value in [1, 2, 11, 89, 91, 255]) {
      expect(
          AlertDescription.fromWire(value).disposition, AlertDisposition.error);
    }
  });

  test('encoder_level_matrix', () {
    // Every standard error description requires fatal; both
    // closures accept either level.
    for (final description in _standardDescriptions) {
      final output = Uint8List(2);
      if (description.disposition == AlertDisposition.error) {
        expect(
            () => encodeAlertMessage(AlertLevel.warning, description, output),
            throwsA(const AlertError(ErrorAlertMustBeFatal())));
        expect(encodeAlertMessage(AlertLevel.fatal, description, output), 2);
      } else {
        expect(encodeAlertMessage(AlertLevel.warning, description, output), 2);
        expect(encodeAlertMessage(AlertLevel.fatal, description, output), 2);
      }
      expect(output, orderedEquals([output[0], description.wireValue]));
    }
  });
}
