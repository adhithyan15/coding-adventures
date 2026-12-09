/// Edge tests for
/// `coding_adventures_tls13_x25519_key_agreement`: exact
/// renderings, equality, secret lifecycle, length gates, and
/// check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart';
import 'package:test/test.dart';

SelectedNamedGroup selected(NamedGroup group) =>
    NamedGroupPolicy([group]).select(group.wireId);

final Uint8List _scalar = Uint8List.fromList([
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
final Uint8List _peer = Uint8List.fromList([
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

void main() {
  group('edges', () {
    test('error renderings carry kind and wrapped policy exactly', () {
      expect(
        '${const KeyAgreementError(UnsupportedSelectedGroup())}',
        'TLS 1.3 key-agreement error UnsupportedSelectedGroup',
      );
      expect(
        '${const KeyAgreementError(PeerPublicKeyRejected())}',
        'TLS 1.3 key-agreement error PeerPublicKeyRejected',
      );
      final wrapped = {
        const UnknownNamedGroup(): 'UnknownNamedGroup',
        const EmptyPolicy(): 'EmptyPolicy',
        const DuplicateNamedGroup(): 'DuplicateNamedGroup',
        const DisallowedNamedGroup(): 'DisallowedNamedGroup',
        const InvalidKeyExchangeLength(): 'InvalidKeyExchangeLength',
        const InvalidSharedSecretLength(): 'InvalidSharedSecretLength',
      };
      wrapped.forEach((policyError, debug) {
        expect(
          '${KeyAgreementError(NamedGroupPolicyViolation(policyError))}',
          'TLS 1.3 key-agreement error NamedGroupPolicy($debug)',
        );
      });
    });

    test('kinds and errors compare by category', () {
      expect(
        const UnsupportedSelectedGroup(),
        const UnsupportedSelectedGroup(),
      );
      expect(
        const UnsupportedSelectedGroup().hashCode,
        const UnsupportedSelectedGroup().hashCode,
      );
      expect(
        const UnsupportedSelectedGroup() == const PeerPublicKeyRejected(),
        isFalse,
      );
      expect(
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
      );
      expect(
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()).hashCode,
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()).hashCode,
      );
      expect(
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()) ==
            const NamedGroupPolicyViolation(InvalidSharedSecretLength()),
        isFalse,
      );
      expect(
        const NamedGroupPolicyViolation(InvalidKeyExchangeLength()) ==
            const UnsupportedSelectedGroup(),
        isFalse,
      );
      expect(
        const PeerPublicKeyRejected() == const PeerPublicKeyRejected(),
        isTrue,
      );
      expect(
        const UnsupportedSelectedGroup() == 'not a kind',
        isFalse,
      );

      const error = KeyAgreementError(PeerPublicKeyRejected());
      expect(error, const KeyAgreementError(PeerPublicKeyRejected()));
      expect(
        error.hashCode,
        const KeyAgreementError(PeerPublicKeyRejected()).hashCode,
      );
      expect(
        error == const KeyAgreementError(UnsupportedSelectedGroup()),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('secret lifecycle borrows views and wipes once', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      final secret = deriveX25519SharedSecret(
        selected(NamedGroup.x25519),
        _scalar,
        _peer,
        output,
      );
      expect(secret.selectedGroup, selected(NamedGroup.x25519));
      expect(secret.isDisposed, isFalse);
      // The view aliases the caller output both ways.
      secret.asBytes[0] = 0x5a;
      expect(output[0], 0x5a);
      output[0] = 0x4a;
      expect(secret.asBytes[0], 0x4a);
      secret.dispose();
      expect(secret.isDisposed, isTrue);
      expect(output, Uint8List(32));
      // Disposal is idempotent; reads after disposal fail.
      secret.dispose();
      expect(() => secret.asBytes, throwsStateError);
    });

    test('secrets have identity but no value equality', () {
      X25519SharedSecret derive() => deriveX25519SharedSecret(
            selected(NamedGroup.x25519),
            _scalar,
            _peer,
            Uint8List(32),
          );
      final a = derive();
      final b = derive();
      expect(a == b, isFalse);
      expect(a == 'not a secret', isFalse);
      expect(identical(a, a), isTrue);
      a.dispose();
      b.dispose();
    });

    test('outputs of any other length throw after all checks', () {
      for (final length in [0, 31, 33, 64]) {
        final output = Uint8List.fromList(List.filled(length, 0xa5));
        expect(
          () => deriveX25519SharedSecret(
            selected(NamedGroup.x25519),
            _scalar,
            _peer,
            output,
          ),
          throwsA(isA<ArgumentError>()),
        );
        expect(output, Uint8List.fromList(List.filled(length, 0xa5)));
      }
    });

    test('short scalars throw the primitive error at execution time', () {
      final output = Uint8List.fromList(List.filled(32, 0xa5));
      // Valid route and peer: the scalar length fails inside x25519.
      expect(
        () => deriveX25519SharedSecret(
          selected(NamedGroup.x25519),
          Uint8List(31),
          _peer,
          output,
        ),
        throwsA(isA<ArgumentError>()),
      );
      expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
      // The route check runs before the scalar is ever read.
      expect(
        () => deriveX25519SharedSecret(
          selected(NamedGroup.secp256r1),
          Uint8List(31),
          _peer,
          Uint8List(32),
        ),
        throwsA(const KeyAgreementError(UnsupportedSelectedGroup())),
      );
      // So does the peer-length check.
      expect(
        () => deriveX25519SharedSecret(
          selected(NamedGroup.x25519),
          Uint8List(31),
          Uint8List(31),
          Uint8List(32),
        ),
        throwsA(
          const KeyAgreementError(
            NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
          ),
        ),
      );
    });

    test('peer lengths other than 32 wrap the policy error', () {
      for (final length in [0, 1, 31, 33, 64, 65]) {
        final output = Uint8List.fromList(List.filled(32, 0xa5));
        try {
          deriveX25519SharedSecret(
            selected(NamedGroup.x25519),
            _scalar,
            Uint8List(length),
            output,
          );
          fail('expected a length rejection');
        } on KeyAgreementError catch (error) {
          expect(
            error.kind,
            const NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
          );
        }
        expect(output, Uint8List.fromList(List.filled(32, 0xa5)));
      }
    });

    test('same inputs derive same bytes deterministically', () {
      Uint8List derive() {
        final output = Uint8List(32);
        final secret = deriveX25519SharedSecret(
          selected(NamedGroup.x25519),
          _scalar,
          _peer,
          output,
        );
        final copy = Uint8List.fromList(secret.asBytes);
        secret.dispose();
        return copy;
      }

      expect(derive(), derive());
    });
  });
}
