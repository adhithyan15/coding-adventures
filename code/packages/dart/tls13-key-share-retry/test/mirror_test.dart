/// Behavioral mirrors of the Rust `tls13_key_share_retry`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_key_share_retry.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

final Uint8List _x25519Key = Uint8List.fromList(List<int>.filled(32, 0x42));
final Uint8List _p256Key = Uint8List.fromList(List<int>.filled(65, 0x24));

NamedGroupPolicy _policy() => NamedGroupPolicy([
      NamedGroup.x25519,
      NamedGroup.secp256r1,
    ]);

NamedGroupList _supported(Uint8List bytes) => decodeSupportedGroups(
      bytes,
      NamedGroupListLimits(2),
    );

DecodedClientKeyShares _shares(Uint8List bytes, NamedGroupPolicy policy) =>
    decodeClientKeyShares(bytes, policy, KeyShareLimits(2));

Uint8List _oneShare(int group, Uint8List key, NamedGroupPolicy policy) {
  final entry = validateClientKeyShare(policy, group, key);
  final output = Uint8List(key.length + 6);
  final encoded = encodeClientKeyShares([entry], output);
  return Uint8List.fromList(encoded.asBytes);
}

Uint8List _serverShare(int group, Uint8List key) => Uint8List.fromList([
      (group >> 8) & 0xff,
      group & 0xff,
      (key.length >> 8) & 0xff,
      key.length & 0xff,
      ...key,
    ]);

