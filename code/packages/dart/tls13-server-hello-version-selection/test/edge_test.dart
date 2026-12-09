/// Edge tests for
/// `coding_adventures_tls13_server_hello_version_selection`:
/// exact renderings, full cause re-spellings, equality,
/// check order, and match edges.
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
  group('edges', () {
    test('binding renders exactly', () {
      final bound = bindServerHelloVersionSelection(
        _priorSelection(
          _clientBody([(43, _clientTls13Tls12)]),
          _suites,
          _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
        ),
        ClientVersionOffer([0x0304, 0x0303]),
        _standardPolicy(),
      );
      expect(
        '$bound',
        'BoundServerHelloVersionSelection { selection: "[RETAINED]", '
            'kind: ServerHello, version_offer: "[POLICY-BOUND]", '
            'extension_policy: "[POLICY-BOUND]", version: "[POLICY-BOUND]" }',
      );
    });

    test('debug names re-spell every dependency cause', () {
      expect(
        const MissingClientSupportedVersions().debugName,
        'MissingClientSupportedVersions',
      );
      expect(
        const MissingServerSupportedVersions().debugName,
        'MissingServerSupportedVersions',
      );
      expect(
        const ClientVersionOfferMismatch().debugName,
        'ClientVersionOfferMismatch',
      );
      const policyCauses = [
        ExtensionContextPolicyError.tooManyRules,
        ExtensionContextPolicyError.emptyRuleContexts,
        ExtensionContextPolicyError.duplicateRule,
        ExtensionContextPolicyError.unrecognizedExtension,
        ExtensionContextPolicyError.forbiddenContext,
        ExtensionContextPolicyError.unsolicitedExtension,
        ExtensionContextPolicyError.preSharedKeyNotLast,
      ];
      for (final cause in policyCauses) {
        expect(
          ExtensionPolicy(cause).debugName,
          'ExtensionPolicy(${cause.debugName})',
        );
      }
      for (final cause in VersionError.values) {
        expect(
          VersionSelection(cause).debugName,
          'VersionSelection(${cause.debugName})',
        );
      }
    });

    test('errors compare by value', () {
      expect(
        const MissingClientSupportedVersions(),
        const MissingClientSupportedVersions(),
      );
      expect(
        const MissingClientSupportedVersions().hashCode,
        const MissingClientSupportedVersions().hashCode,
      );
      expect(
        const MissingClientSupportedVersions() ==
            const MissingServerSupportedVersions(),
        isFalse,
      );
      expect(const MissingClientSupportedVersions() == 'nope', isFalse);
      expect(
        const ExtensionPolicy(
              ExtensionContextPolicyError.forbiddenContext,
            ) ==
            const ExtensionPolicy(
              ExtensionContextPolicyError.forbiddenContext,
            ),
        isTrue,
      );
      expect(
        const ExtensionPolicy(
          ExtensionContextPolicyError.forbiddenContext,
        ).hashCode,
        const ExtensionPolicy(
          ExtensionContextPolicyError.forbiddenContext,
        ).hashCode,
      );
      expect(
        const ExtensionPolicy(
              ExtensionContextPolicyError.forbiddenContext,
            ) ==
            const ExtensionPolicy(
              ExtensionContextPolicyError.unsolicitedExtension,
            ),
        isFalse,
      );
      expect(
        const VersionSelection(VersionError.malformedServerSelection),
        const VersionSelection(VersionError.malformedServerSelection),
      );
      expect(
        const VersionSelection(VersionError.malformedServerSelection) ==
            const ClientVersionOfferMismatch(),
        isFalse,
      );
    });

    test('cause accessors retain the dependency failures', () {
      const policy = ExtensionPolicy(
        ExtensionContextPolicyError.forbiddenContext,
      );
      expect(
        identical(
          policy.cause,
          ExtensionContextPolicyError.forbiddenContext,
        ),
        isTrue,
      );
      const selection = VersionSelection(VersionError.malformedServerSelection);
      expect(
        identical(selection.cause, VersionError.malformedServerSelection),
        isTrue,
      );
    });

    test('check order is policy then presence then match then select', () {
      // Policy beats a missing client extension: the server
      // cookie is forbidden in ServerHello.
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([(51, []), (10, [])]),
            _suites,
            _serverBody(
              List<int>.filled(32, 0x22),
              [
                (51, [0, 0]),
                (44, [0])
              ],
            ),
          ),
          ClientVersionOffer([0x0304]),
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

      // Missing server beats a detached offer.
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([
              (43, [2, 0x03, 0x04]),
              (51, [])
            ]),
            _suites,
            _serverBody(List<int>.filled(32, 0x22), [
              (51, [0, 0])
            ]),
          ),
          ClientVersionOffer([0x0303, 0x0304]),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const MissingServerSupportedVersions());
      }

      // Detached offer beats a malformed server selection
      // (the short data is padded into a decodable block).
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([
              (43, _clientTls13Tls12),
              (51, []),
            ]),
            _suites,
            _serverBody(
              List<int>.filled(32, 0x22),
              [
                (43, [0x03]),
                (51, [0, 0]),
              ],
            ),
          ),
          ClientVersionOffer([0x0304]),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const ClientVersionOfferMismatch());
      }
    });

    test('offer match compares length byte and every pair', () {
      // Same total length, wrong length byte.
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([
              (43, [4, 0x03, 0x04])
            ]),
            _suites,
            _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
          ),
          ClientVersionOffer([0x0304]),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const ClientVersionOfferMismatch());
      }

      // Last pair differs.
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([
              (43, [4, 0x03, 0x04, 0x03, 0x05])
            ]),
            _suites,
            _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
          ),
          ClientVersionOffer([0x0304, 0x0303]),
          _standardPolicy(),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(error, const ClientVersionOfferMismatch());
      }
    });

    test('data driven policies authorize minimal blocks', () {
      final narrow = ExtensionContextPolicy([
        ExtensionContextRule(
          43,
          ExtensionContextSet.of(ExtensionContext.clientHello).union(
            ExtensionContextSet.of(ExtensionContext.serverHello),
          ),
        ),
      ]);
      final bound = bindServerHelloVersionSelection(
        _priorSelection(
          _clientBody([(43, _clientTls13Tls12)]),
          _suites,
          _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
        ),
        ClientVersionOffer([0x0304, 0x0303]),
        narrow,
      );
      expect(bound.version.wireId, 0x0304);

      // A policy that recognizes nothing rejects everything.
      try {
        bindServerHelloVersionSelection(
          _priorSelection(
            _clientBody([(43, _clientTls13Tls12)]),
            _suites,
            _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
          ),
          ClientVersionOffer([0x0304, 0x0303]),
          ExtensionContextPolicy([]),
        );
        fail('expected an error');
      } on ServerHelloVersionSelectionError catch (error) {
        expect(
          error,
          const ExtensionPolicy(
            ExtensionContextPolicyError.unrecognizedExtension,
          ),
        );
      }
    });

    test('retained inputs are identical', () {
      final selection = _priorSelection(
        _clientBody([(43, _clientTls13Tls12)]),
        _suites,
        _serverBody(List<int>.filled(32, 0x22), [(43, _serverTls13)]),
      );
      final offer = ClientVersionOffer([0x0304, 0x0303]);
      final policy = _standardPolicy();
      final bound = bindServerHelloVersionSelection(selection, offer, policy);
      expect(identical(bound.selection, selection), isTrue);
      expect(identical(bound.versionOffer, offer), isTrue);
      expect(identical(bound.extensionPolicy, policy), isTrue);
      expect(bound.version.wireId, 0x0304);
    });
  });
}
