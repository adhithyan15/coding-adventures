/// Documentation tests for
/// `coding_adventures_tls13_x25519_key_share_binding`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final policy = NamedGroupPolicy(
        [NamedGroup.x25519, NamedGroup.secp256r1],
      );
      // RFC 7748 Alice public share inside one-entry offer.
      final offerBytes = Uint8List(38);
      offerBytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
      offerBytes.setRange(6, 38, [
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
      final offer = decodeClientKeyShares(
        offerBytes,
        policy,
        KeyShareLimits(2),
      );
      // Bob public server share.
      final serverBytes = Uint8List(36);
      serverBytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
      serverBytes.setRange(4, 36, [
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
      final serverShare = decodeServerKeyShare(
        serverBytes,
        policy,
        offer,
      );
      final privateScalar = Uint8List.fromList([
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
      final output = Uint8List(32);

      final secret = deriveBoundX25519SharedSecret(
        serverShare,
        privateScalar,
        output,
      );
      final bytes = secret.asBytes;
      expect(bytes.length, 32);
      expect(bytes.sublist(0, 4), [0x4a, 0x5d, 0x9d, 0x5b]);
      secret.dispose();
    });
  });
}
