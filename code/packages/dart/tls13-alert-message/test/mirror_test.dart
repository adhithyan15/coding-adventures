/// Mirror tests for `coding_adventures_tls13_alert_message`:
/// the reference
/// `tls13-alert-message/tests/tls13_alert_message.rs`
/// suite, ported 1:1.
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
  test('standard_registry_matches_rfc_8446_and_has_no_duplicates', () {
    expect(alertMessageLength, 2);
    expect(_standardDescriptions.length, 27);

    for (var index = 0; index < _standardDescriptions.length; index++) {
      final description = _standardDescriptions[index];
      expect(description.isStandard, isTrue);
      expect(AlertDescription.fromWire(description.wireValue), description);
      for (final other in _standardDescriptions.skip(index + 1)) {
        expect(description.wireValue, isNot(other.wireValue));
      }
    }
  });

  test('closure_disposition_ignores_every_legacy_level_value', () {
    for (var legacyLevel = 0; legacyLevel <= 255; legacyLevel++) {
      final close = decodeAlertMessage(Uint8List.fromList([legacyLevel, 0]));
      expect(close.legacyLevel, legacyLevel);
      expect(close.description, AlertDescription.closeNotify);
      expect(close.disposition, AlertDisposition.closeNotify);

      final canceled =
          decodeAlertMessage(Uint8List.fromList([legacyLevel, 90]));
      expect(canceled.disposition, AlertDisposition.userCanceled);
    }
  });

  test('defined_error_alerts_are_errors_regardless_of_legacy_level', () {
    for (final description in _standardDescriptions) {
      if (description.disposition == AlertDisposition.closeNotify ||
          description.disposition == AlertDisposition.userCanceled) {
        continue;
      }
      for (final legacyLevel in [0, 1, 2, 255]) {
        final alert = decodeAlertMessage(
            Uint8List.fromList([legacyLevel, description.wireValue]));
        expect(alert.disposition, AlertDisposition.error);
      }
    }
  });

  test('unknown_descriptions_fail_closed_as_errors', () {
    for (var value = 0; value <= 255; value++) {
      final description = AlertDescription.fromWire(value);
      if (description.isStandard) {
        continue;
      }
      final alert = decodeAlertMessage(Uint8List.fromList([1, value]));
      expect(alert.description.wireValue, value);
      expect(alert.disposition, AlertDisposition.error);
    }
  });

  test('recognized_legacy_levels_are_metadata_only', () {
    final warning = decodeAlertMessage(Uint8List.fromList([1, 50]));
    expect(warning.recognizedLegacyLevel, AlertLevel.warning);
    expect(warning.disposition, AlertDisposition.error);

    final fatal = decodeAlertMessage(Uint8List.fromList([2, 0]));
    expect(fatal.recognizedLegacyLevel, AlertLevel.fatal);
    expect(fatal.disposition, AlertDisposition.closeNotify);

    final unknown = decodeAlertMessage(Uint8List.fromList([3, 0]));
    expect(unknown.recognizedLegacyLevel, isNull);
    expect(unknown.disposition, AlertDisposition.closeNotify);
  });

  test('exact_decoder_rejects_truncation_and_padding', () {
    for (final input in [
      <int>[],
      [1],
      [1, 0, 0],
    ]) {
      try {
        decodeAlertMessage(Uint8List.fromList(input));
        fail('expected an error');
      } on AlertError catch (e) {
        expect(e.kind, const InvalidMessageLength());
      }
    }
  });

  test('encoder_round_trips_standard_closure_and_error_alerts', () {
    final cases = [
      (AlertLevel.warning, AlertDescription.closeNotify),
      (AlertLevel.fatal, AlertDescription.userCanceled),
      (AlertLevel.fatal, AlertDescription.decodeError),
      (AlertLevel.fatal, AlertDescription.noApplicationProtocol),
    ];

    for (final (level, description) in cases) {
      final output = Uint8List.fromList(List<int>.filled(4, 0xa5));
      final used = encodeAlertMessage(level, description, output);
      expect(used, alertMessageLength);
      expect(output[0], level.wireValue);
      expect(output[1], description.wireValue);
      expect(output.sublist(used), orderedEquals([0xa5, 0xa5]));

      final decoded =
          decodeAlertMessage(Uint8List.sublistView(output, 0, used));
      expect(decoded.description, description);
    }
  });

  test('encoder_rejects_nonfatal_error_and_unknown_description_atomically', () {
    final output = Uint8List.fromList(List<int>.filled(4, 0xa5));
    try {
      encodeAlertMessage(
          AlertLevel.warning, AlertDescription.decodeError, output);
      fail('expected an error');
    } on AlertError catch (e) {
      expect(e.kind, const ErrorAlertMustBeFatal());
    }
    expect(output, orderedEquals(List<int>.filled(4, 0xa5)));

    try {
      encodeAlertMessage(
          AlertLevel.fatal, AlertDescription.fromWire(255), output);
      fail('expected an error');
    } on AlertError catch (e) {
      expect(e.kind, const UnknownDescriptionForEncoding());
    }
    expect(output, orderedEquals(List<int>.filled(4, 0xa5)));
  });

  test('short_output_is_rejected_before_mutation', () {
    for (var length = 0; length < alertMessageLength; length++) {
      final output =
          Uint8List.fromList(List<int>.filled(alertMessageLength, 0xa5));
      try {
        encodeAlertMessage(AlertLevel.warning, AlertDescription.closeNotify,
            Uint8List.sublistView(output, 0, length));
        fail('expected an error');
      } on AlertError catch (e) {
        expect(e.kind, const OutputTooSmall());
      }
      expect(output, orderedEquals(List<int>.filled(alertMessageLength, 0xa5)));
    }
  });

  test('diagnostics_do_not_disclose_wire_values', () {
    final description = AlertDescription.fromWire(255);
    final descriptionDebug = description.toString();
    expect(descriptionDebug.contains('standard: false'), isTrue);
    expect(descriptionDebug.contains('Error'), isTrue);
    expect(descriptionDebug.contains('255'), isFalse);

    try {
      decodeAlertMessage(Uint8List.fromList([1]));
      fail('expected an error');
    } on AlertError catch (e) {
      expect(e.toString(), 'TLS 1.3 alert error InvalidMessageLength');
    }
  });
}