void main() {
  group('mirrors', () {
    test('binds empty initial offer to the only retried share', () {
      final policy = _policy();
      final supportedBytes =
          Uint8List.fromList([0x00, 0x04, 0x00, 0x1d, 0x00, 0x17]);
      final initialBytes = Uint8List.fromList([0x00, 0x00]);
      final retryBytes = Uint8List.fromList([0x00, 0x1d]);
      final retriedBytes = _oneShare(0x001d, _x25519Key, policy);

      final selected = bindRetrySelectedGroup(
        retryBytes,
        policy,
        _supported(supportedBytes),
        _shares(initialBytes, policy),
      );
      expect(selected.extensionData, retryBytes);
      expect(selected.supportedGroups.extensionData, supportedBytes);
      expect(selected.initialClientShares.isEmpty, isTrue);
      expect('$selected', 'RetrySelectedGroup');

      final bound = bindRetriedClientKeyShare(
        selected,
        _shares(retriedBytes, policy),
      );
      expect(
        bound.selectedGroup.parameters.group,
        NamedGroup.x25519,
      );
      expect(
        bound.retriedClientShares.entries.first.keyExchange,
        _x25519Key,
      );
      expect(bound.selection.extensionData, retryBytes);
      expect('$bound', 'BoundRetryKeyShare');
    });

    test('permits retrying a supported group absent from a nonempty offer', () {
      final policy = _policy();
      final supportedBytes =
          Uint8List.fromList([0x00, 0x04, 0x00, 0x1d, 0x00, 0x17]);
      final initialBytes = _oneShare(0x001d, _x25519Key, policy);
      final retriedBytes = _oneShare(0x0017, _p256Key, policy);
      final selected = bindRetrySelectedGroup(
        Uint8List.fromList([0x00, 0x17]),
        policy,
        _supported(supportedBytes),
        _shares(initialBytes, policy),
      );

      final bound = bindRetriedClientKeyShare(
        selected,
        _shares(retriedBytes, policy),
      );
      expect(
        bound.selectedGroup.parameters.group,
        NamedGroup.secp256r1,
      );
    });

    test('binds final server share to the exact retried offer', () {
      final policy = _policy();
      final retriedBytes = _oneShare(0x001d, _x25519Key, policy);
      final selected = bindRetrySelectedGroup(
        Uint8List.fromList([0x00, 0x1d]),
        policy,
        _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
        _shares(Uint8List.fromList([0x00, 0x00]), policy),
      );
      final transition = bindRetriedClientKeyShare(
        selected,
        _shares(retriedBytes, policy),
      );
      final finalBytes = _serverShare(
        0x001d,
        Uint8List.fromList(List<int>.filled(32, 0x53)),
      );

      final bound = bindRetryServerKeyShare(transition, finalBytes, policy);
      expect(identical(bound.transition, transition), isTrue);
      expect(
        identical(
          bound.serverShare.offeredClientShares,
          transition.retriedClientShares,
        ),
        isTrue,
      );
      expect(
        bound.serverShare.keyExchange,
        List<int>.filled(32, 0x53),
      );
      expect('$bound', 'BoundRetryServerKeyShare');
    });

    test('rejects a final server share outside the exact retried offer', () {
      final policy = _policy();
      final retriedBytes = _oneShare(0x001d, _x25519Key, policy);
      final selected = bindRetrySelectedGroup(
        Uint8List.fromList([0x00, 0x1d]),
        policy,
        _supported(Uint8List.fromList([0x00, 0x04, 0x00, 0x1d, 0x00, 0x17])),
        _shares(Uint8List.fromList([0x00, 0x00]), policy),
      );
      final transition = bindRetriedClientKeyShare(
        selected,
        _shares(retriedBytes, policy),
      );
      final unoffered = _serverShare(0x0017, _p256Key);

      try {
        bindRetryServerKeyShare(transition, unoffered, policy);
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const FinalServerShare(ServerGroupNotOffered()),
        );
      }
      try {
        bindRetryServerKeyShare(
          transition,
          Uint8List.fromList([0x00, 0x1d, 0x00]),
          policy,
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const FinalServerShare(TruncatedEntryHeader()),
        );
      }
    });

    test('rejects non exact retry selected group framing', () {
      final policy = _policy();
      final supportedBytes = Uint8List.fromList([0x00, 0x02, 0x00, 0x1d]);
      for (final malformed in [
        <int>[],
        [0x00],
        [0x00, 0x1d, 0x00]
      ]) {
        try {
          bindRetrySelectedGroup(
            Uint8List.fromList(malformed),
            policy,
            _supported(supportedBytes),
            _shares(Uint8List.fromList([0x00, 0x00]), policy),
          );
          fail('expected an error for $malformed');
        } on RetryKeyShareError catch (error) {
          expect(error, const InvalidSelectedGroupLength());
        }
      }
    });

    test('applies named group policy before offer relations', () {
      final x25519Only = NamedGroupPolicy([NamedGroup.x25519]);
      final initial = Uint8List.fromList([0x00, 0x00]);
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x0a, 0x0a]),
          x25519Only,
          _supported(Uint8List.fromList([0x00, 0x02, 0x0a, 0x0a])),
          _shares(initial, x25519Only),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const SelectedGroupPolicyFailure(UnknownNamedGroup()),
        );
      }
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x00, 0x17]),
          x25519Only,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x17])),
          _shares(initial, x25519Only),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const SelectedGroupPolicyFailure(DisallowedNamedGroup()),
        );
      }
    });

    test(
        'rejects a group absent from supported groups or present in initial shares',
        () {
      final policy = _policy();
      final empty = Uint8List.fromList([0x00, 0x00]);
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x00, 0x17]),
          policy,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
          _shares(empty, policy),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const SelectedGroupNotSupported());
      }

      final initial = _oneShare(0x001d, _x25519Key, policy);
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x00, 0x1d]),
          policy,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
          _shares(initial, policy),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const SelectedGroupAlreadyOffered());
      }
    });

    test('requires exactly one matching retried share', () {
      final policy = _policy();
      final supportedBytes =
          Uint8List.fromList([0x00, 0x04, 0x00, 0x1d, 0x00, 0x17]);
      RetrySelectedGroup select() => bindRetrySelectedGroup(
            Uint8List.fromList([0x00, 0x1d]),
            policy,
            _supported(supportedBytes),
            _shares(Uint8List.fromList([0x00, 0x00]), policy),
          );

      try {
        bindRetriedClientKeyShare(
          select(),
          _shares(Uint8List.fromList([0x00, 0x00]), policy),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const RetriedShareCount());
      }

      final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final p256 = validateClientKeyShare(policy, 0x0017, _p256Key);
      final two = Uint8List(107);
      encodeClientKeyShares([x25519, p256], two);
      try {
        bindRetriedClientKeyShare(select(), _shares(two, policy));
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const RetriedShareCount());
      }

      final p256Only = _oneShare(0x0017, _p256Key, policy);
      try {
        bindRetriedClientKeyShare(select(), _shares(p256Only, policy));
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const RetriedGroupMismatch());
      }
    });

    test('diagnostics retain no group or key payloads', () {
      final policy = _policy();
      final selected = bindRetrySelectedGroup(
        Uint8List.fromList([0x00, 0x1d]),
        policy,
        _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
        _shares(Uint8List.fromList([0x00, 0x00]), policy),
      );
      expect('$selected', 'RetrySelectedGroup');

      final errors = <RetryKeyShareError>[
        const InvalidSelectedGroupLength(),
        const SelectedGroupPolicyFailure(UnknownNamedGroup()),
        const SelectedGroupNotSupported(),
        const SelectedGroupAlreadyOffered(),
        const RetriedShareCount(),
        const RetriedGroupMismatch(),
        const FinalServerShare(ServerGroupNotOffered()),
      ];
      for (final error in errors) {
        for (final diagnostic in [error.debugName, '$error']) {
          for (final forbidden in ['001d', '0x1d', '66', '36', '32']) {
            expect(diagnostic.contains(forbidden), isFalse);
          }
        }
      }
    });
  });
}
