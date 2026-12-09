/// Property tests for
/// `coding_adventures_tls13_signature_scheme_list`, using the
/// in-lane `pbt` package: framing round-trips, indexed access,
/// ceiling enforcement, and rendering stability — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_signature_scheme_list/tls13_signature_scheme_list.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _encode(List<int> schemes) {
  final out = Uint8List(2 + schemes.length * 2);
  final declared = schemes.length * 2;
  out[0] = (declared >> 8) & 0xff;
  out[1] = declared & 0xff;
  for (var i = 0; i < schemes.length; i++) {
    out[2 + i * 2] = (schemes[i] >> 8) & 0xff;
    out[2 + i * 2 + 1] = schemes[i] & 0xff;
  }
  return out;
}

List<int> _collect(SignatureSchemeList list) {
  final out = <int>[];
  final schemes = list.iter();
  while (schemes.moveNext()) {
    out.add(schemes.current);
  }
  return out;
}

void main() {
  group('properties', () {
    test('framing round-trips ordered identifiers', () {
      final gen = Gen.list(0, 64, Gen.integer(_b(0), _b(65535)));
      _check(
        'round-trip',
        checkProperty<List<BigInt>>(
          _b(11401),
          PbtOptions(numTests: 300, seed: _b(11401)),
          (rng) => gen.sample(rng),
          (ids) {
            final schemes = [for (final id in ids) id.toInt()];
            try {
              final list = decodeSignatureSchemeList(
                  _encode(schemes), SignatureSchemeListLimits(64));
              return _collect(list).toString() == schemes.toString() &&
                  list.length == schemes.length &&
                  !list.isEmpty;
            } on SignatureSchemeListError catch (e) {
              return schemes.isEmpty && e == const EmptyList();
            }
          },
        ),
      );
    });

    test('indexed access agrees with the decoded order', () {
      final gen = Gen.tuple2(
        Gen.list(1, 64, Gen.integer(_b(0), _b(65535))),
        Gen.integer(_b(-4), _b(70)),
      );
      _check(
        'get-agrees',
        checkProperty<(List<BigInt>, BigInt)>(
          _b(11402),
          PbtOptions(numTests: 300, seed: _b(11402)),
          (rng) => gen.sample(rng),
          (t) {
            final schemes = [for (final id in t.$1) id.toInt()];
            final index = t.$2.toInt();
            final list = decodeSignatureSchemeList(
                _encode(schemes), SignatureSchemeListLimits(64));
            final expected =
                index >= 0 && index < schemes.length ? schemes[index] : null;
            return list.get(index) == expected;
          },
        ),
      );
    });

    test('the ceiling binds exactly at the boundary', () {
      final gen = Gen.tuple2(
        Gen.list(1, 64, Gen.integer(_b(0), _b(65535))),
        Gen.integer(_b(0), _b(70)),
      );
      _check(
        'ceiling',
        checkProperty<(List<BigInt>, BigInt)>(
          _b(11403),
          PbtOptions(numTests: 300, seed: _b(11403)),
          (rng) => gen.sample(rng),
          (t) {
            final schemes = [for (final id in t.$1) id.toInt()];
            final max = t.$2.toInt();
            try {
              final list = decodeSignatureSchemeList(
                  _encode(schemes), SignatureSchemeListLimits(max));
              return schemes.length <= max && list.length == schemes.length;
            } on SignatureSchemeListError catch (e) {
              if (max <= 0) {
                return e == const InvalidLimit();
              }
              return schemes.length > max && e == const TooManySchemes();
            }
          },
        ),
      );
    });

    test('same-count lists render identically', () {
      final gen = Gen.tuple2(
        Gen.list(1, 32, Gen.integer(_b(0), _b(65535))),
        Gen.list(1, 32, Gen.integer(_b(0), _b(65535))),
      );
      final seen = <int, String>{};
      final seenIter = <int, String>{};
      var compared = 0;
      _check(
        'redaction',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          _b(11404),
          PbtOptions(numTests: 300, seed: _b(11404)),
          (rng) => gen.sample(rng),
          (t) {
            var same = true;
            for (final ids in [t.$1, t.$2]) {
              final schemes = [for (final id in ids) id.toInt()];
              final list = decodeSignatureSchemeList(
                  _encode(schemes), SignatureSchemeListLimits(64));
              final prior = seen[schemes.length];
              if (prior == null) {
                seen[schemes.length] = list.toString();
              } else if (prior != list.toString()) {
                same = false;
              }
              final iterPrior = seenIter[schemes.length];
              final rendering = list.iter().toString();
              if (iterPrior == null) {
                seenIter[schemes.length] = rendering;
              } else if (iterPrior != rendering) {
                same = false;
              } else {
                compared++;
              }
            }
            return same;
          },
        ),
      );
      expect(compared, greaterThan(0));
    });
  });
}
