/// Edge tests for
/// `coding_adventures_tls13_server_hello_retry_selection`:
/// exact renderings, equality, retention, check order, and
/// the dead version comparison.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

final List<int> _sessionId = 'retry-session'.codeUnits;
final List<int> _clientRandom = List<int>.filled(32, 0x11);
final List<int> _ordinaryServerRandom = List<int>.filled(32, 0x22);
const int _tls13 = 0x0304;

CipherSuitePolicy _cipherPolicy() => CipherSuitePolicy([
      for (final suite in CipherSuite.values)
        CipherSuitePolicyEntry(suite, BigInt.from(1000)),
    ]);

List<int> _versionExtensionData(List<int> versions) => [
      versions.length * 2,
      for (final version in versions) ...[
        (version >> 8) & 0xff,
        version & 0xff
      ],
    ];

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

Uint8List _clientBody(
  List<int> random,
  List<int> sessionId,
  List<int> suites,
  List<int> versions,
) {
  final body = <int>[
    0x03,
    0x03,
    ...random,
    sessionId.length,
    ...sessionId,
    ((suites.length * 2) >> 8) & 0xff,
    (suites.length * 2) & 0xff,
    for (final suite in suites) ...[(suite >> 8) & 0xff, suite & 0xff],
    1,
    0,
  ];
  _appendExtensions(body, [(43, _versionExtensionData(versions))]);
  return Uint8List.fromList(body);
}

Uint8List _serverBody(
  List<int> random,
  List<int> sessionId,
  int selectedSuite,
) {
  final body = <int>[
    0x03,
    0x03,
    ...random,
    sessionId.length,
    ...sessionId,
    (selectedSuite >> 8) & 0xff,
    selectedSuite & 0xff,
    0,
  ];
  _appendExtensions(body, [
    (43, [(_tls13 >> 8) & 0xff, _tls13 & 0xff])
  ]);
  return Uint8List.fromList(body);
}

BoundServerHelloVersionSelection _proof(
  Uint8List clientBytes,
  List<int> suites,
  Uint8List serverBytes,
  List<int> versions,
) {
  final client = decodeClientHello(
    clientBytes,
    ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
  );
  final server = decodeTls13ServerHello(
    serverBytes,
    Tls13ServerHelloLimits(256, 128, 8),
  );
  final selection = bindServerHelloSelection(
    client,
    ClientCipherSuiteOffer(suites, _cipherPolicy()),
    server,
  );
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer(versions),
    ExtensionContextPolicy(standardTls13ExtensionRules),
  );
}

