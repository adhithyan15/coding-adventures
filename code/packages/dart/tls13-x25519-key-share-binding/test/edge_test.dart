/// Edge tests for `tls13_x25519_key_share_binding`: byte-exact
/// renderings (the differential re-verifies the full spellings
/// against the reference binary), kind equality, the
/// low-order-scalar channel, fixed-array contracts, and
/// disposal semantics.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart'
    as agreement;
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:coding_adventures_x25519/x25519.dart';
import 'package:test/test.dart';

// RFC 7748 section 6.1 values (byte-verified in the mirrors).
final kAlicePrivate = Uint8List.fromList([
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

final kAlicePublic = Uint8List.fromList([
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
]);

final kBobPublic = Uint8List.fromList([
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

NamedGroupPolicy _policy() => NamedGroupPolicy(
      [NamedGroup.x25519, NamedGroup.secp256r1],
    );

Uint8List _offer(List<int> publicKey) {
  final bytes = Uint8List(38);
  bytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(6, 38, publicKey);
  return bytes;
}

Uint8List _serverShare(List<int> publicKey) {
  final bytes = Uint8List(36);
  bytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(4, 36, publicKey);
  return bytes;
}

DecodedServerKeyShare _server(List<int> peerPublic) {
  final policy = _policy();
  final offer = decodeClientKeyShares(
    _offer(kAlicePublic),
    policy,
    KeyShareLimits(2),
  );
  return decodeServerKeyShare(
    _serverShare(peerPublic),
    policy,
    offer,
  );
}

void main() {
  group('edges', () {
    test('kinds and errors carry reference spellings', () {
      final kinds = <KeyShareBindingErrorKind, String>{
        const UnsupportedSelectedGroup(): 'UnsupportedSelectedGroup',
        // Constructible but never thrown: the decoder rejects
        // un-offered server groups, so the lookup is
        // infallible (see the lib proof comment).
        const SelectedClientShareMissing(): 'SelectedClientShareMissing',
        const ClientPublicKeyDerivationRejected():
            'ClientPublicKeyDerivationRejected',
        const PrivateScalarDoesNotMatchOffer():
            'PrivateScalarDoesNotMatchOffer',
        const KeyAgreementFailure(
          agreement.UnsupportedSelectedGroup(),
        ): 'KeyAgreement(UnsupportedSelectedGroup)',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(UnknownNamedGroup()),
        ): 'KeyAgreement(NamedGroupPolicy(UnknownNamedGroup))',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(EmptyPolicy()),
        ): 'KeyAgreement(NamedGroupPolicy(EmptyPolicy))',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(DuplicateNamedGroup()),
        ): 'KeyAgreement(NamedGroupPolicy(DuplicateNamedGroup))',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(DisallowedNamedGroup()),
        ): 'KeyAgreement(NamedGroupPolicy(DisallowedNamedGroup))',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(InvalidKeyExchangeLength()),
        ): 'KeyAgreement(NamedGroupPolicy(InvalidKeyExchangeLength))',
        const KeyAgreementFailure(
          agreement.NamedGroupPolicyViolation(InvalidSharedSecretLength()),
        ): 'KeyAgreement(NamedGroupPolicy(InvalidSharedSecretLength))',
        const KeyAgreementFailure(
          agreement.PeerPublicKeyRejected(),
        ): 'KeyAgreement(PeerPublicKeyRejected)',
      };
      for (final entry in kinds.entries) {
        expect(entry.key.debugName, entry.value);
        final error = KeyShareBindingError(entry.key);
        // Exhaustive rendering: no trailing `..`.
        expect(
          error.debugName,
          'KeyShareBindingError { kind: ${entry.value} }',
        );
        expect(
          '$error',
          'TLS 1.3 X25519 key-share binding error ${entry.value}',
        );
      }
    });

    test('kinds and errors compare by category and payload', () {
      expect(
        const UnsupportedSelectedGroup(),
        const UnsupportedSelectedGroup(),
      );
      expect(
        const UnsupportedSelectedGroup() == const SelectedClientShareMissing(),
        isFalse,
      );
      expect(
        const UnsupportedSelectedGroup().hashCode,
        const UnsupportedSelectedGroup().hashCode,
      );
      expect(
        const SelectedClientShareMissing(),
        const SelectedClientShareMissing(),
      );
      expect(
        const SelectedClientShareMissing() ==
            const ClientPublicKeyDerivationRejected(),
        isFalse,
      );
      expect(
        const ClientPublicKeyDerivationRejected(),
        const ClientPublicKeyDerivationRejected(),
      );
      expect(
        const ClientPublicKeyDerivationRejected() ==
            const PrivateScalarDoesNotMatchOffer(),
        isFalse,
      );
      expect(
        const PrivateScalarDoesNotMatchOffer(),
        const PrivateScalarDoesNotMatchOffer(),
      );
      expect(
        const PrivateScalarDoesNotMatchOffer() ==
            const UnsupportedSelectedGroup(),
        isFalse,
      );
      const left = KeyAgreementFailure(
        agreement.PeerPublicKeyRejected(),
      );
      const right = KeyAgreementFailure(
        agreement.PeerPublicKeyRejected(),
      );
      const other = KeyAgreementFailure(
        agreement.UnsupportedSelectedGroup(),
      );
      expect(left, right);
      expect(left.hashCode, right.hashCode);
      expect(left == other, isFalse);
      expect(left == const UnsupportedSelectedGroup(), isFalse);
      expect(left == 'KeyAgreement', isFalse);
      const errorLeft = KeyShareBindingError(
        KeyAgreementFailure(agreement.PeerPublicKeyRejected()),
      );
      const errorRight = KeyShareBindingError(
        KeyAgreementFailure(agreement.PeerPublicKeyRejected()),
      );
      const errorOther = KeyShareBindingError(
        PrivateScalarDoesNotMatchOffer(),
      );
      expect(errorLeft, errorRight);
      expect(errorLeft.hashCode, errorRight.hashCode);
      expect(errorLeft == errorOther, isFalse);
      expect(errorLeft == left, isFalse);
    });

    test('self-consistent scalars agree with the independent primitive', () {
      // Even the all-zero scalar clamps to a valid point, so it
      // derives fine against its own offer; the independent
      // primitive call is the oracle.
      for (final scalar in [
        Uint8List(32),
        Uint8List.fromList(List<int>.filled(32, 0x11)),
        Uint8List.fromList(kAlicePrivate),
      ]) {
        final offered = x25519Base(scalar);
        final policy = _policy();
        final offer = decodeClientKeyShares(
          _offer(offered),
          policy,
          KeyShareLimits(2),
        );
        final server = decodeServerKeyShare(
          _serverShare(kBobPublic),
          policy,
          offer,
        );
        final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
        final secret = deriveBoundX25519SharedSecret(
          server,
          Uint8List.fromList(scalar),
          output,
        );
        expect(secret.asBytes, x25519(scalar, kBobPublic));
        secret.dispose();
      }
    });

    test('non-32-byte scalar fails loud at the primitive', () {
      final server = _server(kBobPublic);
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      for (final length in [0, 31, 33]) {
        try {
          deriveBoundX25519SharedSecret(
            server,
            Uint8List(length),
            output,
          );
          fail('expected an error');
        } on ArgumentError {
          // Expected: the reference fixed array cannot
          // express this length.
        }
      }
      expect(output, List<int>.filled(32, 0xa5));
    });

    test('non-32-byte output fails after all agreement checks', () {
      final server = _server(kBobPublic);
      for (final length in [0, 31, 33]) {
        final output = Uint8List.fromList(
          List<int>.filled(length, 0xa5),
        );
        try {
          deriveBoundX25519SharedSecret(
            server,
            Uint8List.fromList(kAlicePrivate),
            output,
          );
          fail('expected an error');
        } on ArgumentError {
          // Expected: the dependency's documented late
          // fixed-array contract.
        }
        expect(output, List<int>.filled(length, 0xa5));
      }
    });

    test('secret access after dispose fails loud', () {
      final server = _server(kBobPublic);
      final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final secret = deriveBoundX25519SharedSecret(
        server,
        Uint8List.fromList(kAlicePrivate),
        output,
      );
      expect(secret.asBytes.length, 32);
      secret.dispose();
      expect(secret.isDisposed, isTrue);
      expect(output, List<int>.filled(32, 0));
      expect(() => secret.asBytes, throwsStateError);
      // Disposal is idempotent.
      secret.dispose();
    });
  });
}
