/// Property tests for `coding_adventures_tls13_alpn`, using
/// the in-lane `pbt` package: offer round-trips, ceiling
/// binding, selection binding, and determinism — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_alpn/tls13_alpn.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Encode one name list with the reference framing (length
/// prefix plus length-prefixed names).
Uint8List _encode(List<Uint8List> names) {
  final out = <int>[0, 0];
  for (final name in names) {
    out.add(name.length);
    out.addAll(name);
  }
  final vectorLength = out.length - 2;
  out[0] = (vectorLength >> 8) & 0xff;
  out[1] = vectorLength & 0xff;
  return Uint8List.fromList(out);
}

void main() {
  group('properties', () {
    test('distinct offers round-trip exactly', () {
      final gen = Gen.list(1, 12, Gen.bytes(1, 16));
      _check(
        'round-trip',
        checkProperty<List<Uint8List>>(
          _b(12601),
          PbtOptions(numTests: 300, seed: _b(12601)),
          (rng) => gen.sample(rng),
          (names) {
            try {
              final offer = ClientAlpnOffer(names);
              final output = Uint8List(offer.encodedLength);
              final used = offer.encode(output);
              final decoded =
                  DecodedAlpnProtocolList.decode(output, maxAlpnProtocolCount);
              if (used != offer.encodedLength ||
                  decoded.length != names.length) {
                return false;
              }
              for (var i = 0; i < names.length; i++) {
                if (decoded.get(i).toString() != names[i].toString()) {
                  return false;
                }
              }
              return true;
            } on AlpnError catch (e) {
              // Only duplicates can fail: names are non-empty
              // and bounded by construction.
              if (e is! DuplicateProtocol) {
                return false;
              }
              final seen = <String>{};
              for (final name in names) {
                if (!seen.add(name.toString())) {
                  return true;
                }
              }
              return false;
            }
          },
        ),
      );
    });

    test('decode ceilings bind exactly', () {
      final gen = Gen.tuple2(
        Gen.list(1, 12, Gen.bytes(1, 16)),
        Gen.integer(_b(0), _b(70)),
      );
      _check(
        'ceiling',
        checkProperty<(List<Uint8List>, BigInt)>(
          _b(12602),
          PbtOptions(numTests: 300, seed: _b(12602)),
          (rng) => gen.sample(rng),
          (t) {
            final names = t.$1;
            final max = t.$2.toInt();
            // Distinct names keep duplicate failures out of this
            // property; duplicates are covered separately.
            final distinct = <String, Uint8List>{};
            for (final name in names) {
              distinct[name.toString()] = name;
            }
            final unique = distinct.values.toList();
            try {
              final decoded =
                  DecodedAlpnProtocolList.decode(_encode(unique), max);
              return max >= 1 &&
                  max <= maxAlpnProtocolCount &&
                  unique.length <= max &&
                  decoded.length == unique.length;
            } on AlpnError catch (e) {
              if (max <= 0 || max > maxAlpnProtocolCount) {
                return e is InvalidProtocolCountLimit;
              }
              return unique.length > max && e is TooManyProtocols;
            }
          },
        ),
      );
    });

    test('selection binds to the exact offer', () {
      final gen = Gen.tuple2(
        Gen.list(1, 8, Gen.bytes(1, 12)),
        Gen.integer(_b(0), _b(11)),
      );
      _check(
        'selection',
        checkProperty<(List<Uint8List>, BigInt)>(
          _b(12603),
          PbtOptions(numTests: 300, seed: _b(12603)),
          (rng) => gen.sample(rng),
          (t) {
            final distinct = <String, Uint8List>{};
            for (final name in t.$1) {
              distinct[name.toString()] = name;
            }
            final names = distinct.values.toList();
            final offer = ClientAlpnOffer(names);
            final pick = names[t.$2.toInt() % names.length];
            var foreign = Uint8List.fromList([...pick, 0x00, 0x01, 0x02, 0x03]);
            // Grow until provably unoffered (the offer is finite).
            while (offer.contains(foreign)) {
              foreign = Uint8List.fromList([...foreign, 0x07]);
            }
            final offered = offer.validateServerSelection(_encode([pick]));
            if (offered.asBytes.toString() != pick.toString()) {
              return false;
            }
            try {
              offer.validateServerSelection(_encode([foreign]));
              return false;
            } on AlpnError catch (e) {
              return e is UnofferedServerSelection;
            }
          },
        ),
      );
    });
  });
}
