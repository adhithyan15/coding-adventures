/// Edge tests for `coding_adventures_tls13_key_share`:
/// aliasing, exact renderings, equality, legacy kinds,
/// boundaries, and check order.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';

final Uint8List _x25519Key = Uint8List.fromList(List<int>.filled(32, 0x42));
final Uint8List _p256Key = Uint8List.fromList(List<int>.filled(65, 0x24));

NamedGroupPolicy _policy() => NamedGroupPolicy([
      NamedGroup.x25519,
      NamedGroup.secp256r1,
    ]);

void main() {
  group('edges', () {
    test('borrowed bytes alias their inputs', () {
      final policy = _policy();
      final key = Uint8List.fromList(List<int>.filled(32, 0x42));
      final entry = validateClientKeyShare(policy, 0x001d, key);
      key[0] = 0x00;
      expect(entry.keyExchange[0], 0x00);

      final output = Uint8List(40);
      final encoded = encodeClientKeyShares([entry], output);
      // Mutation-visibility (not buffer identity, which the VM
      // does not guarantee) proves the borrow aliases output.
      output[2] = 0x00;
      expect(encoded.asBytes[2], 0x00);

      final input = Uint8List.fromList(encoded.asBytes);
      final decoded = decodeClientKeyShares(
        input,
        policy,
        KeyShareLimits(2),
      );
      expect(identical(decoded.extensionData, input), isTrue);
      input[6] = 0x99;
      expect(
        decoded.entries.first.keyExchange[0],
        0x99,
      );
    });

    test('diagnostics render exactly', () {
      expect(
        '${KeyShareLimits(2)}',
        'KeyShareLimits { maximum_entries: 2 }',
      );
      try {
        KeyShareLimits(0);
        fail('expected an error');
      } on KeyShareLimitsError catch (error) {
        expect(
          error.debugName,
          'KeyShareLimitsError { kind: ZeroMaximumEntries }',
        );
        expect(
          '$error',
          'TLS 1.3 key-share limits error ZeroMaximumEntries',
        );
      }
      try {
        validateClientKeyShare(_policy(), 0x001d, Uint8List(31));
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.debugName,
          'KeyShareError { kind: NamedGroupPolicy(InvalidKeyExchangeLength) }',
        );
        expect(
          '$error',
          'TLS 1.3 key-share error NamedGroupPolicy(InvalidKeyExchangeLength)',
        );
      }
      try {
        decodeClientKeyShares(Uint8List(0), _policy(), KeyShareLimits(2));
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.debugName,
          'KeyShareError { kind: TruncatedClientVectorLength }',
        );
        expect(
          '$error',
          'TLS 1.3 key-share error TruncatedClientVectorLength',
        );
      }
    });

    test('debug names cover every kind and cause', () {
      expect(
        KeyShareLimitsErrorKind.zeroMaximumEntries.debugName,
        'ZeroMaximumEntries',
      );
      expect(
        KeyShareLimitsErrorKind.maximumEntriesTooLarge.debugName,
        'MaximumEntriesTooLarge',
      );
      final kinds = <KeyShareErrorKind, String>{
        const TruncatedClientVectorLength(): 'TruncatedClientVectorLength',
        const ClientVectorLengthMismatch(): 'ClientVectorLengthMismatch',
        const EmptyClientShareList(): 'EmptyClientShareList',
        const TooManyClientShares(): 'TooManyClientShares',
        const TruncatedEntryHeader(): 'TruncatedEntryHeader',
        const KeyExchangeLengthMismatch(): 'KeyExchangeLengthMismatch',
        const DuplicateNamedGroupShare(): 'DuplicateNamedGroup',
        const EncodedLengthOverflow(): 'EncodedLengthOverflow',
        const OutputTooSmall(): 'OutputTooSmall',
        const ServerGroupNotOffered(): 'ServerGroupNotOffered',
      };
      kinds.forEach((kind, name) {
        expect(kind.debugName, name);
      });
      final causes = <PolicyError, String>{
        const UnknownNamedGroup(): 'UnknownNamedGroup',
        const EmptyPolicy(): 'EmptyPolicy',
        const DuplicateNamedGroup(): 'DuplicateNamedGroup',
        const DisallowedNamedGroup(): 'DisallowedNamedGroup',
        const InvalidKeyExchangeLength(): 'InvalidKeyExchangeLength',
        const InvalidSharedSecretLength(): 'InvalidSharedSecretLength',
      };
      causes.forEach((cause, name) {
        expect(
          NamedGroupPolicyFailure(cause).debugName,
          'NamedGroupPolicy($name)',
        );
      });
    });

    test('limits kinds and errors compare by value', () {
      expect(KeyShareLimits(2), KeyShareLimits(2));
      expect(KeyShareLimits(2).hashCode, KeyShareLimits(2).hashCode);
      expect(KeyShareLimits(2) == KeyShareLimits(1), isFalse);
      expect(KeyShareLimits(2) == 'nope', isFalse);

      KeyShareLimitsError limitsFails(int max) {
        try {
          KeyShareLimits(max);
          throw StateError('unreachable');
        } on KeyShareLimitsError catch (error) {
          return error;
        }
      }

      expect(limitsFails(0), limitsFails(0));
      expect(limitsFails(0).hashCode, limitsFails(0).hashCode);
      expect(limitsFails(0) == limitsFails(3), isFalse);
      expect(limitsFails(0) == 'nope', isFalse);

      expect(
        const TruncatedClientVectorLength(),
        const TruncatedClientVectorLength(),
      );
      expect(
        const TruncatedClientVectorLength().hashCode,
        const TruncatedClientVectorLength().hashCode,
      );
      expect(
        const TruncatedClientVectorLength() ==
            const ClientVectorLengthMismatch(),
        isFalse,
      );
      expect(const TruncatedClientVectorLength() == 'nope', isFalse);
      expect(
        const NamedGroupPolicyFailure(UnknownNamedGroup()),
        const NamedGroupPolicyFailure(UnknownNamedGroup()),
      );
      expect(
        const NamedGroupPolicyFailure(UnknownNamedGroup()).hashCode,
        const NamedGroupPolicyFailure(UnknownNamedGroup()).hashCode,
      );
      expect(
        const NamedGroupPolicyFailure(UnknownNamedGroup()) ==
            const NamedGroupPolicyFailure(EmptyPolicy()),
        isFalse,
      );

      KeyShareError fails(Uint8List input) {
        try {
          decodeClientKeyShares(input, _policy(), KeyShareLimits(2));
          throw StateError('unreachable');
        } on KeyShareError catch (error) {
          return error;
        }
      }

      expect(fails(Uint8List(0)), fails(Uint8List(0)));
      expect(fails(Uint8List(0)).hashCode, fails(Uint8List(0)).hashCode);
      expect(
        fails(Uint8List(0)) == fails(Uint8List.fromList([0, 1])),
        isFalse,
      );
      expect(fails(Uint8List(0)) == 'nope', isFalse);
    });

    test('limit boundaries admit 1 and 2 only', () {
      expect(KeyShareLimits(1).maximumEntries, 1);
      expect(KeyShareLimits(maxKeyShareEntries).maximumEntries, 2);
      for (final bad in [-1, 0]) {
        try {
          KeyShareLimits(bad);
          fail('expected an error for $bad');
        } on KeyShareLimitsError catch (error) {
          expect(
            error.kind,
            KeyShareLimitsErrorKind.zeroMaximumEntries,
          );
        }
      }
      for (final bad in [3, 1 << 40]) {
        try {
          KeyShareLimits(bad);
          fail('expected an error for $bad');
        } on KeyShareLimitsError catch (error) {
          expect(
            error.kind,
            KeyShareLimitsErrorKind.maximumEntriesTooLarge,
          );
        }
      }
    });

    test('unreachable kinds stay pinned but never emit', () {
      // EmptyClientShareList is legacy-retired and
      // EncodedLengthOverflow needs a >64KiB payload from at
      // most two group-exact entries (at most 138 bytes), so
      // neither can fire; both stay constructible for
      // exhaustiveness and diagnostics.
      const legacy = EmptyClientShareList();
      expect(legacy.debugName, 'EmptyClientShareList');
      expect(legacy, const EmptyClientShareList());
      expect(legacy.hashCode, const EmptyClientShareList().hashCode);
      const overflow = EncodedLengthOverflow();
      expect(overflow.debugName, 'EncodedLengthOverflow');
      expect(overflow, const EncodedLengthOverflow());
      expect(overflow.hashCode, const EncodedLengthOverflow().hashCode);
      // Three valid entries fail on the collection bound, not
      // the length math.
      final policy = _policy();
      final entries = [
        validateClientKeyShare(policy, 0x001d, _x25519Key),
        validateClientKeyShare(policy, 0x0017, _p256Key),
        validateClientKeyShare(policy, 0x001d, _x25519Key),
      ];
      try {
        encodeClientKeyShares(entries, Uint8List(300));
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const TooManyClientShares());
      }
    });

    test('order is collection then capacity then decode order', () {
      final policy = _policy();
      // Duplicate beats a small output.
      final output = Uint8List(10);
      final first = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final second = validateClientKeyShare(policy, 0x001d, _x25519Key);
      try {
        encodeClientKeyShares([first, second], output);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const DuplicateNamedGroupShare());
      }
      expect(output, List<int>.filled(10, 0));

      // The count gate runs before the next entry is read.
      final garbage = Uint8List.fromList([0, 3, 9, 9, 9]);
      try {
        decodeClientKeyShares(garbage, policy, KeyShareLimits(1));
        fail('expected an error');
      } on KeyShareError catch (error) {
        // One entry fits under this ceiling, so framing runs;
        // the ceiling only fires at the second entry.
        expect(error.kind, const TruncatedEntryHeader());
      }
      try {
        decodeClientKeyShares(
          Uint8List.fromList([0, 1, 9]),
          policy,
          KeyShareLimits(1),
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const TruncatedEntryHeader());
      }
    });

    test('vector length is policed before entry framing', () {
      final policy = _policy();
      try {
        decodeClientKeyShares(
          Uint8List.fromList([0, 5, 0]),
          policy,
          KeyShareLimits(2),
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const ClientVectorLengthMismatch());
      }
      // Unknown groups surface the policy failure.
      try {
        decodeClientKeyShares(
          Uint8List.fromList([0, 6, 0x0a, 0x0a, 0, 2, 9, 9]),
          policy,
          KeyShareLimits(2),
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.kind,
          const NamedGroupPolicyFailure(UnknownNamedGroup()),
        );
      }
    });

    test('server order is shape then policy then offer', () {
      final policy = _policy();
      final offered = decodeClientKeyShares(
        Uint8List.fromList([0, 0]),
        policy,
        KeyShareLimits(2),
      );
      // Bad length beats an unknown group.
      try {
        decodeServerKeyShare(
          Uint8List.fromList([0x0a, 0x0a, 0, 5, 9]),
          policy,
          offered,
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const KeyExchangeLengthMismatch());
      }
      // Policy beats the offer check.
      try {
        decodeServerKeyShare(
          Uint8List.fromList([0x0a, 0x0a, 0, 2, 9, 9]),
          policy,
          offered,
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.kind,
          const NamedGroupPolicyFailure(UnknownNamedGroup()),
        );
      }
    });

    test('empty vector clears the tightest ceiling', () {
      // A zero ceiling cannot be constructed, so 1 is the
      // tightest; the loop never runs, so it holds.
      final decoded = decodeClientKeyShares(
        Uint8List.fromList([0, 0]),
        _policy(),
        KeyShareLimits(1),
      );
      expect(decoded.isEmpty, isTrue);
      expect(decoded.length, 0);
    });
  });
}
