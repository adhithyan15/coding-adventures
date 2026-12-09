/// Behavioral mirrors of the Rust
/// `tls13_server_hello_version_selection` test suite: each
/// `test` below matches one `#[test]` in
/// `tests/tls13_server_hello_version_selection.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

final List<int> _sessionId = 'version-session'.codeUnits;
const List<int> _suites = [0x1301];
const List<int> _clientTls13Tls12 = [4, 0x03, 0x04, 0x03, 0x03];
const List<int> _clientTls14Tls13 = [4, 0x03, 0x05, 0x03, 0x04];
const List<int> _serverTls13 = [0x03, 0x04];

CipherSuitePolicy _cipherPolicy() => CipherSuitePolicy([
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1000),
      ),
    ]);

void _appendExtensions(
  List<int> body,
  List<(int, List<int>)> extensions,
) {
  var payloadLength = 0;
  for (final (_, data) in extensions) {
    payloadLength += 4 + data.length;
  }
  body.addAll([(payloadLength >> 8) & 0xff, payloadLength & 0xff]);
  for (final (type, data) in extensions) {
    body.addAll([(type >> 8) & 0xff, type & 0xff]);
    body.addAll([(data.length >> 8) & 0xff, data.length & 0xff]);
    body.addAll(data);
  }
}

Uint8List _clientBody(List<(int, List<int>)> extensions) {
  final body = <int>[
    0x03,
    0x03,
    ...List<int>.filled(32, 0x11),
    _sessionId.length,
    ..._sessionId,
    0,
    2,
    (_suites[0] >> 8) & 0xff,
    _suites[0] & 0xff,
    1,
    0,
  ];
  _appendExtensions(body, extensions);
  return Uint8List.fromList(body);
}

Uint8List _serverBody(List<int> random, List<(int, List<int>)> extensions) {
  final body = <int>[
    0x03,
    0x03,
    ...random,
    _sessionId.length,
    ..._sessionId,
    (_suites[0] >> 8) & 0xff,
    _suites[0] & 0xff,
    0,
  ];
  _appendExtensions(body, extensions);
  return Uint8List.fromList(body);
}

ClientHelloLimits _clientLimits() => ClientHelloLimits(
      8,
      ExtensionBlockLimits(128, 8),
    );

Tls13ServerHelloLimits _serverLimits() => Tls13ServerHelloLimits(256, 128, 8);

BoundServerHelloSelection _priorSelection(
  Uint8List clientBytes,
  List<int> suites,
  Uint8List serverBytes,
) {
  final client = decodeClientHello(clientBytes, _clientLimits());
  final server = decodeTls13ServerHello(serverBytes, _serverLimits());
  final offer = ClientCipherSuiteOffer(suites, _cipherPolicy());
  return bindServerHelloSelection(client, offer, server);
}

ExtensionContextPolicy _standardPolicy() =>
    ExtensionContextPolicy(standardTls13ExtensionRules);

