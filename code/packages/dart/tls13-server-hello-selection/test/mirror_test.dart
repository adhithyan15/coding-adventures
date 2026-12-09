/// Behavioral mirrors of the Rust `tls13_server_hello_selection`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_server_hello_selection.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:test/test.dart';

final List<int> _sessionId = 'client-session'.codeUnits;

CipherSuitePolicy _policy(List<CipherSuite> suites) => CipherSuitePolicy([
      for (final suite in suites)
        CipherSuitePolicyEntry(suite, BigInt.from(1000)),
    ]);

Uint8List _clientBody(List<int> sessionId, List<int> suites) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x11),
      sessionId.length,
      ...sessionId,
      ((suites.length * 2) >> 8) & 0xff,
      (suites.length * 2) & 0xff,
      for (final suite in suites) ...[(suite >> 8) & 0xff, suite & 0xff],
      1,
      0,
      0,
      8,
      0,
      43,
      0,
      4,
      0x03,
      0x04,
      0x03,
      0x03,
    ]);

Uint8List _serverBody(List<int> sessionId, int suite, List<int> random) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...random,
      sessionId.length,
      ...sessionId,
      (suite >> 8) & 0xff,
      suite & 0xff,
      0,
      0,
      6,
      0,
      43,
      0,
      2,
      0x03,
      0x04,
    ]);

ClientHelloLimits _clientLimits() => ClientHelloLimits(
      8,
      ExtensionBlockLimits(64, 8),
    );

Tls13ServerHelloLimits _serverLimits() => Tls13ServerHelloLimits(256, 64, 8);

void main() {
  group('mirrors', () {
    test('binds an ordinary server selection to the exact client evidence', () {
      final suites = [0x1302, 0x1301];
      final clientBytes = _clientBody(_sessionId, suites);
      final serverBytes =
          _serverBody(_sessionId, 0x1301, List<int>.filled(32, 0x22));
      final client = decodeClientHello(clientBytes, _clientLimits());
      final server = decodeTls13ServerHello(serverBytes, _serverLimits());
      final offer = ClientCipherSuiteOffer(
        suites,
        _policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );

      final bound = bindServerHelloSelection(client, offer, server);

      expect(bound.kind, Tls13ServerHelloKind.serverHello);
      expect(identical(bound.clientHello, client), isTrue);
      expect(identical(bound.serverHello, server), isTrue);
      expect(identical(bound.clientOffer, offer), isTrue);
      expect(
        bound.cipherSuite.parameters,
        CipherSuite.tlsAes128GcmSha256.parameters,
      );
      expect(bound.cipherSuite.recordLimit, BigInt.from(1000));
    });

    test('binds the exact retry shape without advancing retry state', () {
      final suites = [0x1301];
      final clientBytes = _clientBody(_sessionId, suites);
      final serverBytes = _serverBody(
        _sessionId,
        0x1301,
        tls13HelloRetryRequestRandom,
      );
      final client = decodeClientHello(clientBytes, _clientLimits());
      final server = decodeTls13ServerHello(serverBytes, _serverLimits());
      final offer = ClientCipherSuiteOffer(
        suites,
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );

      final bound = bindServerHelloSelection(client, offer, server);
      expect(bound.kind, Tls13ServerHelloKind.helloRetryRequest);
    });

    test('rejects detached offer evidence with any vector difference', () {
      final clientSuites = [0x1302, 0x1301];
      final clientBytes = _clientBody(_sessionId, clientSuites);
      final serverBytes =
          _serverBody(_sessionId, 0x1301, List<int>.filled(32, 0x22));
      final suitePolicy = _policy([
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
      ]);

      for (final detached in [
        [0x1301],
        [0x1301, 0x1302],
        [0x1302, 0x1303],
      ]) {
        final client = decodeClientHello(clientBytes, _clientLimits());
        final server = decodeTls13ServerHello(serverBytes, _serverLimits());
        final offer = ClientCipherSuiteOffer(detached, suitePolicy);
        try {
          bindServerHelloSelection(client, offer, server);
          fail('expected an error for $detached');
        } on ServerHelloSelectionError catch (error) {
          expect(error, const ClientOfferMismatch());
        }
      }
    });

    test('rejects a different legacy session id echo', () {
      final suites = [0x1301];
      final clientBytes = _clientBody(_sessionId, suites);
      final serverBytes = _serverBody(
        'other-session'.codeUnits,
        0x1301,
        List<int>.filled(32, 0x22),
      );
      final client = decodeClientHello(clientBytes, _clientLimits());
      final server = decodeTls13ServerHello(serverBytes, _serverLimits());
      final offer = ClientCipherSuiteOffer(
        suites,
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );

      try {
        bindServerHelloSelection(client, offer, server);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const LegacySessionIdEchoMismatch());
      }
    });

    test('preserves unoffered and policy rejected selection categories', () {
      final clientSuites = [0x1301, 0x1302];
      final clientBytes = _clientBody(_sessionId, clientSuites);

      final unofferedBytes =
          _serverBody(_sessionId, 0x1303, List<int>.filled(32, 0x22));
      final client = decodeClientHello(clientBytes, _clientLimits());
      final unoffered = decodeTls13ServerHello(unofferedBytes, _serverLimits());
      final offer = ClientCipherSuiteOffer(
        clientSuites,
        _policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );
      try {
        bindServerHelloSelection(client, offer, unoffered);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(
          error,
          const CipherSuiteSelection(UnofferedServerSelection()),
        );
      }

      final retry = decodeClientHello(clientBytes, _clientLimits());
      final rejectedBytes =
          _serverBody(_sessionId, 0x1302, List<int>.filled(32, 0x22));
      final rejected = decodeTls13ServerHello(rejectedBytes, _serverLimits());
      final narrowOffer = ClientCipherSuiteOffer(
        clientSuites,
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );
      try {
        bindServerHelloSelection(retry, narrowOffer, rejected);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(
          error,
          const CipherSuiteSelection(
            PolicyRejectedServerSelection(
              PolicyError.disallowedCipherSuite,
            ),
          ),
        );
      }
    });

    test('diagnostics are stable and retain no handshake payloads', () {
      final errors = <ServerHelloSelectionError, String>{
        const ClientOfferMismatch():
            'cipher-suite offer does not match the exact ClientHello',
        const LegacySessionIdEchoMismatch():
            'ServerHello legacy session ID does not match the ClientHello',
        const CipherSuiteSelection(UnofferedServerSelection()):
            'ServerHello cipher-suite selection was not authorized',
      };
      errors.forEach((error, expected) {
        expect('$error', expected);
        expect(error.debugName.contains('client-session'), isFalse);
      });

      final nested = const CipherSuiteSelection(UnofferedServerSelection());
      expect(
        '${nested.cause}',
        'server selected an unoffered TLS cipher suite',
      );

      final suites = [0x1301];
      final clientBytes = _clientBody(_sessionId, suites);
      final serverBytes =
          _serverBody(_sessionId, 0x1301, List<int>.filled(32, 0x22));
      final client = decodeClientHello(clientBytes, _clientLimits());
      final server = decodeTls13ServerHello(serverBytes, _serverLimits());
      final offer = ClientCipherSuiteOffer(
        suites,
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );
      final debug = '${bindServerHelloSelection(client, offer, server)}';
      expect(debug.contains('[POLICY-BOUND]'), isTrue);
      expect(debug.contains('[RETAINED]'), isTrue);
      for (final disclosed in ['client-session', '4865', '0x1301']) {
        expect(debug.contains(disclosed), isFalse);
      }
    });
  });
}
