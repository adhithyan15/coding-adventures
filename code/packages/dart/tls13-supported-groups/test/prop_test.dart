/// Property tests for `coding_adventures_tls13_supported_groups`,
/// using the in-lane `pbt` package: framing round-trips,
/// indexed access, ceiling enforcement, and rendering stability
/// — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _encode(List<int> groups) {
  final out = Uint8List(2 + groups.length * 2);
  final declared = groups.length * 2;
  out[0] = (declared >> 8) & 0xff;
  out[1] = declared & 0xff;
  for (var i = 0; i < groups.length; i++) {
    out[2 + i * 2] = (groups[i] >> 8) & 0xff;
    out[2 + i * 2 + 1] = groups[i] & 0xff;
  }
  return out;
}

List<int> _collect(NamedGroupList list) {
  final out = <int>[];
  final groups = list.iter();
  while (groups.moveNext()) {
    out.add(groups.current);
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
          _b(11501),
          PbtOptions(numTests: 300, seed: _b(11501)),
          (rng) => gen.sample(rng),
          (ids) {
            final groups = [for (final id in ids) id.toInt()];
            try {
              final list = decodeSupportedGroups(
                  _encode(groups), NamedGroupListLimits(64));
              return _collect(list).toString() == groups.toString() &&
                  list.length == groups.length &&
                  !list.isEmpty;
            } on NamedGroupListError catch (e) {
              return groups.isEmpty && e == const EmptyList();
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
          _b(11502),
          PbtOptions(numTests: 300, seed: _b(11502)),
          (rng) => gen.sample(rng),
          (t) {
            final groups = [for (final id in t.$1) id.toInt()];
            final index = t.$2.toInt();
            final list = decodeSupportedGroups(
                _encode(groups), NamedGroupListLimits(64));
            final expected =
                index >= 0 && index < groups.length ? groups[index] : null;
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
          _b(11503),
          PbtOptions(numTests: 300, seed: _b(11503)),
          (rng) => gen.sample(rng),
          (t) {
            final groups = [for (final id in t.$1) id.toInt()];
            final max = t.$2.toInt();
            try {
              final list = decodeSupportedGroups(
                  _encode(groups), NamedGroupListLimits(max));
              return groups.length <= max && list.length == groups.length;
            } on NamedGroupListError catch (e) {
              if (max <= 0) {
                return e == const InvalidLimit();
              }
              return groups.length > max && e == const TooManyGroups();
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
          _b(11504),
          PbtOptions(numTests: 300, seed: _b(11504)),
          (rng) => gen.sample(rng),
          (t) {
            var same = true;
            for (final ids in [t.$1, t.$2]) {
              final groups = [for (final id in ids) id.toInt()];
              final list = decodeSupportedGroups(
                  _encode(groups), NamedGroupListLimits(64));
              final prior = seen[groups.length];
              if (prior == null) {
                seen[groups.length] = list.toString();
              } else if (prior != list.toString()) {
                same = false;
              }
              final iterPrior = seenIter[groups.length];
              final rendering = list.iter().toString();
              if (iterPrior == null) {
                seenIter[groups.length] = rendering;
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
