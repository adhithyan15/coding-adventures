/// Behavioral mirrors of the Rust `tls13_key_share` test
/// suite: each `test` below matches one `#[test]` in
/// `tests/tls13_key_share.rs`.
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

Uint8List _encodedClientShares() {
  final policy = _policy();
  final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
  final p256 = validateClientKeyShare(policy, 0x0017, _p256Key);
  final output = Uint8List.fromList(List<int>.filled(107, 0xa5));
  final encoded = encodeClientKeyShares([x25519, p256], output);
  return Uint8List.fromList(encoded.asBytes);
}

void main() {
  group('mirrors', () {
    test('validates encodes and decodes client shares in order', () {
      final policy = _policy();
      final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final p256 = validateClientKeyShare(policy, 0x0017, _p256Key);
      expect('$x25519', 'ClientKeyShareEntry');

      final output = Uint8List.fromList(List<int>.filled(111, 0xa5));
      final encoded = encodeClientKeyShares([x25519, p256], output);
      expect(encoded.asBytes.length, 107);
      expect(
        encoded.asBytes.sublist(0, 6),
        [0x00, 0x69, 0x00, 0x1d, 0x00, 0x20],
      );
      expect(encoded.asBytes.sublist(6, 38), _x25519Key);
      expect(
        encoded.asBytes.sublist(38, 42),
        [0x00, 0x17, 0x00, 0x41],
      );
      expect(encoded.asBytes.sublist(42), _p256Key);
      expect('$encoded', 'EncodedClientKeyShares');
      expect(output.sublist(107), [0xa5, 0xa5, 0xa5, 0xa5]);

      final decoded = decodeClientKeyShares(
        Uint8List.fromList(output.sublist(0, 107)),
        policy,
        KeyShareLimits(maxKeyShareEntries),
      );
      expect(decoded.extensionData, output.sublist(0, 107));
      expect(decoded.length, 2);
      expect(decoded.isEmpty, isFalse);
      final entries = decoded.entries.toList();
      expect(
        entries[0].selectedGroup.parameters.group,
        NamedGroup.x25519,
      );
      expect(entries[0].keyExchange, _x25519Key);
      expect(
        entries[1].selectedGroup.parameters.group,
        NamedGroup.secp256r1,
      );
      expect(entries[1].keyExchange, _p256Key);
      expect('$decoded', 'DecodedClientKeyShares { entry_count: 2 }');
    });

    test('empty client vector round trips for retry group selection', () {
      final policy = _policy();
      final tooSmall = Uint8List.fromList([0xa5]);
      try {
        encodeClientKeyShares([], tooSmall);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const OutputTooSmall());
      }
      expect(tooSmall, [0xa5]);

      final output = Uint8List.fromList(List<int>.filled(4, 0xa5));
      final encoded = encodeClientKeyShares([], output);
      expect(encoded.asBytes, [0x00, 0x00]);
      expect(output.sublist(2), [0xa5, 0xa5]);

      final decoded = decodeClientKeyShares(
        Uint8List.fromList(output.sublist(0, 2)),
        policy,
        KeyShareLimits(maxKeyShareEntries),
      );
      expect(decoded.extensionData, [0x00, 0x00]);
      expect(decoded.length, 0);
      expect(decoded.isEmpty, isTrue);
      expect(decoded.entries.length, 0);
      expect('$decoded', 'DecodedClientKeyShares { entry_count: 0 }');

      final unsolicitedServer = Uint8List(36);
      unsolicitedServer.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
      try {
        decodeServerKeyShare(unsolicitedServer, policy, decoded);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const ServerGroupNotOffered());
      }
    });

    test('server selection is bound to the exact client offer', () {
      final policy = _policy();
      final offeredBytes = _encodedClientShares();
      final offered = decodeClientKeyShares(
        offeredBytes,
        policy,
        KeyShareLimits(2),
      );
      final server = Uint8List(36);
      server.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
      server.setRange(4, 36, List<int>.filled(32, 0x7e));

      final selected = decodeServerKeyShare(server, policy, offered);
      expect(
        selected.selectedGroup.parameters.group,
        NamedGroup.x25519,
      );
      expect(selected.keyExchange, List<int>.filled(32, 0x7e));
      expect(identical(selected.offeredClientShares, offered), isTrue);
      expect(
        identical(
          selected.offeredClientShares.extensionData,
          offered.extensionData,
        ),
        isTrue,
      );
      expect('$selected', 'DecodedServerKeyShare');
    });

    test('policy rejects unknown disallowed and wrong length shares', () {
      final x25519Only = NamedGroupPolicy([NamedGroup.x25519]);
      try {
        validateClientKeyShare(x25519Only, 0x0a0a, _x25519Key);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.kind,
          const NamedGroupPolicyFailure(UnknownNamedGroup()),
        );
      }
      try {
        validateClientKeyShare(x25519Only, 0x0017, _p256Key);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.kind,
          const NamedGroupPolicyFailure(DisallowedNamedGroup()),
        );
      }
      try {
        validateClientKeyShare(
          x25519Only,
          0x001d,
          Uint8List.fromList(_x25519Key.sublist(0, 31)),
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(
          error.kind,
          const NamedGroupPolicyFailure(InvalidKeyExchangeLength()),
        );
      }
    });

    test('client encoder rejects duplicate and small output atomically', () {
      final policy = _policy();
      final output = Uint8List.fromList(List<int>.filled(106, 0xa5));
      final first = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final second = validateClientKeyShare(policy, 0x001d, _x25519Key);
      try {
        encodeClientKeyShares([first, second], output);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const DuplicateNamedGroupShare());
      }
      final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final p256 = validateClientKeyShare(policy, 0x0017, _p256Key);
      try {
        encodeClientKeyShares([x25519, p256], output);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const OutputTooSmall());
      }
      expect(output, List<int>.filled(106, 0xa5));
    });

    test('client decoder rejects vector and entry framing failures', () {
      final policy = _policy();
      final limits = KeyShareLimits(2);
      final cases = <List<int>, KeyShareErrorKind>{
        []: const TruncatedClientVectorLength(),
        [0x00]: const TruncatedClientVectorLength(),
        [0x00, 0x01]: const ClientVectorLengthMismatch(),
        [0x00, 0x01, 0x00]: const TruncatedEntryHeader(),
        [0x00, 0x04, 0x00, 0x1d, 0x00, 0x20]: const KeyExchangeLengthMismatch(),
      };
      cases.forEach((input, expected) {
        try {
          decodeClientKeyShares(Uint8List.fromList(input), policy, limits);
          fail('expected an error for $input');
        } on KeyShareError catch (error) {
          expect(error.kind, expected);
        }
      });
    });

    test('client decoder enforces entry ceiling and duplicate groups', () {
      final policy = _policy();
      final encoded = _encodedClientShares();
      try {
        decodeClientKeyShares(encoded, policy, KeyShareLimits(1));
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const TooManyClientShares());
      }

      final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final one = Uint8List(38);
      encodeClientKeyShares([x25519], one);
      final duplicate = Uint8List(74);
      duplicate.setRange(0, 2, [0, 72]);
      duplicate.setRange(2, 38, one.sublist(2));
      duplicate.setRange(38, 74, one.sublist(2));
      try {
        decodeClientKeyShares(duplicate, policy, KeyShareLimits(2));
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const DuplicateNamedGroupShare());
      }
    });

    test('server decoder rejects unoffered and malformed entries', () {
      final policy = _policy();
      final x25519 = validateClientKeyShare(policy, 0x001d, _x25519Key);
      final client = Uint8List(38);
      encodeClientKeyShares([x25519], client);
      final offered = decodeClientKeyShares(client, policy, KeyShareLimits(2));

      try {
        decodeServerKeyShare(
          Uint8List.fromList([0x00, 0x1d, 0x00]),
          policy,
          offered,
        );
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const TruncatedEntryHeader());
      }
      final trailing = Uint8List(37);
      trailing.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
      try {
        decodeServerKeyShare(trailing, policy, offered);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const KeyExchangeLengthMismatch());
      }
      final p256 = Uint8List(69);
      p256.setRange(0, 4, [0x00, 0x17, 0x00, 0x41]);
      p256.setRange(4, 69, _p256Key);
      try {
        decodeServerKeyShare(p256, policy, offered);
        fail('expected an error');
      } on KeyShareError catch (error) {
        expect(error.kind, const ServerGroupNotOffered());
      }
    });

    test('limits and errors are redacted', () {
      try {
        KeyShareLimits(0);
        fail('expected an error');
      } on KeyShareLimitsError catch (zero) {
        expect(
          zero.kind,
          KeyShareLimitsErrorKind.zeroMaximumEntries,
        );
        try {
          KeyShareLimits(maxKeyShareEntries + 1);
          fail('expected an error');
        } on KeyShareLimitsError catch (tooLarge) {
          expect(
            tooLarge.kind,
            KeyShareLimitsErrorKind.maximumEntriesTooLarge,
          );
          expect(KeyShareLimits(2).maximumEntries, 2);

          final error = _validateFails(
            NamedGroupPolicy([NamedGroup.x25519]),
            0xbeef,
          );
          for (final rendered in [
            zero.debugName,
            '$zero',
            tooLarge.debugName,
            '$tooLarge',
            error.debugName,
            '$error',
          ]) {
            expect(rendered.contains('beef'), isFalse);
            expect(rendered.contains('0x7d'), isFalse);
            expect(rendered.contains('125'), isFalse);
          }
        }
      }
    });
  });
}

KeyShareError _validateFails(NamedGroupPolicy policy, int wire) {
  try {
    validateClientKeyShare(
      policy,
      wire,
      Uint8List.fromList(List<int>.filled(32, 0x7d)),
    );
    fail('expected an error');
  } on KeyShareError catch (error) {
    return error;
  }
}
