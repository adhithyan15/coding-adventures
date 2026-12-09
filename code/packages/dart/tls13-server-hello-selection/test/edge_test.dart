/// Edge tests for
/// `coding_adventures_tls13_server_hello_selection`: exact
/// renderings, full cause re-spellings, equality, check
/// order, and comparison edges.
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
  group('edges', () {
    test('binding renders exactly', () {
      final client = decodeClientHello(
        _clientBody(_sessionId, [0x1301]),
        _clientLimits(),
      );
      final server = decodeTls13ServerHello(
        _serverBody(_sessionId, 0x1301, List<int>.filled(32, 0x22)),
        _serverLimits(),
      );
      final offer = ClientCipherSuiteOffer(
        [0x1301],
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );
      final bound = bindServerHelloSelection(client, offer, server);
      expect(
        '$bound',
        'BoundServerHelloSelection { client_hello: "[RETAINED]", '
            'client_offer: "[POLICY-BOUND]", server_hello: "[RETAINED]", '
            'kind: ServerHello, cipher_suite: "[POLICY-BOUND]" }',
      );
    });

    test('debug names re-spell every dependency cause', () {
      expect(const ClientOfferMismatch().debugName, 'ClientOfferMismatch');
      expect(
        const LegacySessionIdEchoMismatch().debugName,
        'LegacySessionIdEchoMismatch',
      );
      final causes = <CipherSuiteOfferError, String>{
        const EmptyOffer(): 'EmptyOffer',
        const TooManyCipherSuites(): 'TooManyCipherSuites',
        // NOTE: Dart class names differ from these
        // reference spellings by design.
        const DuplicateOfferCipherSuite(): 'DuplicateCipherSuite',
        const NoPolicyAuthorizedCipherSuite(): 'NoPolicyAuthorizedCipherSuite',
        const OfferOutputTooSmall(): 'OutputTooSmall',
        const UnofferedServerSelection(): 'UnofferedServerSelection',
      };
      causes.forEach((cause, name) {
        expect(
          CipherSuiteSelection(cause).debugName,
          'CipherSuiteSelection($name)',
        );
      });
      const policyCauses = <PolicyError, String>{
        PolicyError.unknownCipherSuite: 'UnknownCipherSuite',
        PolicyError.emptyPolicy: 'EmptyPolicy',
        PolicyError.duplicateCipherSuite: 'DuplicateCipherSuite',
        PolicyError.invalidRecordLimit: 'InvalidRecordLimit',
        PolicyError.recordLimitExceeded: 'RecordLimitExceeded',
        PolicyError.disallowedCipherSuite: 'DisallowedCipherSuite',
      };
      policyCauses.forEach((cause, name) {
        expect(
          CipherSuiteSelection(
            PolicyRejectedServerSelection(cause),
          ).debugName,
          'CipherSuiteSelection(PolicyRejectedServerSelection($name))',
        );
      });
    });

    test('errors compare by value', () {
      expect(const ClientOfferMismatch(), const ClientOfferMismatch());
      expect(
        const ClientOfferMismatch().hashCode,
        const ClientOfferMismatch().hashCode,
      );
      expect(
        const ClientOfferMismatch() == const LegacySessionIdEchoMismatch(),
        isFalse,
      );
      expect(const ClientOfferMismatch() == 'nope', isFalse);
      expect(
        const LegacySessionIdEchoMismatch(),
        const LegacySessionIdEchoMismatch(),
      );
      expect(
        const CipherSuiteSelection(UnofferedServerSelection()),
        const CipherSuiteSelection(UnofferedServerSelection()),
      );
      expect(
        const CipherSuiteSelection(UnofferedServerSelection()).hashCode,
        const CipherSuiteSelection(UnofferedServerSelection()).hashCode,
      );
      expect(
        const CipherSuiteSelection(UnofferedServerSelection()) ==
            const CipherSuiteSelection(EmptyOffer()),
        isFalse,
      );
      expect(
        const CipherSuiteSelection(
              PolicyRejectedServerSelection(
                PolicyError.disallowedCipherSuite,
              ),
            ) ==
            const CipherSuiteSelection(
              PolicyRejectedServerSelection(
                PolicyError.unknownCipherSuite,
              ),
            ),
        isFalse,
      );
      expect(
        const CipherSuiteSelection(UnofferedServerSelection()) ==
            const ClientOfferMismatch(),
        isFalse,
      );
    });

    test('cause accessor retains the dependency failure', () {
      const error = CipherSuiteSelection(UnofferedServerSelection());
      expect(identical(error.cause, const UnofferedServerSelection()), isTrue);
    });

    test('check order is offer then echo then selection', () {
      // Detached offer beats a wrong echo.
      final client = decodeClientHello(
        _clientBody(_sessionId, [0x1302, 0x1301]),
        _clientLimits(),
      );
      final server = decodeTls13ServerHello(
        _serverBody(
          'other-session'.codeUnits,
          0x1301,
          List<int>.filled(32, 0x22),
        ),
        _serverLimits(),
      );
      final detached = ClientCipherSuiteOffer(
        [0x1301],
        _policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );
      try {
        bindServerHelloSelection(client, detached, server);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const ClientOfferMismatch());
      }

      // Wrong echo beats an unoffered selection.
      final client2 = decodeClientHello(
        _clientBody(_sessionId, [0x1301]),
        _clientLimits(),
      );
      final server2 = decodeTls13ServerHello(
        _serverBody(
          'other-session'.codeUnits,
          0x1303,
          List<int>.filled(32, 0x22),
        ),
        _serverLimits(),
      );
      final offer2 = ClientCipherSuiteOffer(
        [0x1301],
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );
      try {
        bindServerHelloSelection(client2, offer2, server2);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const LegacySessionIdEchoMismatch());
      }
    });

    test('session comparison is exact length and bytes', () {
      ClientHelloMessage clientFor(List<int> sid) => decodeClientHello(
            _clientBody(sid, [0x1301]),
            _clientLimits(),
          );
      Tls13ServerHello serverFor(List<int> sid) => decodeTls13ServerHello(
            _serverBody(sid, 0x1301, List<int>.filled(32, 0x22)),
            _serverLimits(),
          );
      ClientCipherSuiteOffer offer() => ClientCipherSuiteOffer(
            [0x1301],
            _policy([CipherSuite.tlsAes128GcmSha256]),
          );

      // Prefix is not equality.
      try {
        bindServerHelloSelection(
          clientFor(_sessionId),
          offer(),
          serverFor(_sessionId.sublist(0, 6)),
        );
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const LegacySessionIdEchoMismatch());
      }
      // Longer is not equality either.
      try {
        bindServerHelloSelection(
          clientFor(_sessionId),
          offer(),
          serverFor([..._sessionId, 0x21]),
        );
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const LegacySessionIdEchoMismatch());
      }
      // Empty matches empty.
      final bound = bindServerHelloSelection(
        clientFor([]),
        offer(),
        serverFor([]),
      );
      expect(bound.kind, Tls13ServerHelloKind.serverHello);
    });

    test('superset offers mismatch and unknown values pass through', () {
      // Same head, extra tail: length differs.
      final client = decodeClientHello(
        _clientBody(_sessionId, [0x1301]),
        _clientLimits(),
      );
      final server = decodeTls13ServerHello(
        _serverBody(_sessionId, 0x1301, List<int>.filled(32, 0x22)),
        _serverLimits(),
      );
      final superset = ClientCipherSuiteOffer(
        [0x1301, 0x1302],
        _policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );
      try {
        bindServerHelloSelection(client, superset, server);
        fail('expected an error');
      } on ServerHelloSelectionError catch (error) {
        expect(error, const ClientOfferMismatch());
      }

      // GREASE-shaped values retained identically compare equal.
      final greaseClient = decodeClientHello(
        _clientBody(_sessionId, [0x1301, 0x0a0a]),
        _clientLimits(),
      );
      final greaseOffer = ClientCipherSuiteOffer(
        [0x1301, 0x0a0a],
        _policy([CipherSuite.tlsAes128GcmSha256]),
      );
      final bound = bindServerHelloSelection(greaseClient, greaseOffer, server);
      expect(bound.cipherSuite.recordLimit, BigInt.from(1000));
    });
  });
}
