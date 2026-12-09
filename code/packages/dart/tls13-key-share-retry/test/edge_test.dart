/// Edge tests for `coding_adventures_tls13_key_share_retry`:
/// aliasing, exact renderings, equality, retention, and
/// check order.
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

void main() {
  group('edges', () {
    test('extension data aliases the retry input', () {
      final policy = _policy();
      final retryBytes = Uint8List.fromList([0x00, 0x1d]);
      final selected = bindRetrySelectedGroup(
        retryBytes,
        policy,
        _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
        _shares(Uint8List.fromList([0x00, 0x00]), policy),
      );
      retryBytes[1] = 0x17;
      expect(selected.extensionData[1], 0x17);
    });

    test('displays pin every variant', () {
      final cases = <RetryKeyShareError, String>{
        const InvalidSelectedGroupLength():
            'invalid HelloRetryRequest selected-group length',
        const SelectedGroupPolicyFailure(UnknownNamedGroup()):
            'HelloRetryRequest selected group failed named-group policy',
        const SelectedGroupNotSupported():
            'HelloRetryRequest selected an unsupported group',
        const SelectedGroupAlreadyOffered():
            'HelloRetryRequest selected a group already offered',
        const RetriedShareCount():
            'retried ClientHello must contain exactly one key share',
        const RetriedGroupMismatch():
            'retried ClientHello key-share group does not match the retry',
        const FinalServerShare(ServerGroupNotOffered()):
            'final ServerHello key share failed retry-offer binding',
      };
      cases.forEach((error, expected) {
        expect('$error', expected);
      });
    });

    test('debug names re-spell every dependency cause', () {
      expect(
        const InvalidSelectedGroupLength().debugName,
        'InvalidSelectedGroupLength',
      );
      expect(
        const SelectedGroupNotSupported().debugName,
        'SelectedGroupNotSupported',
      );
      expect(
        const SelectedGroupAlreadyOffered().debugName,
        'SelectedGroupAlreadyOffered',
      );
      expect(const RetriedShareCount().debugName, 'RetriedShareCount');
      expect(const RetriedGroupMismatch().debugName, 'RetriedGroupMismatch');
      final policyCauses = <PolicyError, String>{
        UnknownNamedGroup(): 'UnknownNamedGroup',
        EmptyPolicy(): 'EmptyPolicy',
        DuplicateNamedGroup(): 'DuplicateNamedGroup',
        DisallowedNamedGroup(): 'DisallowedNamedGroup',
        InvalidKeyExchangeLength(): 'InvalidKeyExchangeLength',
        InvalidSharedSecretLength(): 'InvalidSharedSecretLength',
      };
      policyCauses.forEach((cause, name) {
        expect(
          SelectedGroupPolicyFailure(cause).debugName,
          'NamedGroupPolicy($name)',
        );
      });
      final shareCauses = <KeyShareErrorKind, String>{
        TruncatedClientVectorLength(): 'TruncatedClientVectorLength',
        ClientVectorLengthMismatch(): 'ClientVectorLengthMismatch',
        EmptyClientShareList(): 'EmptyClientShareList',
        TooManyClientShares(): 'TooManyClientShares',
        TruncatedEntryHeader(): 'TruncatedEntryHeader',
        KeyExchangeLengthMismatch(): 'KeyExchangeLengthMismatch',
        DuplicateNamedGroupShare(): 'DuplicateNamedGroup',
        NamedGroupPolicyFailure(UnknownNamedGroup()):
            'NamedGroupPolicy(UnknownNamedGroup)',
        EncodedLengthOverflow(): 'EncodedLengthOverflow',
        OutputTooSmall(): 'OutputTooSmall',
        ServerGroupNotOffered(): 'ServerGroupNotOffered',
      };
      shareCauses.forEach((cause, name) {
        expect(
          FinalServerShare(cause).debugName,
          'FinalServerShare($name)',
        );
      });
    });

    test('errors compare by value', () {
      expect(
        const InvalidSelectedGroupLength(),
        const InvalidSelectedGroupLength(),
      );
      expect(
        const InvalidSelectedGroupLength().hashCode,
        const InvalidSelectedGroupLength().hashCode,
      );
      expect(
        const InvalidSelectedGroupLength() == const SelectedGroupNotSupported(),
        isFalse,
      );
      expect(const InvalidSelectedGroupLength() == 'nope', isFalse);
      expect(
        const SelectedGroupPolicyFailure(UnknownNamedGroup()),
        const SelectedGroupPolicyFailure(UnknownNamedGroup()),
      );
      expect(
        const SelectedGroupPolicyFailure(UnknownNamedGroup()) ==
            const SelectedGroupPolicyFailure(EmptyPolicy()),
        isFalse,
      );
      expect(
        const FinalServerShare(ServerGroupNotOffered()),
        const FinalServerShare(ServerGroupNotOffered()),
      );
      expect(
        const FinalServerShare(ServerGroupNotOffered()).hashCode,
        const FinalServerShare(ServerGroupNotOffered()).hashCode,
      );
      expect(
        const FinalServerShare(ServerGroupNotOffered()) ==
            const FinalServerShare(TruncatedEntryHeader()),
        isFalse,
      );
      expect(
        const FinalServerShare(ServerGroupNotOffered()) ==
            const RetriedShareCount(),
        isFalse,
      );
    });

    test('cause accessors retain the dependency failures', () {
      const policy = SelectedGroupPolicyFailure(UnknownNamedGroup());
      expect(identical(policy.cause, const UnknownNamedGroup()), isTrue);
      const share = FinalServerShare(ServerGroupNotOffered());
      expect(
        identical(share.cause, const ServerGroupNotOffered()),
        isTrue,
      );
    });

    test('retained inputs are identical', () {
      final policy = _policy();
      final supported = _supported(
        Uint8List.fromList([0x00, 0x02, 0x00, 0x1d]),
      );
      final initial = _shares(Uint8List.fromList([0x00, 0x00]), policy);
      final retryBytes = Uint8List.fromList([0x00, 0x1d]);
      final selected = bindRetrySelectedGroup(
        retryBytes,
        policy,
        supported,
        initial,
      );
      expect(identical(selected.extensionData, retryBytes), isTrue);
      expect(identical(selected.supportedGroups, supported), isTrue);
      expect(identical(selected.initialClientShares, initial), isTrue);

      final retried = _shares(_oneShare(0x001d, _x25519Key, policy), policy);
      final bound = bindRetriedClientKeyShare(selected, retried);
      expect(identical(bound.selection, selected), isTrue);
      expect(identical(bound.retriedClientShares, retried), isTrue);

      final finalBytes = Uint8List.fromList([
        0x00,
        0x1d,
        0x00,
        0x20,
        ...List<int>.filled(32, 0x53),
      ]);
      final finalBound = bindRetryServerKeyShare(bound, finalBytes, policy);
      expect(identical(finalBound.transition, bound), isTrue);
      expect(
        identical(
          finalBound.serverShare.offeredClientShares,
          bound.retriedClientShares,
        ),
        isTrue,
      );
    });

    test('check order is framing then policy then relations', () {
      final policy = _policy();
      // Framing beats policy.
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x0a]),
          policy,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
          _shares(Uint8List.fromList([0x00, 0x00]), policy),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const InvalidSelectedGroupLength());
      }
      // Policy beats support relations.
      final x25519Only = NamedGroupPolicy([NamedGroup.x25519]);
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x0a, 0x0a]),
          x25519Only,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
          _shares(Uint8List.fromList([0x00, 0x00]), x25519Only),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const SelectedGroupPolicyFailure(UnknownNamedGroup()),
        );
      }
      // Support beats the offered check.
      try {
        bindRetrySelectedGroup(
          Uint8List.fromList([0x00, 0x17]),
          policy,
          _supported(Uint8List.fromList([0x00, 0x02, 0x00, 0x1d])),
          _shares(_oneShare(0x0017, _p256Key, policy), policy),
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(error, const SelectedGroupNotSupported());
      }
    });

    test('final server failures keep their categories', () {
      final policy = _policy();
      final selected = bindRetrySelectedGroup(
        Uint8List.fromList([0x00, 0x1d]),
        policy,
        _supported(Uint8List.fromList([0x00, 0x04, 0x00, 0x1d, 0x00, 0x17])),
        _shares(Uint8List.fromList([0x00, 0x00]), policy),
      );
      final transition = bindRetriedClientKeyShare(
        selected,
        _shares(_oneShare(0x001d, _x25519Key, policy), policy),
      );
      try {
        bindRetryServerKeyShare(
          transition,
          Uint8List.fromList([0x00, 0x1d, 0, 5, 9]),
          policy,
        );
        fail('expected an error');
      } on RetryKeyShareError catch (error) {
        expect(
          error,
          const FinalServerShare(KeyExchangeLengthMismatch()),
        );
      }
    });
  });
}
