/// Behavioral mirrors of the Rust `tls13_x25519_key_share_binding`
/// integration suite: each `test` below matches one `#[test]` in
/// `tests/tls13_x25519_key_share_binding.rs`. The RFC 7748
/// vectors below were extracted programmatically from the
/// reference source and byte-verified against it.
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
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart'
    as agreement;
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

// RFC 7748 section 6.1 Alice and Bob values.
final kAlicePrivate = [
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

final kAlicePublic = [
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

final kBobPublic = [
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

final kSharedSecret = [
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

final kSessionId = 'retry-x25519'.codeUnits;
final kClientRandom = List<int>.filled(32, 0x11);
final kFinalServerRandom = List<int>.filled(32, 0x22);
const kTls13 = 0x0304;

NamedGroupPolicy _policy() => NamedGroupPolicy(
      [NamedGroup.x25519, NamedGroup.secp256r1],
    );

Uint8List _x25519ClientOffer(List<int> publicKey) {
  final bytes = Uint8List(38);
  bytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(6, 38, publicKey);
  return bytes;
}

Uint8List _p256ThenX25519ClientOffer(List<int> x25519PublicKey) {
  final bytes = Uint8List(107);
  bytes.setRange(0, 6, [0x00, 0x69, 0x00, 0x17, 0x00, 0x41]);
  bytes[6] = 0x04;
  bytes.setRange(71, 75, [0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(75, 107, x25519PublicKey);
  return bytes;
}

Uint8List _x25519ServerShare(List<int> publicKey) {
  final bytes = Uint8List(36);
  bytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(4, 36, publicKey);
  return bytes;
}

void _appendExtensions(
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

Uint8List _clientBody(List<(int, List<int>)> extensions) {
  final body = BytesBuilder();
  body.add([0x03, 0x03]);
  body.add(kClientRandom);
  body.add([kSessionId.length]);
  body.add(kSessionId);
  body.add([0x00, 0x02, 0x13, 0x01]);
  body.add([0x01, 0x00]);
  const versionData = [0x02, 0x03, 0x04];
  _appendExtensions(body, [(43, versionData), ...extensions]);
  return body.toBytes();
}

Uint8List _serverBody(List<int> random, List<(int, List<int>)> extensions) {
  final body = BytesBuilder();
  body.add([0x03, 0x03]);
  body.add(random);
  body.add([kSessionId.length]);
  body.add(kSessionId);
  body.add([0x13, 0x01, 0x00]);
  final versionData = [(kTls13 >> 8) & 0xff, kTls13 & 0xff];
  _appendExtensions(body, [(43, versionData), ...extensions]);
  return body.toBytes();
}

BoundServerHelloVersionSelection _versionSelection(
  Uint8List clientBytes,
  Uint8List serverBytes,
) {
  final clientLimits = ClientHelloLimits(
    4,
    ExtensionBlockLimits(256, 4),
  );
  final serverLimits = Tls13ServerHelloLimits(256, 256, 4);
  final client = decodeClientHello(clientBytes, clientLimits);
  final server = decodeTls13ServerHello(serverBytes, serverLimits);
  final entries = [
    CipherSuitePolicyEntry(CipherSuite.tlsAes128GcmSha256, BigInt.from(1000)),
  ];
  final offer = ClientCipherSuiteOffer(
    [0x1301],
    CipherSuitePolicy(entries),
  );
  final selection = bindServerHelloSelection(client, offer, server);
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer([kTls13]),
    ExtensionContextPolicy(standardTls13ExtensionRules),
  );
}

T _withRetryX25519Messages<T>(
  T Function(BoundRetryServerKeyShareMessages messages) callback,
) {
  final p256Key = List<int>.filled(65, 0x04);
  final supportedGroups = [0x00, 0x04, 0x00, 0x17, 0x00, 0x1d];
  final initialShare = Uint8List(71);
  initialShare.setRange(0, 6, [0x00, 0x45, 0x00, 0x17, 0x00, 0x41]);
  initialShare.setRange(6, 71, p256Key);
  const retryShare = [0x00, 0x1d];
  final retriedShare = _x25519ClientOffer(kAlicePublic);
  final finalShare = _x25519ServerShare(kBobPublic);
  final firstClient = _clientBody([
    (10, supportedGroups),
    (51, initialShare),
  ]);
  final retryServer = _serverBody(
    tls13HelloRetryRequestRandom,
    [(51, retryShare)],
  );
  final secondClient = _clientBody([
    (10, supportedGroups),
    (51, retriedShare),
  ]);
  final finalServer = _serverBody(kFinalServerRandom, [
    (51, finalShare),
  ]);
  final selection = bindServerHelloRetrySelection(
    _versionSelection(firstClient, retryServer),
    _versionSelection(secondClient, finalServer),
  );
  final messages = bindRetryKeyShareMessages(
    selection,
    _policy(),
    NamedGroupListLimits(2),
    KeyShareLimits(2),
  );
  final finalMessages = bindFinalServerKeyShareMessage(messages);
  return callback(finalMessages);
}

void main() {
  group('mirrors', () {
    test(
        'exact offer scalar and server share derive rfc secret and wipe output',
        () {
      final policy = _policy();
      final offer = decodeClientKeyShares(
        _p256ThenX25519ClientOffer(kAlicePublic),
        policy,
        KeyShareLimits(2),
      );
      final server = decodeServerKeyShare(
        _x25519ServerShare(kBobPublic),
        policy,
        offer,
      );
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final secret = deriveBoundX25519SharedSecret(
        server,
        Uint8List.fromList(kAlicePrivate),
        output,
      );
      expect(secret.asBytes, kSharedSecret);
      expect(
        secret.selectedGroup.parameters.group,
        NamedGroup.x25519,
      );
      secret.dispose();
      expect(output, List<int>.filled(32, 0));
    });

    test('scalar that does not match exact offer leaves output unchanged', () {
      final policy = _policy();
      final offer = decodeClientKeyShares(
        _x25519ClientOffer(kAlicePublic),
        policy,
        KeyShareLimits(2),
      );
      final server = decodeServerKeyShare(
        _x25519ServerShare(kBobPublic),
        policy,
        offer,
      );
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));

      try {
        deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(List<int>.filled(32, 0x11)),
          output,
        );
        fail('expected an error');
      } on KeyShareBindingError catch (error) {
        expect(error.kind, const PrivateScalarDoesNotMatchOffer());
      }
      expect(output, List<int>.filled(32, 0xa5));
    });

    test('unsupported selected group leaves output unchanged', () {
      final policy = _policy();
      final offerBytes = Uint8List(71);
      offerBytes.setRange(0, 6, [0x00, 0x45, 0x00, 0x17, 0x00, 0x41]);
      offerBytes[6] = 0x04;
      final offer = decodeClientKeyShares(
        offerBytes,
        policy,
        KeyShareLimits(2),
      );
      final serverBytes = Uint8List(69);
      serverBytes.setRange(0, 4, [0x00, 0x17, 0x00, 0x41]);
      serverBytes[4] = 0x04;
      final server = decodeServerKeyShare(serverBytes, policy, offer);
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));

      try {
        deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(kAlicePrivate),
          output,
        );
        fail('expected an error');
      } on KeyShareBindingError catch (error) {
        expect(error.kind, const UnsupportedSelectedGroup());
      }
      expect(output, List<int>.filled(32, 0xa5));
    });

    test('low order exact server share preserves downstream rejection', () {
      final policy = _policy();
      final offer = decodeClientKeyShares(
        _x25519ClientOffer(kAlicePublic),
        policy,
        KeyShareLimits(2),
      );
      final server = decodeServerKeyShare(
        _x25519ServerShare(List<int>.filled(32, 0)),
        policy,
        offer,
      );
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));

      try {
        deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(kAlicePrivate),
          output,
        );
        fail('expected an error');
      } on KeyShareBindingError catch (error) {
        expect(
          error.kind,
          const KeyAgreementFailure(agreement.PeerPublicKeyRejected()),
        );
      }
      expect(output, List<int>.filled(32, 0xa5));
    });

    test('public error text contains only stable categories', () {
      final policy = _policy();
      final offer = decodeClientKeyShares(
        _x25519ClientOffer(kAlicePublic),
        policy,
        KeyShareLimits(2),
      );
      final server = decodeServerKeyShare(
        _x25519ServerShare(kBobPublic),
        policy,
        offer,
      );
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      late KeyShareBindingError error;
      try {
        deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(List<int>.filled(32, 0x11)),
          output,
        );
        fail('expected an error');
      } on KeyShareBindingError catch (e) {
        error = e;
      }
      expect(
        error.debugName,
        'KeyShareBindingError { kind: PrivateScalarDoesNotMatchOffer }',
      );
      expect(
        '$error',
        'TLS 1.3 X25519 key-share binding error '
            'PrivateScalarDoesNotMatchOffer',
      );
    });

    test(
        'exact retry messages remain bound to the derived secret and output is wiped',
        () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      _withRetryX25519Messages<void>((messages) {
        final secret = deriveMessageBoundRetryX25519SharedSecret(
          messages,
          Uint8List.fromList(kAlicePrivate),
          output,
        );
        expect(identical(secret.messages, messages), isTrue);
        expect(secret.sharedSecret.asBytes, kSharedSecret);
        final debug = '$secret';
        expect(
          debug,
          'MessageBoundRetryX25519SharedSecret { messages: "[RETAINED]", '
          'shared_secret: "[SECRET]" }',
        );
        expect(debug.contains('[RETAINED]'), isTrue);
        expect(debug.contains('[SECRET]'), isTrue);
        for (final disclosed in ['retry-x25519', '8520f009', '4a5d9d5b']) {
          expect(debug.contains(disclosed), isFalse);
        }
        secret.dispose();
        expect(output, List<int>.filled(32, 0));
      });
    });

    test(
        'message bound scalar mismatch preserves output and existing error category',
        () {
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      _withRetryX25519Messages<void>((messages) {
        try {
          deriveMessageBoundRetryX25519SharedSecret(
            messages,
            Uint8List.fromList(List<int>.filled(32, 0x11)),
            output,
          );
          fail('expected an error');
        } on KeyShareBindingError catch (error) {
          expect(error.kind, const PrivateScalarDoesNotMatchOffer());
        }
        expect(output, List<int>.filled(32, 0xa5));
      });
    });
  });
}
