/// Documentation tests for
/// `coding_adventures_tls13_key_share_retry`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final policy = NamedGroupPolicy([NamedGroup.x25519]);
      final data = Uint8List.fromList([0x00, 0x1d]);
      final groups = decodeSupportedGroups(
        Uint8List.fromList([0x00, 0x02, 0x00, 0x1d]),
        NamedGroupListLimits(2),
      );
      final initial = decodeClientKeyShares(
        Uint8List.fromList([0x00, 0x00]),
        policy,
        KeyShareLimits(2),
      );
      final entry = validateClientKeyShare(
        policy,
        0x001d,
        Uint8List.fromList(List<int>.filled(32, 0x42)),
      );
      final output = Uint8List(40);
      encodeClientKeyShares([entry], output);
      final retried = decodeClientKeyShares(
        Uint8List.fromList(output.sublist(0, 38)),
        policy,
        KeyShareLimits(2),
      );
      final serverData = Uint8List.fromList([
        0x00,
        0x1d,
        0x00,
        0x20,
        ...List<int>.filled(32, 0x53),
      ]);

      final selected = bindRetrySelectedGroup(data, policy, groups, initial);
      final bound = bindRetriedClientKeyShare(selected, retried);
      final finalBound = bindRetryServerKeyShare(bound, serverData, policy);
      expect(finalBound.serverShare.keyExchange.length, 32);
    });
  });
}