void main() {
  group('mirrors', () {
    test('binds an ordinary exact tls13 selection and retains prior evidence',
        () {
      final clientBytes = _clientBody([(43, _clientTls13Tls12)]);
      final serverBytes =
          _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]);
      final selection = _priorSelection(clientBytes, _suites, serverBytes);
      final clientPointer = selection.clientHello.body;
      final serverPointer = selection.serverHello.encoded;
      final versions = [0x0304, 0x0303];
      final offer = ClientVersionOffer(versions);
      final policy = _standardPolicy();

      final bound = bindServerHelloVersionSelection(selection, offer, policy);

      expect(bound.kind, Tls13ServerHelloKind.serverHello);
      expect(bound.version.wireId, 0x0304);
      expect(bound.versionOffer, offer);
      expect(bound.extensionPolicy, policy);
      expect(
        identical(bound.selection.clientHello.body, clientPointer),
        isTrue,
      );
      expect(
        identical(bound.selection.serverHello.encoded, serverPointer),
        isTrue,
      );
    });

    test(
        'binds retry context and its unsolicited cookie without advancing state',
        () {
      final clientBytes = _clientBody([(43, _clientTls13Tls12)]);
      final serverBytes = _serverBody(
        tls13HelloRetryRequestRandom,
        [(43, _serverTls13), (44, 'retry-cookie'.codeUnits)],
      );
      final selection = _priorSelection(clientBytes, _suites, serverBytes);
      final versions = [0x0304, 0x0303];

      final bound = bindServerHelloVersionSelection(
        selection,
        ClientVersionOffer(versions),
        _standardPolicy(),
      );

      expect(bound.kind, Tls13ServerHelloKind.helloRetryRequest);
      expect(bound.version.wireId, 0x0304);
    });

    test('rejects every detached client version offer difference', () {
      final clientBytes = _clientBody([(43, _clientTls13Tls12)]);
      final serverBytes =
          _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]);
      final detached = [
        [0x0304],
        [0x0303, 0x0304],
        [0x0304, 0x0302],
      ];

      for (final versions in detached) {
        final selection = _priorSelection(clientBytes, _suites, serverBytes);
        final offer = ClientVersionOffer(versions);
        try {
          bindServerHelloVersionSelection(selection, offer, _standardPolicy());
          fail('expected an error for $versions');
        } on ServerHelloVersionSelectionError catch (error) {
          expect(error, const ClientVersionOfferMismatch());
        }
      }
    });

    test('requires supported versions in both exact messages', () {
      final noVersionsClient = _clientBody([(51, []), (10, [])]);
      final noVersionsServer = _serverBody(List<int>.filled(32, 0x22), [
        (51, [0, 0])
      ]);
      final versions = [0x0304];
      try {
        bindServerHelloVersionSelection(
          _priorSelection(noVersionsClient, _suites, noVersionsServer),
          ClientVersionOffer(versions),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const MissingClientSupportedVersions());
      }

      final clientBytes = _clientBody([
        (43, [2, 0x03, 0x04]),
        (51, [])
      ]);
      try {
        bindServerHelloVersionSelection(
          _priorSelection(clientBytes, _suites, noVersionsServer),
          ClientVersionOffer(versions),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const MissingServerSupportedVersions());
      }
    });

    test('applies the actual ordinary or retry extension context', () {
      final clientBytes = _clientBody([
        (43, _clientTls13Tls12),
        (44, 'offered-cookie'.codeUnits),
      ]);
      final serverBytes = _serverBody(
        List<int>.filled(32, 0x22),
        [(43, _serverTls13), (44, 'ordinary-cookie'.codeUnits)],
      );
      final versions = [0x0304, 0x0303];

      try {
        bindServerHelloVersionSelection(
          _priorSelection(clientBytes, _suites, serverBytes),
          ClientVersionOffer(versions),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(
          error,
          const ExtensionPolicy(
            ExtensionContextPolicyError.forbiddenContext,
          ),
        );
      }
    });

    test(
        'rejects a server response extension absent from the exact clienthello',
        () {
      final clientBytes = _clientBody([(43, _clientTls13Tls12)]);
      final serverBytes = _serverBody(
        List<int>.filled(32, 0x22),
        [
          (43, _serverTls13),
          (51, [0, 0])
        ],
      );
      final versions = [0x0304, 0x0303];

      try {
        bindServerHelloVersionSelection(
          _priorSelection(clientBytes, _suites, serverBytes),
          ClientVersionOffer(versions),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(
          error,
          const ExtensionPolicy(
            ExtensionContextPolicyError.unsolicitedExtension,
          ),
        );
      }
    });

    test('preserves server version selection failure categories', () {
      final cases = [
        (
          _clientTls13Tls12,
          [0x03, 0x05],
          [0x0304, 0x0303],
          VersionError.unofferedServerSelection,
        ),
        (
          _clientTls13Tls12,
          [0x03, 0x03],
          [0x0304, 0x0303],
          VersionError.serverSelectedPriorVersion,
        ),
        (
          _clientTls14Tls13,
          [0x03, 0x05],
          [0x0305, 0x0304],
          VersionError.unsupportedServerSelection,
        ),
        (
          _clientTls13Tls12,
          [0x03, 0x04, 0x00],
          [0x0304, 0x0303],
          VersionError.malformedServerSelection,
        ),
      ];

      for (final (clientData, serverData, versions, expected) in cases) {
        final clientBytes = _clientBody([(43, clientData)]);
        final serverBytes = _serverBody(
          List<int>.filled(32, 0x22),
          [(43, serverData)],
        );
        try {
          bindServerHelloVersionSelection(
            _priorSelection(clientBytes, _suites, serverBytes),
            ClientVersionOffer(versions),
            _standardPolicy(),
          );
          fail('expected an error for $serverData');
        } on ServerHelloVersionSelectionError catch (error) {
          expect(error, VersionSelection(expected));
        }
      }
    });

    test('diagnostics are stable redacted and preserve nested sources', () {
      final errors = <ServerHelloVersionSelectionError, String>{
        const ExtensionPolicy(
          ExtensionContextPolicyError.forbiddenContext,
        ): 'TLS extension context policy rejected ServerHello evidence',
        const MissingClientSupportedVersions():
            'the exact ClientHello is missing supported_versions',
        const MissingServerSupportedVersions():
            'the exact server message is missing supported_versions',
        const ClientVersionOfferMismatch():
            'version offer does not match the exact ClientHello',
        const VersionSelection(VersionError.unofferedServerSelection):
            'server supported_versions selection was not authorized',
      };
      errors.forEach((error, expected) {
        expect('$error', expected);
        for (final disclosed in [
          'version-session',
          '0x0304',
          '772',
          'retry-cookie',
        ]) {
          expect(error.debugName.contains(disclosed), isFalse);
        }
      });
      final policyCause = (errors.keys.first as ExtensionPolicy).cause;
      expect(
        '$policyCause',
        'TLS extension is forbidden in this message context',
      );
      final versionCause = (errors.keys.last as VersionSelection).cause;
      expect('$versionCause', 'server selected an unoffered TLS version');

      final clientBytes = _clientBody([(43, _clientTls13Tls12)]);
      final serverBytes =
          _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]);
      final versions = [0x0304, 0x0303];
      final debug = '${bindServerHelloVersionSelection(
        _priorSelection(clientBytes, _suites, serverBytes),
        ClientVersionOffer(versions),
        _standardPolicy(),
      )}';
      expect(debug.contains('[RETAINED]'), isTrue);
      expect(debug.contains('[POLICY-BOUND]'), isTrue);
      for (final disclosed in ['version-session', '0x0304', '772']) {
        expect(debug.contains(disclosed), isFalse);
      }
    });
  });
}
