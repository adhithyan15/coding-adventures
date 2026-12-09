/// Mirror tests for
/// `coding_adventures_tls13_x25519_key_agreement`: every
/// reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart';
import 'package:test/test.dart';

final Uint8List _alicePrivate = Uint8List.fromList([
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
]);
final Uint8List _bobPublic = Uint8List.fromList([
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
]);
final Uint8List _sharedSecret = Uint8List.fromList([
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
]);

SelectedNamedGroup selected(NamedGroup group) =>
    NamedGroupPolicy([group]).select(group.wireId);

KeyAgreementErrorKind errorKindOf(
  SelectedNamedGroup group,
  Uint8List scalar,
  Uint8List peer,
  Uint8List output,
) {
  try {
    deriveX25519SharedSecret(group, scalar, peer, output);
  } on KeyAgreementError catch (error) {
    return error.kind;
  }
  fail('expected key-agreement rejection');
}

void main() {
  group('mirrors', () {
    test('selected x25519 derives rfc secret and wipes exact output on drop',
        () {
      final selectedGroup = selected(NamedGroup.x25519);
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final secret = deriveX25519SharedSecret(
        selectedGroup,
        _alicePrivate,
        _bobPublic,
        output,
      );
      expect(secret.selectedGroup, selectedGroup);
      expect(secret.asBytes, _sharedSecret);
      expect('$secret', 'X25519SharedSecret');
      // Dart has no Drop: disposal is the explicit analogue.
      secret.dispose();
      expect(output, Uint8List(32));
    });

    test('unsupported selected group leaves output unchanged', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final peer = Uint8List.fromList(List.filled(65, 0x42));
      final kind = errorKindOf(
        selected(NamedGroup.secp256r1),
        _alicePrivate,
        peer,
        output,
      );
      expect(kind, const UnsupportedSelectedGroup());
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
    });

    test('invalid x25519 peer length leaves output unchanged', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final kind = errorKindOf(
        selected(NamedGroup.x25519),
        _alicePrivate,
        Uint8List.fromList(List.filled(31, 0x42)),
        output,
      );
      expect(
        kind,
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
      );
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
    });

    test('low order peer key is rejected without releasing output', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final kind = errorKindOf(
        selected(NamedGroup.x25519),
        _alicePrivate,
        Uint8List(32),
        output,
      );
      expect(kind, const PeerPublicKeyRejected());
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
    });

    test('public error text contains only stable categories', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      KeyAgreementError? error;
      try {
        deriveX25519SharedSecret(
          selected(NamedGroup.x25519),
          _alicePrivate,
          Uint8List(32),
          output,
        );
        fail('low-order peer key must fail');
      } on KeyAgreementError catch (e) {
        error = e;
      }
      // The struct `{:?}` spelling has no Dart channel (Dart
      // errors render once); the differential driver
      // transcribes `KeyAgreementError { kind: ... }` instead.
      expect(error.kind, const PeerPublicKeyRejected());
      expect(
        '$error',
        'TLS 1.3 key-agreement error PeerPublicKeyRejected',
      );
    });
  });
}