void main() {
  group('edges', () {
    test('bindings render exactly', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);
      final bound = bindServerHelloRetrySelection(
        _proof(client, suites, retryServer, versions),
        _proof(client, suites, finalServer, versions),
      );
      expect(
        '$bound',
        'BoundServerHelloRetrySelection { retry: "[RETAINED]", '
            'server_hello: "[RETAINED]", continuity: "[POLICY-BOUND]" }',
      );
    });

    test('key share extension type pins the registry value', () {
      expect(keyShareExtensionType, 51);
    });

    test('debug names cover every kind and cause', () {
      const names = <ServerHelloRetrySelectionError, String>{
        ServerHelloRetrySelectionError.expectedHelloRetryRequest:
            'ExpectedHelloRetryRequest',
        ServerHelloRetrySelectionError.expectedServerHello:
            'ExpectedServerHello',
        ServerHelloRetrySelectionError.clientRandomChanged:
            'ClientRandomChanged',
        ServerHelloRetrySelectionError.legacySessionIdChanged:
            'LegacySessionIdChanged',
        ServerHelloRetrySelectionError.cipherSuiteOfferChanged:
            'CipherSuiteOfferChanged',
        ServerHelloRetrySelectionError.versionOfferChanged:
            'VersionOfferChanged',
        ServerHelloRetrySelectionError.extensionPolicyChanged:
            'ExtensionPolicyChanged',
        ServerHelloRetrySelectionError.cipherSuiteSelectionChanged:
            'CipherSuiteSelectionChanged',
        ServerHelloRetrySelectionError.versionSelectionChanged:
            'VersionSelectionChanged',
      };
      names.forEach((error, name) {
        expect(error.debugName, name);
      });
      expect(
        const MissingInitialSupportedGroups().debugName,
        'MissingInitialSupportedGroups',
      );
      expect(
        const MissingInitialClientKeyShare().debugName,
        'MissingInitialClientKeyShare',
      );
      expect(
        const MissingRetryKeyShare().debugName,
        'MissingRetryKeyShare',
      );
      expect(
        const MissingRetriedClientKeyShare().debugName,
        'MissingRetriedClientKeyShare',
      );
      expect(
        const MissingFinalServerKeyShare().debugName,
        'MissingFinalServerKeyShare',
      );
      final listCauses = <NamedGroupListError, String>{
        InvalidLimit(): 'InvalidLimit',
        MissingListLength(): 'MissingListLength',
        EmptyList(): 'EmptyList',
        OddListLength(): 'OddListLength',
        ListLengthMismatch(): 'ListLengthMismatch',
        TooManyGroups(): 'TooManyGroups',
      };
      listCauses.forEach((cause, name) {
        expect(
          InitialSupportedGroups(cause).debugName,
          'InitialSupportedGroups($name)',
        );
      });
      for (final cause in [
        const TruncatedClientVectorLength(),
        const ClientVectorLengthMismatch(),
        const EmptyClientShareList(),
        const TooManyClientShares(),
        const TruncatedEntryHeader(),
        const KeyExchangeLengthMismatch(),
        const DuplicateNamedGroupShare(),
        const NamedGroupPolicyFailure(UnknownNamedGroup()),
        const EncodedLengthOverflow(),
        const OutputTooSmall(),
        const ServerGroupNotOffered(),
      ]) {
        expect(
          InitialClientKeyShare(cause).debugName,
          'InitialClientKeyShare(${cause.debugName})',
        );
        expect(
          RetriedClientKeyShare(cause).debugName,
          'RetriedClientKeyShare(${cause.debugName})',
        );
      }
      for (final cause in [
        const InvalidSelectedGroupLength(),
        const SelectedGroupPolicyFailure(UnknownNamedGroup()),
        const SelectedGroupNotSupported(),
        const SelectedGroupAlreadyOffered(),
        const RetriedShareCount(),
        const RetriedGroupMismatch(),
        const FinalServerShare(ServerGroupNotOffered()),
      ]) {
        expect(
          RetryTransition(cause).debugName,
          'RetryTransition(${cause.debugName})',
        );
        expect(
          FinalServerShareMessage(cause).debugName,
          'FinalServerShare(${cause.debugName})',
        );
      }
    });

    test('message errors compare by value', () {
      expect(
        const MissingInitialSupportedGroups(),
        const MissingInitialSupportedGroups(),
      );
      expect(
        const MissingInitialSupportedGroups().hashCode,
        const MissingInitialSupportedGroups().hashCode,
      );
      expect(
        const MissingInitialSupportedGroups() == const MissingRetryKeyShare(),
        isFalse,
      );
      expect(const MissingInitialSupportedGroups() == 'nope', isFalse);
      expect(
        const InitialSupportedGroups(OddListLength()),
        const InitialSupportedGroups(OddListLength()),
      );
      expect(
        const InitialSupportedGroups(OddListLength()) ==
            const InitialSupportedGroups(EmptyList()),
        isFalse,
      );
      expect(
        const InitialClientKeyShare(TruncatedEntryHeader()),
        const InitialClientKeyShare(TruncatedEntryHeader()),
      );
      expect(
        const InitialClientKeyShare(TruncatedEntryHeader()) ==
            const RetriedClientKeyShare(TruncatedEntryHeader()),
        isFalse,
      );
      expect(
        const RetryTransition(RetriedShareCount()),
        const RetryTransition(RetriedShareCount()),
      );
      expect(
        const FinalServerShareMessage(RetriedShareCount()).hashCode,
        const FinalServerShareMessage(RetriedShareCount()).hashCode,
      );
      expect(
        const RetryTransition(RetriedShareCount()) ==
            const FinalServerShareMessage(RetriedShareCount()),
        isFalse,
      );
    });

    test('retried count failures wrap as retry transitions', () {
      final suites = [0x1301];
      final versions = [_tls13];
      List<int> groupsData(List<int> groups) => [
            ((groups.length * 2) >> 8) & 0xff,
            (groups.length * 2) & 0xff,
            for (final group in groups) ...[(group >> 8) & 0xff, group & 0xff],
          ];
      List<int> sharesData(List<(int, List<int>)> entries) {
        var payloadLength = 0;
        for (final (_, key) in entries) {
          payloadLength += 4 + key.length;
        }
        return [
          (payloadLength >> 8) & 0xff,
          payloadLength & 0xff,
          for (final (group, key) in entries) ...[
            (group >> 8) & 0xff,
            group & 0xff,
            (key.length >> 8) & 0xff,
            key.length & 0xff,
            ...key,
          ],
        ];
      }

      Uint8List clientWith(List<(int, List<int>)> exts) {
        final body = <int>[
          0x03,
          0x03,
          ..._clientRandom,
          _sessionId.length,
          ..._sessionId,
          0,
          2,
          0x13,
          0x01,
          1,
          0,
        ];
        _appendExtensions(body, [
          (43, [2, 0x03, 0x04]),
          ...exts
        ]);
        return Uint8List.fromList(body);
      }

      Uint8List serverWith(List<int> random, List<(int, List<int>)> exts) {
        final body = <int>[
          0x03,
          0x03,
          ...random,
          _sessionId.length,
          ..._sessionId,
          0x13,
          0x01,
          0,
        ];
        _appendExtensions(body, [
          (43, [0x03, 0x04]),
          ...exts
        ]);
        return Uint8List.fromList(body);
      }

      final xKey = List<int>.filled(32, 0x42);
      final pKey = List<int>.filled(65, 0x31);
      BoundServerHelloRetrySelection selectionWith(
        List<(int, List<int>)> retriedExts,
      ) {
        final retry = _proof(
          clientWith([
            (10, groupsData([0x001d, 0x0017])),
            (51, sharesData([])),
          ]),
          suites,
          serverWith(tls13HelloRetryRequestRandom, [
            (51, [0x00, 0x1d])
          ]),
          versions,
        );
        final finalProof = _proof(
          clientWith(retriedExts),
          suites,
          serverWith(_ordinaryServerRandom, [
            (51, [0x00, 0x1d, 0, 0x20, ...xKey])
          ]),
          versions,
        );
        return bindServerHelloRetrySelection(retry, finalProof);
      }

      // Two retried shares: the count check wraps.
      try {
        bindRetryKeyShareMessages(
          selectionWith([
            (51, sharesData([(0x001d, xKey), (0x0017, pKey)])),
          ]),
          NamedGroupPolicy([NamedGroup.x25519, NamedGroup.secp256r1]),
          NamedGroupListLimits(2),
          KeyShareLimits(2),
        );
        fail('expected an error');
      } on RetryKeyShareMessageError catch (error) {
        expect(error, const RetryTransition(RetriedShareCount()));
      }
      // One wrong-group share: the group check wraps.
      try {
        bindRetryKeyShareMessages(
          selectionWith([
            (51, sharesData([(0x0017, pKey)])),
          ]),
          NamedGroupPolicy([NamedGroup.x25519, NamedGroup.secp256r1]),
          NamedGroupListLimits(2),
          KeyShareLimits(2),
        );
        fail('expected an error');
      } on RetryKeyShareMessageError catch (error) {
        expect(error, const RetryTransition(RetriedGroupMismatch()));
      }
    });

    test('cause accessors retain the dependency failures', () {
      const list = InitialSupportedGroups(OddListLength());
      expect(identical(list.cause, const OddListLength()), isTrue);
      const initial = InitialClientKeyShare(TruncatedEntryHeader());
      expect(
        identical(initial.cause, const TruncatedEntryHeader()),
        isTrue,
      );
      const retried = RetriedClientKeyShare(OutputTooSmall());
      expect(identical(retried.cause, const OutputTooSmall()), isTrue);
      const transition = RetryTransition(RetriedShareCount());
      expect(
        identical(transition.cause, const RetriedShareCount()),
        isTrue,
      );
      const finalShare = FinalServerShareMessage(RetriedShareCount());
      expect(
        identical(finalShare.cause, const RetriedShareCount()),
        isTrue,
      );
    });

    test('both selections always carry exactly tls13', () {
      // Proof for the removed version-descriptor comparison:
      // the lane-163 constructor only succeeds on TLS 1.3, so
      // both descriptors are 0x0304 on every path.
      final suites = [0x1301];
      final versions = [_tls13, 0x0303];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);
      final bound = bindServerHelloRetrySelection(
        _proof(client, suites, retryServer, versions),
        _proof(client, suites, finalServer, versions),
      );
      expect(bound.retry.version.wireId, 0x0304);
      expect(bound.serverHello.version.wireId, 0x0304);
      expect(
        ServerHelloRetrySelectionError.versionSelectionChanged.debugName,
        'VersionSelectionChanged',
      );
    });

    test('kind order pins first failure wins', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final ordinaryServer = _serverBody(
        _ordinaryServerRandom,
        _sessionId,
        0x1301,
      );
      // Ordinary first beats every later check.
      try {
        bindServerHelloRetrySelection(
          _proof(client, suites, ordinaryServer, versions),
          _proof(client, suites, ordinaryServer, versions),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.expectedHelloRetryRequest);
      }
      // Retry second beats content checks.
      final otherClient = _clientBody(
        List<int>.filled(32, 0x99),
        _sessionId,
        suites,
        versions,
      );
      try {
        bindServerHelloRetrySelection(
          _proof(client, suites, retryServer, versions),
          _proof(otherClient, suites, retryServer, versions),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.expectedServerHello);
      }
    });

    test('content order pins random before session', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      // Both random and session differ, and the final server
      // echoes the changed session so its proof builds: random
      // still wins the continuity order.
      final bothChanged = _clientBody(
        List<int>.filled(32, 0x99),
        'other'.codeUnits,
        suites,
        versions,
      );
      final echoServer = _serverBody(
        _ordinaryServerRandom,
        'other'.codeUnits,
        0x1301,
      );
      try {
        bindServerHelloRetrySelection(
          _proof(client, suites, retryServer, versions),
          _proof(bothChanged, suites, echoServer, versions),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.clientRandomChanged);
      }
    });
  });
}
