/// Edge tests for
/// `coding_adventures_tls13_no_psk_server_flight`: exact
/// renderings, equality, completion terminality, flag
/// retention, and per-accept returns.
library;

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_no_psk_server_flight/tls13_no_psk_server_flight.dart';
import 'package:test/test.dart';

NoPskServerFlight _after(List<Tls13HandshakeType> prefix) {
  final flight = NoPskServerFlight();
  for (final handshakeType in prefix) {
    flight.accept(handshakeType);
  }
  return flight;
}

void main() {
  group('edges', () {
    test('renderings carry the exact debug spellings', () {
      expect(
        '${NoPskServerFlight()}',
        'NoPskServerFlight { state: ExpectEncryptedExtensions, '
            'client_authentication_requested: false }',
      );
      expect(
        '${_after([
              Tls13HandshakeType.encryptedExtensions,
              Tls13HandshakeType.certificateRequest
            ])}',
        'NoPskServerFlight { state: ExpectCertificate, '
            'client_authentication_requested: true }',
      );
      expect(
        '${_after([
              Tls13HandshakeType.encryptedExtensions,
              Tls13HandshakeType.certificate,
              Tls13HandshakeType.certificateVerify,
              Tls13HandshakeType.finished
            ])}',
        'NoPskServerFlight { state: Complete, '
            'client_authentication_requested: false }',
      );
      final states = <ServerFlightState, String>{
        ServerFlightState.expectEncryptedExtensions:
            'ExpectEncryptedExtensions',
        ServerFlightState.expectCertificateRequestOrCertificate:
            'ExpectCertificateRequestOrCertificate',
        ServerFlightState.expectCertificate: 'ExpectCertificate',
        ServerFlightState.expectCertificateVerify: 'ExpectCertificateVerify',
        ServerFlightState.expectFinished: 'ExpectFinished',
        ServerFlightState.complete: 'Complete',
      };
      states.forEach((state, debug) {
        expect(state.debugName, debug);
      });
      expect(
        ServerFlightErrorKind.unexpectedMessage.debugName,
        'UnexpectedMessage',
      );
      expect(
        ServerFlightErrorKind.alreadyComplete.debugName,
        'AlreadyComplete',
      );
      expect(
        '${const ServerFlightError(ServerFlightErrorKind.unexpectedMessage)}',
        'TLS 1.3 no-PSK server-flight error UnexpectedMessage',
      );
      expect(
        '${const ServerFlightError(ServerFlightErrorKind.alreadyComplete)}',
        'TLS 1.3 no-PSK server-flight error AlreadyComplete',
      );
    });

    test('flights and errors compare by value', () {
      final flightA = _after([Tls13HandshakeType.encryptedExtensions]);
      final flightB = _after([Tls13HandshakeType.encryptedExtensions]);
      expect(flightA, flightB);
      expect(flightA.hashCode, flightB.hashCode);
      expect(flightA, flightA);
      expect(flightA == NoPskServerFlight(), isFalse);
      expect(
        flightA ==
            _after([
              Tls13HandshakeType.encryptedExtensions,
              Tls13HandshakeType.certificateRequest,
            ]),
        isFalse,
      );
      // Same state, different retained flag.
      final withRequest = _after([
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificateRequest,
        Tls13HandshakeType.certificate,
      ]);
      final withoutRequest = _after([
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
      ]);
      expect(withRequest.state, withoutRequest.state);
      expect(withRequest == withoutRequest, isFalse);
      expect(flightA == 'not a flight', isFalse);

      const error = ServerFlightError(ServerFlightErrorKind.alreadyComplete);
      expect(error,
          const ServerFlightError(ServerFlightErrorKind.alreadyComplete));
      expect(
        error.hashCode,
        const ServerFlightError(ServerFlightErrorKind.alreadyComplete).hashCode,
      );
      expect(
        error ==
            const ServerFlightError(ServerFlightErrorKind.unexpectedMessage),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('completed flights reject every type without mutation', () {
      for (final path in [
        [
          Tls13HandshakeType.encryptedExtensions,
          Tls13HandshakeType.certificate,
          Tls13HandshakeType.certificateVerify,
          Tls13HandshakeType.finished,
        ],
        [
          Tls13HandshakeType.encryptedExtensions,
          Tls13HandshakeType.certificateRequest,
          Tls13HandshakeType.certificate,
          Tls13HandshakeType.certificateVerify,
          Tls13HandshakeType.finished,
        ],
      ]) {
        for (final received in Tls13HandshakeType.values) {
          final flight = _after(path);
          try {
            flight.accept(received);
            fail('expected an error');
          } on ServerFlightError catch (error) {
            expect(error.kind, ServerFlightErrorKind.alreadyComplete);
          }
          expect(flight.state, ServerFlightState.complete);
          expect(flight.isComplete, isTrue);
        }
      }
    });

    test('client authentication flag persists once set', () {
      final flight = NoPskServerFlight();
      expect(flight.clientAuthenticationRequested, isFalse);
      flight.accept(Tls13HandshakeType.encryptedExtensions);
      expect(flight.clientAuthenticationRequested, isFalse);
      flight.accept(Tls13HandshakeType.certificateRequest);
      expect(flight.clientAuthenticationRequested, isTrue);
      flight.accept(Tls13HandshakeType.certificate);
      expect(flight.clientAuthenticationRequested, isTrue);
      expect(flight.state, ServerFlightState.expectCertificateVerify);
      flight.accept(Tls13HandshakeType.certificateVerify);
      expect(flight.clientAuthenticationRequested, isTrue);
      expect(flight.state, ServerFlightState.expectFinished);
      flight.accept(Tls13HandshakeType.finished);
      expect(flight.clientAuthenticationRequested, isTrue);
      expect(flight.isComplete, isTrue);
    });

    test('accept returns each next state on the request path', () {
      final flight = NoPskServerFlight();
      expect(
        flight.accept(Tls13HandshakeType.encryptedExtensions),
        ServerFlightState.expectCertificateRequestOrCertificate,
      );
      expect(
        flight.accept(Tls13HandshakeType.certificateRequest),
        ServerFlightState.expectCertificate,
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
    });
  });
}
