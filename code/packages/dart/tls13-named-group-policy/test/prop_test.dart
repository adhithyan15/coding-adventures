/// Property tests for
/// `coding_adventures_tls13_named_group_policy`, using the
/// in-lane `pbt` package: identifier decoding, policy
/// definition, selection binding, and determinism — all with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('wire decoding matches the two known identifiers', () {
      final gen = Gen.integer(_b(-500), _b(70000));
      _check(
        'decoding',
        checkProperty<int>(
          _b(12701),
          PbtOptions(numTests: 400, seed: _b(12701)),
          (rng) => gen.sample(rng).toInt(),
          (wireId) {
            try {
              final group = NamedGroup.fromWireId(wireId);
              return (wireId == 0x0017 && group == NamedGroup.secp256r1) ||
                  (wireId == 0x001d && group == NamedGroup.x25519);
            } on PolicyError catch (e) {
              return wireId != 0x0017 &&
                  wireId != 0x001d &&
                  e == const UnknownNamedGroup();
            }
          },
        ),
      );
    });

    test('definition matches the set model', () {
      final gen = Gen.list(0, 5, Gen.integer(_b(0), _b(1)));
      _check(
        'definition',
        checkProperty<List<BigInt>>(
          _b(12702),
          PbtOptions(numTests: 300, seed: _b(12702)),
          (rng) => gen.sample(rng),
          (bits) {
            final groups = [
              for (final bit in bits)
                bit.toInt() == 0 ? NamedGroup.secp256r1 : NamedGroup.x25519
            ];
            try {
              final policy = NamedGroupPolicy(groups);
              final distinct = groups.toSet();
              return groups.isNotEmpty &&
                  distinct.length == groups.length &&
                  policy.allows(NamedGroup.secp256r1) ==
                      distinct.contains(NamedGroup.secp256r1) &&
                  policy.allows(NamedGroup.x25519) ==
                      distinct.contains(NamedGroup.x25519);
            } on PolicyError catch (e) {
              if (groups.isEmpty) {
                return e == const EmptyPolicy();
              }
              return groups.toSet().length != groups.length &&
                  e == const DuplicateNamedGroup();
            }
          },
        ),
      );
    });

    test('selection and lengths agree end to end', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(0), _b(70000)),
        Gen.integer(_b(0), _b(100)),
      );
      _check(
        'selection',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(12703),
          PbtOptions(numTests: 400, seed: _b(12703)),
          (rng) => gen.sample(rng),
          (t) {
            final only =
                t.$1.toInt() == 0 ? NamedGroup.secp256r1 : NamedGroup.x25519;
            final policy = NamedGroupPolicy([only]);
            final wireId = t.$2.toInt();
            final length = t.$3.toInt();
            try {
              final selected = policy.select(wireId);
              if (selected.parameters.group != only) {
                return false;
              }
              final kx = selected.parameters.keyExchangeLength;
              final ss = selected.parameters.sharedSecretLength;
              var kxOk = true;
              var ssOk = true;
              try {
                selected.validateKeyExchangeLength(length);
              } on PolicyError {
                kxOk = false;
              }
              try {
                selected.validateSharedSecretLength(length);
              } on PolicyError {
                ssOk = false;
              }
              return kxOk == (length == kx) && ssOk == (length == ss);
            } on PolicyError catch (e) {
              if (wireId != only.wireId) {
                // Unknown identifiers fail before authorization.
                return (wireId != 0x0017 && wireId != 0x001d)
                    ? e == const UnknownNamedGroup()
                    : e == const DisallowedNamedGroup();
              }
              return false;
            }
          },
        ),
      );
    });
  });
}
