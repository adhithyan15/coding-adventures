/// Documentation tests for `coding_adventures_tls13_key_share`:
/// the README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final policy = NamedGroupPolicy([NamedGroup.x25519]);
      final keyExchange = Uint8List.fromList(List<int>.filled(32, 0x42));
      final output = Uint8List(40);
      final limits = KeyShareLimits(2);

      final entry = validateClientKeyShare(policy, 0x001d, keyExchange);
      final encoded = encodeClientKeyShares([entry], output);
      final decoded = decodeClientKeyShares(encoded.asBytes, policy, limits);
      expect(decoded.length, 1);
    });
  });
}
