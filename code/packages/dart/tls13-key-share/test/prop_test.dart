/// Property tests for `coding_adventures_tls13_key_share`
/// over the in-lane `pbt` package: an encode/decode
/// round-trip and a framing model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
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

void main() {
  group('properties', () {
    test('encode decode round trip over group subsets', () {
      // ((mask, seed), cap).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(999)),
        ),
        Gen.integer(_b(0), _b(120)),
      );
      _check(
        'round trip',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(16601),
          PbtOptions(numTests: 300, seed: _b(16601)),
          (rng) => gen.sample(rng),
          (t) {
            final mask = t.$1.$1.toInt();
            var state = t.$1.$2.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final groups = [
              if (mask & 1 == 1) 0x001d,
              if (mask & 2 == 2) 0x0017,
            ];
            final keys = <int, Uint8List>{
              for (final wire in groups)
                wire: Uint8List.fromList([
                  for (var i = 0, n = wire == 0x001d ? 32 : 65; i < n; i++)
                    next() % 256,
                ]),
            };
            final policy = _policy();
            final entries = [
              for (final wire in groups)
                validateClientKeyShare(policy, wire, keys[wire]!),
            ];
            final cap = t.$2.toInt();
            final output = Uint8List(cap);
            String outcome;
            Uint8List? bytes;
            try {
              final encoded = encodeClientKeyShares(entries, output);
              outcome = 'ok';
              bytes = Uint8List.fromList(encoded.asBytes);
            } on KeyShareError catch (error) {
              outcome = error.kind.debugName;
            }
            final needed =
                2 + groups.fold(0, (a, w) => a + 4 + keys[w]!.length);
            if (cap < needed) return outcome == 'OutputTooSmall';
            if (outcome != 'ok') return false;
            // Decode round trip.
            final decoded = decodeClientKeyShares(
              bytes!,
              policy,
              KeyShareLimits(2),
            );
            if (decoded.length != groups.length) return false;
            final yielded = decoded.entries.toList();
            for (var i = 0; i < groups.length; i++) {
              if (yielded[i].selectedGroup.parameters.group.wireId !=
                  groups[i]) {
                return false;
              }
              if (yielded[i].keyExchange.join(',') !=
                  keys[groups[i]]!.join(',')) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('framing model over hostile bytes', () {
      // ((kind, groupHi), (lenHi, lenLo, tail)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(5)),
          Gen.integer(_b(0), _b(4)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(40)),
          Gen.integer(_b(0), _b(40)),
        ),
      );
      const groupBytes = [
        [0x00, 0x1d],
        [0x00, 0x17],
        [0x0a, 0x0a],
        [0x00, 0x1d],
        [0x00, 0x17],
      ];
      _check(
        'framing model',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(16602),
          PbtOptions(numTests: 400, seed: _b(16602)),
          (rng) => gen.sample(rng),
          (t) {
            final kind = t.$1.$1.toInt();
            final group = groupBytes[t.$1.$2.toInt() % groupBytes.length];
            final keyLength = t.$2.$1.toInt() * 256 + t.$2.$2.toInt();
            final tailLength = t.$2.$3.toInt();

            // One entry followed by tail bytes; the vector
            // length is exact unless kind 5 corrupts it.
            final entry = [
              ...group,
              (keyLength >> 8) & 0xff,
              keyLength & 0xff,
              ...List<int>.filled(tailLength, 0x5a),
            ];
            var declared = entry.length;
            if (kind == 5) declared = (declared + 3) % 100;
            final bytes = Uint8List.fromList([
              (declared >> 8) & 0xff,
              declared & 0xff,
              ...entry,
            ]);
            // Truncate by kind: 0 none, 1 short header, 2 eat
            // key bytes, 3 eat length field, 4 emptyish.
            Uint8List cut;
            if (kind == 0 || kind == 5) {
              cut = bytes;
            } else if (kind == 1) {
              cut = Uint8List.fromList(bytes.sublist(0, 5));
            } else if (kind == 2) {
              cut = Uint8List.fromList(
                bytes.sublist(0, bytes.length > 7 ? 7 : bytes.length),
              );
            } else if (kind == 3) {
              cut = Uint8List.fromList(bytes.sublist(0, 1));
            } else {
              cut = Uint8List(0);
            }

            String outcome;
            try {
              decodeClientKeyShares(cut, _policy(), KeyShareLimits(2));
              outcome = 'ok';
            } on KeyShareError catch (error) {
              outcome = error.kind.debugName;
            }
            // Independent model in reference order.
            String expected;
            if (cut.length < 2) {
              expected = 'TruncatedClientVectorLength';
            } else if (((cut[0] << 8) | cut[1]) != cut.length - 2) {
              expected = 'ClientVectorLengthMismatch';
            } else if (cut.length - 2 < 4) {
              expected = 'TruncatedEntryHeader';
            } else {
              final wire = (cut[2] << 8) | cut[3];
              final keyLen = (cut[4] << 8) | cut[5];
              if (6 + keyLen > cut.length) {
                expected = 'KeyExchangeLengthMismatch';
              } else if (wire != 0x001d && wire != 0x0017) {
                expected = 'NamedGroupPolicy(UnknownNamedGroup)';
              } else {
                final want = wire == 0x001d ? 32 : 65;
                expected = keyLen == want
                    ? 'ok'
                    : 'NamedGroupPolicy(InvalidKeyExchangeLength)';
              }
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}
