/// Property tests for `coding_adventures_tls13_key_share_retry`
/// over the in-lane `pbt` package: a selection model and a
/// full-transition model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

NamedGroupPolicy _policy() => NamedGroupPolicy([
      NamedGroup.x25519,
      NamedGroup.secp256r1,
    ]);

Uint8List _supportedBytes(List<int> wires) => Uint8List.fromList([
      ((wires.length * 2) >> 8) & 0xff,
      (wires.length * 2) & 0xff,
      for (final w in wires) ...[(w >> 8) & 0xff, w & 0xff],
    ]);

Uint8List _sharesBytes(List<int> wires) {
  final body = <int>[];
  for (final w in wires) {
    final keyLength = w == 0x001d ? 32 : 65;
    body.addAll([
      (w >> 8) & 0xff,
      w & 0xff,
      (keyLength >> 8) & 0xff,
      keyLength & 0xff,
      ...List<int>.filled(keyLength, w & 0xff),
    ]);
  }
  return Uint8List.fromList([
    (body.length >> 8) & 0xff,
    body.length & 0xff,
    ...body,
  ]);
}

void main() {
  group('properties', () {
    test('selection model over retry inputs', () {
      // ((retryLen, wireIdx, supportedMask), initialMask).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(1), _b(3)),
        ),
        Gen.integer(_b(0), _b(3)),
      );
      const wires = [0x001d, 0x0017, 0x0a0a];
      _check(
        'selection model',
        checkProperty<((BigInt, BigInt, BigInt), BigInt)>(
          _b(16701),
          PbtOptions(numTests: 400, seed: _b(16701)),
          (rng) => gen.sample(rng),
          (t) {
            final retryLength = t.$1.$1.toInt();
            final wire = wires[t.$1.$2.toInt() % wires.length];
            List<int> mask(int bits) => [
                  if (bits & 1 == 1) 0x001d,
                  if (bits & 2 == 2) 0x0017,
                ];
            final supported = mask(t.$1.$3.toInt());
            final initial = mask(t.$2.toInt());

            final retryBytes = Uint8List.fromList(
              [(wire >> 8) & 0xff, wire & 0xff].sublist(
                0,
                retryLength > 2 ? 2 : retryLength,
              ),
            );
            // retryLength 3 also yields length 2 (valid
            // framing, exercising the content checks).
            String expected;
            if (retryLength != 2 && retryLength != 3) {
              expected = 'InvalidSelectedGroupLength';
            } else if (wire == 0x0a0a) {
              expected = 'NamedGroupPolicy(UnknownNamedGroup)';
            } else if (!supported.contains(wire)) {
              expected = 'SelectedGroupNotSupported';
            } else if (initial.contains(wire)) {
              expected = 'SelectedGroupAlreadyOffered';
            } else {
              expected = 'ok';
            }

            String outcome;
            try {
              bindRetrySelectedGroup(
                retryBytes,
                _policy(),
                decodeSupportedGroups(
                  _supportedBytes(supported),
                  NamedGroupListLimits(2),
                ),
                decodeClientKeyShares(
                  _sharesBytes(initial),
                  _policy(),
                  KeyShareLimits(2),
                ),
              );
              outcome = 'ok';
            } on RetryKeyShareError catch (error) {
              outcome = error.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('transition model over retried and final shares', () {
      // ((retriedMask, serverWire), serverShort).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(2)),
        ),
        Gen.integer(_b(0), _b(1)),
      );
      const wires = [0x001d, 0x0017, 0x0a0a];
      _check(
        'transition model',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(16702),
          PbtOptions(numTests: 300, seed: _b(16702)),
          (rng) => gen.sample(rng),
          (t) {
            List<int> mask(int bits) => [
                  if (bits & 1 == 1) 0x001d,
                  if (bits & 2 == 2) 0x0017,
                ];
            final retried = mask(t.$1.$1.toInt());
            final serverWire = wires[t.$1.$2.toInt() % wires.length];
            final serverShort = t.$2.toInt() == 1;

            final policy = _policy();
            final selection = bindRetrySelectedGroup(
              Uint8List.fromList([0x00, 0x1d]),
              policy,
              decodeSupportedGroups(
                _supportedBytes([0x001d, 0x0017]),
                NamedGroupListLimits(2),
              ),
              decodeClientKeyShares(
                _sharesBytes([]),
                policy,
                KeyShareLimits(2),
              ),
            );
            String expected;
            if (retried.length != 1) {
              expected = 'RetriedShareCount';
            } else if (retried[0] != 0x001d) {
              expected = 'RetriedGroupMismatch';
            } else {
              final shortBy = serverShort ? 1 : 0;
              if (shortBy > 0) {
                expected = 'FinalServerShare(KeyExchangeLengthMismatch)';
              } else if (serverWire == 0x0a0a) {
                expected =
                    'FinalServerShare(NamedGroupPolicy(UnknownNamedGroup))';
              } else if (serverWire != 0x001d) {
                expected = 'FinalServerShare(ServerGroupNotOffered)';
              } else {
                expected = 'ok';
              }
            }

            String outcome;
            try {
              final transition = bindRetriedClientKeyShare(
                selection,
                decodeClientKeyShares(
                  _sharesBytes(retried),
                  policy,
                  KeyShareLimits(2),
                ),
              );
              final keyLength = serverWire == 0x0017 ? 65 : 32;
              final body = [
                (serverWire >> 8) & 0xff,
                serverWire & 0xff,
                (keyLength >> 8) & 0xff,
                keyLength & 0xff,
                ...List<int>.filled(keyLength - (serverShort ? 1 : 0), 0x53),
              ];
              try {
                bindRetryServerKeyShare(
                  transition,
                  Uint8List.fromList(body),
                  policy,
                );
                outcome = 'ok';
              } on RetryKeyShareError catch (error) {
                outcome = error.debugName;
              }
            } on RetryKeyShareError catch (error) {
              outcome = error.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}
