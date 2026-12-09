/// tests: message builders and the RFC 7748 vectors.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';

// RFC 7748 section 6.1 Alice and Bob values.
final alicePrivate = [
  0x77,
  0x07,
  0x6d,
  0x0a,
  0x73,
  0x18,
  0xa5,
  0x7d,
  0x3c,
  0x16,
  0xc1,
  0x72,
  0x51,
  0xb2,
  0x66,
  0x45,
  0xdf,
  0x4c,
  0x2f,
  0x87,
  0xeb,
  0xc0,
  0x99,
  0x2a,
  0xb1,
  0x77,
  0xfb,
  0xa5,
  0x1d,
  0xb9,
  0x2c,
  0x2a,
];

final alicePublic = [
  0x85,
  0x20,
  0xf0,
  0x09,
  0x89,
  0x30,
  0xa7,
  0x54,
  0x74,
  0x8b,
  0x7d,
  0xdc,
  0xb4,
  0x3e,
  0xf7,
  0x5a,
  0x0d,
  0xbf,
  0x3a,
  0x0d,
  0x26,
  0x38,
  0x1a,
  0xf4,
  0xeb,
  0xa4,
  0xa9,
  0x8e,
  0xaa,
  0x9b,
  0x4e,
  0x6a,
];

final bobPublic = [
  0xde,
  0x9e,
  0xdb,
  0x7d,
  0x7b,
  0x7d,
  0xc1,
  0xb4,
  0xd3,
  0x5b,
  0x61,
  0xc2,
  0xec,
  0xe4,
  0x35,
  0x37,
  0x3f,
  0x83,
  0x43,
  0xc8,
  0x5b,
  0x78,
  0x67,
  0x4d,
  0xad,
  0xfc,
  0x7e,
  0x14,
  0x6f,
  0x88,
  0x2b,
  0x4f,
];

final sharedSecret = [
  0x4a,
  0x5d,
  0x9d,
  0x5b,
  0xa4,
  0xce,
  0x2d,
  0xe1,
  0x72,
  0x8e,
  0x3b,
  0xf4,
  0x80,
  0x35,
  0x0f,
  0x25,
  0xe0,
  0x7e,
  0x21,
  0xc9,
  0x47,
  0xd1,
  0x9e,
  0x33,
  0x76,
  0xf0,
  0x9b,
  0x3c,
  0x1e,
  0x16,
  0x17,
  0x42,
];

final sessionId = 'retry-traffic'.codeUnits;
final clientRandom = List<int>.filled(32, 0x11);
final finalServerRandom = List<int>.filled(32, 0x22);
const tls13 = 0x0304;

NamedGroupPolicy groupPolicy() => NamedGroupPolicy(
      [NamedGroup.x25519, NamedGroup.secp256r1],
    );

SelectedCipherSuite selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1000));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

Uint8List x25519ClientOffer(List<int> publicKey) {
  final bytes = Uint8List(38);
  bytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(6, 38, publicKey);
  return bytes;
}

Uint8List x25519ServerShare(List<int> publicKey) {
  final bytes = Uint8List(36);
  bytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(4, 36, publicKey);
  return bytes;
}

void appendExtensions(
  BytesBuilder body,
  List<(int, List<int>)> extensions,
) {
  var payloadLength = 0;
  for (final (_, data) in extensions) {
    payloadLength += 4 + data.length;
  }
  body.add([(payloadLength >> 8) & 0xff, payloadLength & 0xff]);
  for (final (extensionType, data) in extensions) {
    body.add([(extensionType >> 8) & 0xff, extensionType & 0xff]);
    body.add([(data.length >> 8) & 0xff, data.length & 0xff]);
    body.add(data);
  }
}

Uint8List clientBody(
  List<(int, List<int>)> extensions, [
  CipherSuite suite = CipherSuite.tlsAes128GcmSha256,
]) {
  final body = BytesBuilder();
  body.add([0x03, 0x03]);
  body.add(clientRandom);
  body.add([sessionId.length]);
  body.add(sessionId);
  final wire = suite.wireId;
  body.add([0x00, 0x02, (wire >> 8) & 0xff, wire & 0xff]);
  body.add([0x01, 0x00]);
  const versionData = [0x02, 0x03, 0x04];
  appendExtensions(body, [(43, versionData), ...extensions]);
  return body.toBytes();
}

Uint8List serverBody(
  List<int> random,
  List<(int, List<int>)> extensions, [
  CipherSuite suite = CipherSuite.tlsAes128GcmSha256,
]) {
  final body = BytesBuilder();
  body.add([0x03, 0x03]);
  body.add(random);
  body.add([sessionId.length]);
  body.add(sessionId);
  final wire = suite.wireId;
  body.add([(wire >> 8) & 0xff, wire & 0xff, 0x00]);
  final versionData = [(tls13 >> 8) & 0xff, tls13 & 0xff];
  appendExtensions(body, [(43, versionData), ...extensions]);
  return body.toBytes();
}

BoundServerHelloVersionSelection versionSelection(
  Uint8List clientBytes,
  Uint8List serverBytes, [
  CipherSuite suite = CipherSuite.tlsAes128GcmSha256,
]) {
  final clientLimits = ClientHelloLimits(
    4,
    ExtensionBlockLimits(256, 4),
  );
  final serverLimits = Tls13ServerHelloLimits(256, 256, 4);
  final client = decodeClientHello(clientBytes, clientLimits);
  final server = decodeTls13ServerHello(serverBytes, serverLimits);
  final entries = [
    CipherSuitePolicyEntry(
      suite,
      BigInt.from(1000),
    ),
  ];
  final offer = ClientCipherSuiteOffer(
    [suite.wireId],
    CipherSuitePolicy(entries),
  );
  final selection = bindServerHelloSelection(client, offer, server);
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer([tls13]),
    ExtensionContextPolicy(standardTls13ExtensionRules),
  );
}

T withRetryX25519Messages<T>(
  T Function(BoundRetryServerKeyShareMessages messages) callback, [
  CipherSuite suite = CipherSuite.tlsAes128GcmSha256,
]) {
  final p256Key = List<int>.filled(65, 0x04);
  final supportedGroups = [0x00, 0x04, 0x00, 0x17, 0x00, 0x1d];
  final initialShare = Uint8List(71);
  initialShare.setRange(0, 6, [0x00, 0x45, 0x00, 0x17, 0x00, 0x41]);
  initialShare.setRange(6, 71, p256Key);
  const retryShare = [0x00, 0x1d];
  final retriedShare = x25519ClientOffer(alicePublic);
  final finalShare = x25519ServerShare(bobPublic);
  final firstClient = clientBody([
    (10, supportedGroups),
    (51, initialShare),
  ], suite);
  final retryServer = serverBody(
    tls13HelloRetryRequestRandom,
    [(51, retryShare)],
    suite,
  );
  final secondClient = clientBody([
    (10, supportedGroups),
    (51, retriedShare),
  ], suite);
  final finalServer = serverBody(finalServerRandom, [
    (51, finalShare),
  ], suite);
  final selection = bindServerHelloRetrySelection(
    versionSelection(firstClient, retryServer, suite),
    versionSelection(secondClient, finalServer, suite),
  );
  final messages = bindRetryKeyShareMessages(
    selection,
    groupPolicy(),
    NamedGroupListLimits(2),
    KeyShareLimits(2),
  );
  final finalMessages = bindFinalServerKeyShareMessage(messages);
  return callback(finalMessages);
}
