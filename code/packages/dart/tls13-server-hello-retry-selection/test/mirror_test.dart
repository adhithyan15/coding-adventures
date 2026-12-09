/// Behavioral mirrors of the Rust
/// `tls13_server_hello_retry_selection` test suite: each `test`
/// below matches one `#[test]` in
/// `tests/tls13_server_hello_retry_selection.rs`.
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
final List<int> _otherSessionId = 'other-session'.codeUnits;
final List<int> _clientRandom = List<int>.filled(32, 0x11);
final List<int> _otherClientRandom = List<int>.filled(32, 0x12);
final List<int> _ordinaryServerRandom = List<int>.filled(32, 0x22);
const int _tls13 = 0x0304;

CipherSuitePolicy _cipherPolicy(BigInt recordLimit) => CipherSuitePolicy([
      CipherSuitePolicyEntry(CipherSuite.tlsAes128GcmSha256, recordLimit),
      CipherSuitePolicyEntry(CipherSuite.tlsAes256GcmSha384, recordLimit),
      CipherSuitePolicyEntry(
          CipherSuite.tlsChacha20Poly1305Sha256, recordLimit),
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
) =>
    _clientBodyWithExtensions(random, sessionId, suites, versions, []);

Uint8List _clientBodyWithExtensions(
  List<int> random,
  List<int> sessionId,
  List<int> suites,
  List<int> versions,
  List<(int, List<int>)> extensions,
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
  _appendExtensions(
      body, [(43, _versionExtensionData(versions)), ...extensions]);
  return Uint8List.fromList(body);
}

Uint8List _serverBody(
  List<int> random,
  List<int> sessionId,
  int selectedSuite,
) =>
    _serverBodyWithExtensions(random, sessionId, selectedSuite, []);

Uint8List _serverBodyWithExtensions(
  List<int> random,
  List<int> sessionId,
  int selectedSuite,
  List<(int, List<int>)> extensions,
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
  _appendExtensions(
    body,
    [
      (43, [(_tls13 >> 8) & 0xff, _tls13 & 0xff]),
      ...extensions
    ],
  );
  return Uint8List.fromList(body);
}

List<int> _supportedGroupsData(List<int> groups) => [
      ((groups.length * 2) >> 8) & 0xff,
      (groups.length * 2) & 0xff,
      for (final group in groups) ...[(group >> 8) & 0xff, group & 0xff],
    ];

List<int> _clientKeyShareData(List<(int, List<int>)> entries) {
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

List<int> _serverKeyShareData(int group, List<int> key) => [
      (group >> 8) & 0xff,
      group & 0xff,
      (key.length >> 8) & 0xff,
      key.length & 0xff,
      ...key,
    ];

ClientHelloLimits _clientLimits() => ClientHelloLimits(
      8,
      ExtensionBlockLimits(128, 8),
    );

Tls13ServerHelloLimits _serverLimits() => Tls13ServerHelloLimits(256, 128, 8);

BoundServerHelloVersionSelection _versionSelectionWithPolicy(
  Uint8List clientBytes,
  List<int> suites,
  Uint8List serverBytes,
  List<int> versions,
  BigInt recordLimit,
  ExtensionContextPolicy extensionPolicy,
) {
  final client = decodeClientHello(clientBytes, _clientLimits());
  final server = decodeTls13ServerHello(serverBytes, _serverLimits());
  final cipherOffer =
      ClientCipherSuiteOffer(suites, _cipherPolicy(recordLimit));
  final selection = bindServerHelloSelection(client, cipherOffer, server);
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer(versions),
    extensionPolicy,
  );
}

BoundServerHelloVersionSelection _versionSelection(
  Uint8List clientBytes,
  List<int> suites,
  Uint8List serverBytes,
  List<int> versions,
  BigInt recordLimit,
) =>
    _versionSelectionWithPolicy(
      clientBytes,
      suites,
      serverBytes,
      versions,
      recordLimit,
      ExtensionContextPolicy(standardTls13ExtensionRules),
    );

BoundServerHelloRetrySelection _retrySelection(
  Uint8List firstClient,
  List<int> suites,
  Uint8List retryServer,
  List<int> versions,
  Uint8List secondClient,
  Uint8List finalServer,
) =>
    bindServerHelloRetrySelection(
      _versionSelection(
          firstClient, suites, retryServer, versions, BigInt.from(1000)),
      _versionSelection(
          secondClient, suites, finalServer, versions, BigInt.from(1000)),
    );

NamedGroupPolicy _namedGroupPolicy() => NamedGroupPolicy([
      NamedGroup.secp256r1,
      NamedGroup.x25519,
    ]);

RetryKeyShareMessageError _bindKeyShareMessageResult(
  List<(int, List<int>)> firstClientExtensions,
  List<(int, List<int>)> retryExtensions,
  List<(int, List<int>)> secondClientExtensions,
  List<(int, List<int>)> finalServerExtensions,
  bool bindFinal,
) {
  final suites = [0x1301];
  final versions = [_tls13];
  final firstClient = _clientBodyWithExtensions(
    _clientRandom,
    _sessionId,
    suites,
    versions,
    firstClientExtensions,
  );
  final retryServer = _serverBodyWithExtensions(
    tls13HelloRetryRequestRandom,
    _sessionId,
    0x1301,
    retryExtensions,
  );
  final secondClient = _clientBodyWithExtensions(
    _clientRandom,
    _sessionId,
    suites,
    versions,
    secondClientExtensions,
  );
  final finalServer = _serverBodyWithExtensions(
    _ordinaryServerRandom,
    _sessionId,
    0x1301,
    finalServerExtensions,
  );
  final selection = _retrySelection(
    firstClient,
    suites,
    retryServer,
    versions,
    secondClient,
    finalServer,
  );
  try {
    final messages = bindRetryKeyShareMessages(
      selection,
      _namedGroupPolicy(),
      NamedGroupListLimits(2),
      KeyShareLimits(2),
    );
    if (bindFinal) {
      bindFinalServerKeyShareMessage(messages);
    }
    fail('expected an error');
  } on RetryKeyShareMessageError catch (error) {
    return error;
  }
}

void main() {
  group('mirrors', () {
    test('binds retry to final selection and retains both exact proofs', () {
      final suites = [0x1301, 0x1302];
      final versions = [_tls13, 0x0303];
      final firstClient =
          _clientBody(_clientRandom, _sessionId, suites, versions);
      final secondClient =
          _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);
      final retry = _versionSelection(
        firstClient,
        suites,
        retryServer,
        versions,
        BigInt.from(1000),
      );
      final retryPointer = retry.selection.serverHello.encoded;
      final serverHello = _versionSelection(
        secondClient,
        suites,
        finalServer,
        versions,
        BigInt.from(1000),
      );
      final finalPointer = serverHello.selection.serverHello.encoded;

      final bound = bindServerHelloRetrySelection(retry, serverHello);

      expect(
        identical(
          bound.retry.selection.serverHello.encoded,
          retryPointer,
        ),
        isTrue,
      );
      expect(
        identical(
          bound.serverHello.selection.serverHello.encoded,
          finalPointer,
        ),
        isTrue,
      );
      expect(bound.retry.version.wireId, _tls13);
    });

    test('requires retry first and ordinary server hello second', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final ordinaryServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);

      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              client, suites, ordinaryServer, versions, BigInt.from(1000)),
          _versionSelection(
              client, suites, ordinaryServer, versions, BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.expectedHelloRetryRequest);
      }
      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              client, suites, retryServer, versions, BigInt.from(1000)),
          _versionSelection(
              client, suites, retryServer, versions, BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.expectedServerHello);
      }
    });

    test('rejects client random or legacy session id changes', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final firstClient =
          _clientBody(_clientRandom, _sessionId, suites, versions);
      final changedRandom =
          _clientBody(_otherClientRandom, _sessionId, suites, versions);
      final changedSession =
          _clientBody(_clientRandom, _otherSessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);
      final changedSessionServer = _serverBody(
        _ordinaryServerRandom,
        _otherSessionId,
        0x1301,
      );

      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              firstClient, suites, retryServer, versions, BigInt.from(1000)),
          _versionSelection(
              changedRandom, suites, finalServer, versions, BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.clientRandomChanged);
      }
      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              firstClient, suites, retryServer, versions, BigInt.from(1000)),
          _versionSelection(
            changedSession,
            suites,
            changedSessionServer,
            versions,
            BigInt.from(1000),
          ),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.legacySessionIdChanged);
      }
    });

    test('rejects cipher suite offer value order or policy changes', () {
      final firstSuites = [0x1301, 0x1302];
      final changedSuites = [0x1301, 0x1303];
      final versions = [_tls13];
      final firstClient =
          _clientBody(_clientRandom, _sessionId, firstSuites, versions);
      final changedClient =
          _clientBody(_clientRandom, _sessionId, changedSuites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);

      try {
        bindServerHelloRetrySelection(
          _versionSelection(firstClient, firstSuites, retryServer, versions,
              BigInt.from(1000)),
          _versionSelection(changedClient, changedSuites, finalServer, versions,
              BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.cipherSuiteOfferChanged);
      }
      try {
        bindServerHelloRetrySelection(
          _versionSelection(firstClient, firstSuites, retryServer, versions,
              BigInt.from(1000)),
          _versionSelection(firstClient, firstSuites, finalServer, versions,
              BigInt.from(2000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.cipherSuiteOfferChanged);
      }
    });

    test('rejects supported version offer changes', () {
      final suites = [0x1301];
      final firstVersions = [_tls13, 0x0303];
      final changedVersions = [_tls13, 0x0302];
      final firstClient =
          _clientBody(_clientRandom, _sessionId, suites, firstVersions);
      final changedClient =
          _clientBody(_clientRandom, _sessionId, suites, changedVersions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1301);

      try {
        bindServerHelloRetrySelection(
          _versionSelection(firstClient, suites, retryServer, firstVersions,
              BigInt.from(1000)),
          _versionSelection(changedClient, suites, finalServer, changedVersions,
              BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.versionOfferChanged);
      }
    });

    test('rejects extension context policy substitution', () {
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
      final reorderedRules = List<ExtensionContextRule>.of(
        standardTls13ExtensionRules,
      );
      final first = reorderedRules[0];
      reorderedRules[0] = reorderedRules[1];
      reorderedRules[1] = first;
      final reorderedPolicy = ExtensionContextPolicy(reorderedRules);

      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              client, suites, retryServer, versions, BigInt.from(1000)),
          _versionSelectionWithPolicy(
            client,
            suites,
            finalServer,
            versions,
            BigInt.from(1000),
            reorderedPolicy,
          ),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(error, ServerHelloRetrySelectionError.extensionPolicyChanged);
      }
    });

    test('rejects a changed policy authorized cipher suite selection', () {
      final suites = [0x1301, 0x1302];
      final versions = [_tls13];
      final client = _clientBody(_clientRandom, _sessionId, suites, versions);
      final retryServer = _serverBody(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
      );
      final finalServer =
          _serverBody(_ordinaryServerRandom, _sessionId, 0x1302);

      try {
        bindServerHelloRetrySelection(
          _versionSelection(
              client, suites, retryServer, versions, BigInt.from(1000)),
          _versionSelection(
              client, suites, finalServer, versions, BigInt.from(1000)),
        );
        fail('expected an error');
      } on ServerHelloRetrySelectionError catch (error) {
        expect(
          error,
          ServerHelloRetrySelectionError.cipherSuiteSelectionChanged,
        );
      }
    });

    test('binds retry and final key shares to the exact retained messages', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final secp256r1Key = List<int>.filled(65, 0x31);
      final retriedX25519Key = List<int>.filled(32, 0x42);
      final serverX25519Key = List<int>.filled(32, 0x53);
      final supportedGroups = _supportedGroupsData([0x0017, 0x001d]);
      final initialKeyShare = _clientKeyShareData([(0x0017, secp256r1Key)]);
      final retryKeyShare = [0x00, 0x1d];
      final retriedKeyShare = _clientKeyShareData([(0x001d, retriedX25519Key)]);
      final finalKeyShare = _serverKeyShareData(0x001d, serverX25519Key);
      final firstClient = _clientBodyWithExtensions(
        _clientRandom,
        _sessionId,
        suites,
        versions,
        [
          (10, supportedGroups),
          (keyShareExtensionType, initialKeyShare),
        ],
      );
      final retryServer = _serverBodyWithExtensions(
        tls13HelloRetryRequestRandom,
        _sessionId,
        0x1301,
        [(keyShareExtensionType, retryKeyShare)],
      );
      final secondClient = _clientBodyWithExtensions(
        _clientRandom,
        _sessionId,
        suites,
        versions,
        [(keyShareExtensionType, retriedKeyShare)],
      );
      final finalServer = _serverBodyWithExtensions(
        _ordinaryServerRandom,
        _sessionId,
        0x1301,
        [(keyShareExtensionType, finalKeyShare)],
      );
      final selection = _retrySelection(
        firstClient,
        suites,
        retryServer,
        versions,
        secondClient,
        finalServer,
      );
      final policy = _namedGroupPolicy();
      final messages = bindRetryKeyShareMessages(
        selection,
        policy,
        NamedGroupListLimits(2),
        KeyShareLimits(2),
      );

      final keyShareType = ExtensionType.fromWireValue(keyShareExtensionType);
      final supportedGroupsType = ExtensionType.fromWireValue(10);
      final retainedInitialExtensions =
          messages.selection.retry.selection.clientHello.extensions;
      final retainedRetryExtensions =
          messages.selection.retry.selection.serverHello.extensions;
      final retainedSecondExtensions =
          messages.selection.serverHello.selection.clientHello.extensions;
      expect(messages.namedGroupPolicy, policy);
      expect(
        identical(
          messages.transition.selection.supportedGroups.extensionData,
          retainedInitialExtensions.find(supportedGroupsType)!.data,
        ),
        isTrue,
      );
      expect(
        identical(
          messages.transition.selection.initialClientShares.extensionData,
          retainedInitialExtensions.find(keyShareType)!.data,
        ),
        isTrue,
      );
      expect(
        identical(
          messages.transition.selection.extensionData,
          retainedRetryExtensions.find(keyShareType)!.data,
        ),
        isTrue,
      );
      expect(
        identical(
          messages.transition.retriedClientShares.extensionData,
          retainedSecondExtensions.find(keyShareType)!.data,
        ),
        isTrue,
      );

      final finalMessages = bindFinalServerKeyShareMessage(messages);
      final retainedFinalData = finalMessages
          .messages.selection.serverHello.selection.serverHello.extensions
          .find(keyShareType)!
          .data;
      expect(identical(finalMessages.messages, messages), isTrue);
      // The key bytes alias the retained extension data tail.
      retainedFinalData[4] = 0x00;
      expect(
        finalMessages.serverShare.serverShare.keyExchange[0],
        0x00,
      );
      retainedFinalData[4] = 0x53;
      expect(
        finalMessages.serverShare.serverShare.keyExchange,
        serverX25519Key,
      );

      for (final debug in ['$messages', '$finalMessages']) {
        expect(debug.contains('[RETAINED]'), isTrue);
        for (final disclosed in ['0x001d', '29', '424242', '535353']) {
          expect(debug.contains(disclosed), isFalse);
        }
      }
    });

    test(
        'rejects missing key share message extensions before detached input exists',
        () {
      final secp256r1Key = List<int>.filled(65, 0x31);
      final retriedX25519Key = List<int>.filled(32, 0x42);
      final serverX25519Key = List<int>.filled(32, 0x53);
      final supportedGroups = _supportedGroupsData([0x0017, 0x001d]);
      final initialKeyShare = _clientKeyShareData([(0x0017, secp256r1Key)]);
      final retryKeyShare = [0x00, 0x1d];
      final retriedKeyShare = _clientKeyShareData([(0x001d, retriedX25519Key)]);
      final finalKeyShare = _serverKeyShareData(0x001d, serverX25519Key);

      expect(
        _bindKeyShareMessageResult(
          [(keyShareExtensionType, initialKeyShare)],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const MissingInitialSupportedGroups(),
      );
      expect(
        _bindKeyShareMessageResult(
          [(10, supportedGroups)],
          [],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const MissingInitialClientKeyShare(),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const MissingRetryKeyShare(),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [],
          [],
          false,
        ),
        const MissingRetriedClientKeyShare(),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, retriedKeyShare)],
          [],
          true,
        ),
        const MissingFinalServerKeyShare(),
      );
    });

    test('propagates redacted framing and transition failures', () {
      final secp256r1Key = List<int>.filled(65, 0x31);
      final retriedX25519Key = List<int>.filled(32, 0x42);
      final serverX25519Key = List<int>.filled(32, 0x53);
      final supportedGroups = _supportedGroupsData([0x0017, 0x001d]);
      final malformedGroups = [0x00, 0x03, 0x00, 0x17, 0x00];
      final initialKeyShare = _clientKeyShareData([(0x0017, secp256r1Key)]);
      final malformedInitial = [0x00, 0x01, 0x00];
      final retryKeyShare = [0x00, 0x1d];
      final alreadyOfferedRetry = [0x00, 0x17];
      final retriedKeyShare = _clientKeyShareData([(0x001d, retriedX25519Key)]);
      final malformedRetried = [0x00, 0x01, 0x00];
      final finalKeyShare = _serverKeyShareData(0x001d, serverX25519Key);
      final wrongFinalKeyShare = _serverKeyShareData(0x0017, secp256r1Key);

      expect(
        _bindKeyShareMessageResult(
          [
            (10, malformedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const InitialSupportedGroups(OddListLength()),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, malformedInitial),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const InitialClientKeyShare(TruncatedEntryHeader()),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, alreadyOfferedRetry)],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        isA<RetryTransition>(),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, malformedRetried)],
          [(keyShareExtensionType, finalKeyShare)],
          false,
        ),
        const RetriedClientKeyShare(TruncatedEntryHeader()),
      );
      expect(
        _bindKeyShareMessageResult(
          [
            (10, supportedGroups),
            (keyShareExtensionType, initialKeyShare),
          ],
          [(keyShareExtensionType, retryKeyShare)],
          [(keyShareExtensionType, retriedKeyShare)],
          [(keyShareExtensionType, wrongFinalKeyShare)],
          true,
        ),
        const FinalServerShareMessage(
          FinalServerShare(ServerGroupNotOffered()),
        ),
      );
    });

    test('diagnostics are stable and redact all compared evidence', () {
      final errors = <ServerHelloRetrySelectionError, String>{
        ServerHelloRetrySelectionError.expectedHelloRetryRequest:
            'the first retained server message is not HelloRetryRequest',
        ServerHelloRetrySelectionError.expectedServerHello:
            'the final retained server message is not ServerHello',
        ServerHelloRetrySelectionError.clientRandomChanged:
            'the retained ClientHello random changed after retry',
        ServerHelloRetrySelectionError.legacySessionIdChanged:
            'the retained ClientHello legacy session ID changed after retry',
        ServerHelloRetrySelectionError.cipherSuiteOfferChanged:
            'the retained cipher-suite offer changed after retry',
        ServerHelloRetrySelectionError.versionOfferChanged:
            'the retained version offer changed after retry',
        ServerHelloRetrySelectionError.extensionPolicyChanged:
            'the retained extension-context policy changed after retry',
        ServerHelloRetrySelectionError.cipherSuiteSelectionChanged:
            'the policy-authorized cipher suite changed after retry',
        ServerHelloRetrySelectionError.versionSelectionChanged:
            'the selected TLS version changed after retry',
      };
      errors.forEach((error, expected) {
        expect('$error', expected);
        for (final disclosed in [
          'retry-session',
          '0x1301',
          '4865',
          '0x0304',
          '772',
        ]) {
          expect(error.debugName.contains(disclosed), isFalse);
        }
      });

      final messageErrors = <RetryKeyShareMessageError, String>{
        const MissingInitialSupportedGroups():
            'the first ClientHello is missing supported_groups',
        const MissingInitialClientKeyShare():
            'the first ClientHello is missing key_share',
        const MissingRetryKeyShare(): 'HelloRetryRequest is missing key_share',
        const MissingRetriedClientKeyShare():
            'the second ClientHello is missing key_share',
        const MissingFinalServerKeyShare():
            'the final ServerHello is missing key_share',
        const InitialSupportedGroups(OddListLength()):
            'the first ClientHello supported_groups value is invalid',
        const InitialClientKeyShare(TruncatedEntryHeader()):
            'the first ClientHello key_share value is invalid',
        const RetriedClientKeyShare(TruncatedEntryHeader()):
            'the second ClientHello key_share value is invalid',
        const RetryTransition(SelectedGroupAlreadyOffered()):
            'the retained retry key-share transition is invalid',
        const FinalServerShareMessage(
          FinalServerShare(ServerGroupNotOffered()),
        ): 'the retained final ServerHello key_share value is invalid',
      };
      messageErrors.forEach((error, expected) {
        expect('$error', expected);
        for (final disclosed in [
          'retry-session',
          '0x001d',
          '29',
          '424242',
          '535353',
        ]) {
          expect(error.debugName.contains(disclosed), isFalse);
        }
      });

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
      final debug = '${bindServerHelloRetrySelection(
        _versionSelection(
            client, suites, retryServer, versions, BigInt.from(1000)),
        _versionSelection(
            client, suites, finalServer, versions, BigInt.from(1000)),
      )}';
      expect(debug.contains('[RETAINED]'), isTrue);
      expect(debug.contains('[POLICY-BOUND]'), isTrue);
      for (final disclosed in [
        'retry-session',
        '0x1301',
        '4865',
        '0x0304',
        '772',
      ]) {
        expect(debug.contains(disclosed), isFalse);
      }
    });
  });
}
