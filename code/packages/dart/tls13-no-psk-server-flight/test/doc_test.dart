/// README example test for
/// `coding_adventures_tls13_no_psk_server_flight`: the
/// documented snippet starts one flight.
library;

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_no_psk_server_flight/tls13_no_psk_server_flight.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet starts the flight', () {
      final flight = NoPskServerFlight();
      final next = flight.accept(Tls13HandshakeType.encryptedExtensions);
      expect(next, ServerFlightState.expectCertificateRequestOrCertificate);
      expect(flight.state, next);
    });
  });
}
