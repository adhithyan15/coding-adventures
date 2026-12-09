/// Behavioral mirrors of the Rust `tls13_retry_transcript_binding`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_retry_transcript_binding.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

final List<int> _sessionId = 'retry-transcript'.codeUnits;
final List<int> _clientRandom = List<int>.filled(32, 0x11);
final List<int> _ordinaryServerRandom = List<int>.filled(32, 0x22);
const int _tls13 = 0x0304;

CipherSuitePolicy _cipherPolicy() => CipherSuitePolicy([
      CipherSuitePolicyEntry(CipherSuite.tlsAes128GcmSha256, BigInt.from(1000)),
      CipherSuitePolicyEntry(CipherSuite.tlsAes256GcmSha384, BigInt.from(1000)),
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

Uint8List _clientBody(int selectedSuite) {
  final body = <int>[
    0x03,
    0x03,
    ..._clientRandom,
    _sessionId.length,
    ..._sessionId,
    0,
    2,
    (selectedSuite >> 8) & 0xff,
    selectedSuite & 0xff,
    1,
    0,
  ];
  _appendExtensions(body, [
    (43, [2, 0x03, 0x04])
  ]);
  return Uint8List.fromList(body);
}

Uint8List _serverBody(List<int> random, int selectedSuite) {
  final body = <int>[
    0x03,
    0x03,
    ...random,
    _sessionId.length,
    ..._sessionId,
    (selectedSuite >> 8) & 0xff,
    selectedSuite & 0xff,
    0,
  ];
  _appendExtensions(body, [
    (43, [(_tls13 >> 8) & 0xff, _tls13 & 0xff])
  ]);
  return Uint8List.fromList(body);
}

ClientHelloLimits _clientLimits() => ClientHelloLimits(
      4,
      ExtensionBlockLimits(128, 4),
    );

Tls13ServerHelloLimits _serverLimits() => Tls13ServerHelloLimits(256, 128, 4);

BoundServerHelloVersionSelection _versionSelection(
  Uint8List clientBytes,
  List<int> offer,
  Uint8List serverBytes,
  List<int> versions,
) {
  final client = decodeClientHello(clientBytes, _clientLimits());
  final server = decodeTls13ServerHello(serverBytes, _serverLimits());
  final cipherOffer = ClientCipherSuiteOffer(offer, _cipherPolicy());
  final selection = bindServerHelloSelection(client, cipherOffer, server);
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer(versions),
    ExtensionContextPolicy(standardTls13ExtensionRules),
  );
}

BoundServerHelloRetrySelection _retrySelection(
  Uint8List firstClient,
  List<int> suites,
  Uint8List retryServer,
  List<int> versions,
  Uint8List secondClient,
  Uint8List finalServer,
) =>
    bindServerHelloRetrySelection(
      _versionSelection(firstClient, suites, retryServer, versions),
      _versionSelection(secondClient, suites, finalServer, versions),
    );

void _updateManual(
  SelectedTls13Transcript transcript,
  int messageType,
  Uint8List body,
) {
  transcript.update(
    Uint8List.fromList([
      messageType,
      (body.length >> 16) & 0xff,
      (body.length >> 8) & 0xff,
      body.length & 0xff,
    ]),
  );
  transcript.update(body);
}

void _assertSuccess(int selectedSuite, HkdfHash expectedHash) {
  final suites = [selectedSuite];
  final versions = [_tls13];
  final firstClient = _clientBody(selectedSuite);
  final retryServer = _serverBody(tls13HelloRetryRequestRandom, selectedSuite);
  final secondClient = _clientBody(selectedSuite);
  final finalServer = _serverBody(_ordinaryServerRandom, selectedSuite);
  final selection = _retrySelection(
    firstClient,
    suites,
    retryServer,
    versions,
    secondClient,
    finalServer,
  );

  final policy = TranscriptPolicy(4096);
  final bound = bindRetryTranscript(selection, policy);

  final manualPending = PendingTls13Transcript(policy);
  manualPending.update(
    Uint8List.fromList([
      1,
      (firstClient.length >> 16) & 0xff,
      (firstClient.length >> 8) & 0xff,
      firstClient.length & 0xff,
    ]),
  );
  manualPending.update(firstClient);
  final manual = manualPending.select(selection.retry.selection.cipherSuite);
  manual.applyHelloRetryRequest();
  _updateManual(manual, 2, retryServer);
  _updateManual(manual, 1, secondClient);
  _updateManual(manual, 2, finalServer);

  expect(identical(bound.messages, selection), isTrue);
  expect(bound.transcript.helloRetryRequestApplied, isTrue);
  expect(bound.transcript.snapshot(), manual.snapshot());
  expect(bound.transcript.snapshot().algorithm, expectedHash);
  expect(
    bound.transcript.observedBytes,
    firstClient.length +
        retryServer.length +
        secondClient.length +
        finalServer.length +
        16,
  );
  expect(
    '$bound',
    'BoundRetryTranscript { messages: "[RETAINED]", transcript: "[RETAINED]" }',
  );
}

void main() {
  group('mirrors', () {
    test('exact retry messages select sha256 and remain attached', () {
      _assertSuccess(0x1301, HkdfHash.sha256);
    });

    test(
        'retained cipher suite selects sha384 without detached algorithm input',
        () {
      _assertSuccess(0x1302, HkdfHash.sha384);
    });

    test('transcript limit failure is stable and payload free', () {
      final suites = [0x1301];
      final versions = [_tls13];
      final firstClient = _clientBody(0x1301);
      final retryServer = _serverBody(tls13HelloRetryRequestRandom, 0x1301);
      final secondClient = _clientBody(0x1301);
      final finalServer = _serverBody(_ordinaryServerRandom, 0x1301);
      final selection = _retrySelection(
        firstClient,
        suites,
        retryServer,
        versions,
        secondClient,
        finalServer,
      );

      try {
        bindRetryTranscript(selection, TranscriptPolicy(4));
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(error.kind, TranscriptErrorKind.transcriptLimitExceeded);
        final rendered = '${error.kind.debugName} $error';
        expect(rendered.contains('retry-transcript'), isFalse);
        expect(rendered.contains('4865'), isFalse);
      }
    });
  });
}
