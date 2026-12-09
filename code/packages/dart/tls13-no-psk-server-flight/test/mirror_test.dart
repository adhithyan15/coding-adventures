/// Behavioral mirrors of the Rust `tls13_no_psk_server_flight`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/server_flight.rs`, plus a source-hygiene guard
/// proving the port advances only the message-type order.
library;

import 'dart:io';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_no_psk_server_flight/tls13_no_psk_server_flight.dart';
import 'package:test/test.dart';

const List<Tls13HandshakeType> _allHandshakeTypes = [
  Tls13HandshakeType.clientHello,
  Tls13HandshakeType.serverHello,
  Tls13HandshakeType.newSessionTicket,
  Tls13HandshakeType.endOfEarlyData,
  Tls13HandshakeType.encryptedExtensions,
  Tls13HandshakeType.certificate,
  Tls13HandshakeType.certificateRequest,
  Tls13HandshakeType.certificateVerify,
  Tls13HandshakeType.finished,
  Tls13HandshakeType.keyUpdate,
];

NoPskServerFlight _after(List<Tls13HandshakeType> prefix) {
  final flight = NoPskServerFlight();
  for (final handshakeType in prefix) {
    flight.accept(handshakeType);
  }
  return flight;
}

void main() {
  group('mirrors', () {
    test('accepts server flight without client authentication request', () {
      final flight = NoPskServerFlight();

      expect(
        flight.accept(Tls13HandshakeType.encryptedExtensions),
        ServerFlightState.expectCertificateRequestOrCertificate,
      );
      expect(
        flight.accept(Tls13HandshakeType.certificate),
        ServerFlightState.expectCertificateVerify,
      );
      expect(
        flight.accept(Tls13HandshakeType.certificateVerify),
        ServerFlightState.expectFinished,
      );
      expect(
        flight.accept(Tls13HandshakeType.finished),
        ServerFlightState.complete,
      );

      expect(flight.isComplete, isTrue);
      expect(flight.clientAuthenticationRequested, isFalse);
    });

    test(
        'accepts one certificate request and retains client authentication requirement',
        () {
      final flight = NoPskServerFlight();
      for (final handshakeType in [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificateRequest,
        Tls13HandshakeType.certificate,
        Tls13HandshakeType.certificateVerify,
        Tls13HandshakeType.finished,
      ]) {
        flight.accept(handshakeType);
      }

      expect(flight.isComplete, isTrue);
      expect(flight.clientAuthenticationRequested, isTrue);
    });

    test('unexpected message does not advance or set client authentication',
        () {
      final flight = NoPskServerFlight();
      try {
        flight.accept(Tls13HandshakeType.certificateRequest);
        fail('expected an error');
      } on ServerFlightError catch (error) {
        expect(error.kind, ServerFlightErrorKind.unexpectedMessage);
      }

      expect(flight.state, ServerFlightState.expectEncryptedExtensions);
      expect(flight.clientAuthenticationRequested, isFalse);
    });

    test('duplicate certificate request fails without advancing', () {
      final flight = NoPskServerFlight();
      flight.accept(Tls13HandshakeType.encryptedExtensions);
      flight.accept(Tls13HandshakeType.certificateRequest);

      try {
        flight.accept(Tls13HandshakeType.certificateRequest);
        fail('expected an error');
      } on ServerFlightError catch (error) {
        expect(error.kind, ServerFlightErrorKind.unexpectedMessage);
      }
      expect(flight.state, ServerFlightState.expectCertificate);
      expect(flight.clientAuthenticationRequested, isTrue);
    });

    test('premature finished fails without advancing', () {
      final flight = NoPskServerFlight();
      flight.accept(Tls13HandshakeType.encryptedExtensions);

      try {
        flight.accept(Tls13HandshakeType.finished);
        fail('expected an error');
      } on ServerFlightError catch (error) {
        expect(error.kind, ServerFlightErrorKind.unexpectedMessage);
      }
      expect(
        flight.state,
        ServerFlightState.expectCertificateRequestOrCertificate,
      );
    });

    test('complete flight rejects further messages without mutation', () {
      final flight = NoPskServerFlight();
      for (final handshakeType in [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
        Tls13HandshakeType.certificateVerify,
        Tls13HandshakeType.finished,
      ]) {
        flight.accept(handshakeType);
      }

      try {
        flight.accept(Tls13HandshakeType.newSessionTicket);
        fail('expected an error');
      } on ServerFlightError catch (error) {
        expect(error.kind, ServerFlightErrorKind.alreadyComplete);
      }
      expect(flight.state, ServerFlightState.complete);
    });

    test(
        'every incomplete state rejects all other recognized types without mutation',
        () {
      final cases = <List<Tls13HandshakeType>, List<Tls13HandshakeType>>{
        []: [Tls13HandshakeType.encryptedExtensions],
        [Tls13HandshakeType.encryptedExtensions]: [
          Tls13HandshakeType.certificateRequest,
          Tls13HandshakeType.certificate,
        ],
        [
          Tls13HandshakeType.encryptedExtensions,
          Tls13HandshakeType.certificateRequest,
        ]: [
          Tls13HandshakeType.certificate,
        ],
        [
          Tls13HandshakeType.encryptedExtensions,
          Tls13HandshakeType.certificate,
        ]: [
          Tls13HandshakeType.certificateVerify,
        ],
        [
          Tls13HandshakeType.encryptedExtensions,
          Tls13HandshakeType.certificate,
          Tls13HandshakeType.certificateVerify,
        ]: [
          Tls13HandshakeType.finished,
        ],
      };

      cases.forEach((prefix, allowed) {
        for (final received in _allHandshakeTypes) {
          if (allowed.contains(received)) {
            continue;
          }

          final flight = _after(prefix);
          final stateBefore = flight.state;
          final clientAuthenticationBefore =
              flight.clientAuthenticationRequested;
          try {
            flight.accept(received);
            fail('expected an error');
          } on ServerFlightError catch (error) {
            expect(error.kind, ServerFlightErrorKind.unexpectedMessage);
          }

          expect(flight.state, stateBefore);
          expect(
            flight.clientAuthenticationRequested,
            clientAuthenticationBefore,
          );
        }
      });
    });

    test('diagnostics retain no received message type', () {
      final flight = NoPskServerFlight();
      try {
        flight.accept(Tls13HandshakeType.keyUpdate);
        fail('expected an error');
      } on ServerFlightError catch (error) {
        expect(
          '$error',
          'TLS 1.3 no-PSK server-flight error UnexpectedMessage',
        );
        // Dart carries the `Display` text (single rendering
        // channel); the struct-`Debug` form is pinned by the
        // differential's driver-side reconstruction instead.
        expect('$error'.contains('KeyUpdate'), isFalse);
      }
    });

    test('source advances only the message type order', () {
      final source = File(
        'lib/src/tls13_no_psk_server_flight.dart',
      ).readAsStringSync();
      expect(source.contains('accept('), isTrue);
      for (final forbidden in [
        'transcript(',
        'Transcript(',
        'verify(',
        'decrypt(',
        'sign(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'forbidden: $forbidden',
        );
      }
    });
  });
}
