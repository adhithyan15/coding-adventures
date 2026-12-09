/// Property tests for
/// `coding_adventures_x509_ip_name_constraint_policy`, using
/// the in-lane `pbt` package: mask validity, subnet
/// membership, evaluation order, and determinism — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_ip_name_constraint_policy/x509_ip_name_constraint_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _mask(int width, int prefixBits) {
  final mask = List.filled(width, 0);
  for (var bit = 0; bit < prefixBits; bit++) {
    mask[bit ~/ 8] |= 0x80 >> (bit % 8);
  }
  return Uint8List.fromList(mask);
}

bool _matches(Uint8List presented, Uint8List address, Uint8List mask) {
  if (presented.length != address.length) {
    return false;
  }
  for (var i = 0; i < presented.length; i++) {
    if (presented[i] & mask[i] != address[i] & mask[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('cidr membership matches the bit model', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(32)),
        Gen.bytes(4, 4),
        Gen.bytes(4, 4),
      );
      _check(
        'membership',
        checkProperty<(BigInt, Uint8List, Uint8List)>(
          _b(12801),
          PbtOptions(numTests: 400, seed: _b(12801)),
          (rng) => gen.sample(rng),
          (t) {
            final prefix = t.$1.toInt();
            final mask = _mask(4, prefix);
            final base = t.$2;
            // Canonicalize the base under the mask.
            final network = Uint8List.fromList(
                [for (var i = 0; i < 4; i++) base[i] & mask[i]]);
            final constraint = Uint8List.fromList([...network, ...mask]);
            final presented = t.$3;
            final expected = _matches(presented, network, mask);
            try {
              evaluateIpNameConstraints([constraint], [], [presented]);
              return expected;
            } on IpNameConstraintError catch (e) {
              return !expected &&
                  e.kind == const PresentedAddressNotPermitted() &&
                  e.itemIndex == 0;
            }
          },
        ),
      );
    });

    test('exclusion wins over permission', () {
      final gen = Gen.tuple2(Gen.bytes(4, 4), Gen.bytes(4, 4));
      _check(
        'exclusion-precedence',
        checkProperty<(Uint8List, Uint8List)>(
          _b(12802),
          PbtOptions(numTests: 300, seed: _b(12802)),
          (rng) => gen.sample(rng),
          (t) {
            final permitted = Uint8List.fromList([0, 0, 0, 0, 0, 0, 0, 0]);
            final excluded = Uint8List.fromList([...t.$1, 255, 255, 255, 255]);
            try {
              evaluateIpNameConstraints([permitted], [excluded], [t.$2]);
              return _matches(
                      t.$2, t.$1, Uint8List.fromList([255, 255, 255, 255])) ==
                  false;
            } on IpNameConstraintError catch (e) {
              // The only reachable failure excludes exactly the
              // matching address.
              return e.kind == const PresentedAddressExcluded() &&
                  e.itemIndex == 0 &&
                  _matches(
                      t.$2, t.$1, Uint8List.fromList([255, 255, 255, 255]));
            }
          },
        ),
      );
    });

    test('evaluation is deterministic', () {
      final gen = Gen.tuple3(
        Gen.list(0, 4, Gen.bytes(0, 40)),
        Gen.list(0, 4, Gen.bytes(0, 40)),
        Gen.list(0, 4, Gen.bytes(0, 20)),
      );
      _check(
        'determinism',
        // No explicit type argument: nested record type
        // arguments confuse the generic-invocation parser.
        checkProperty(
          _b(12803),
          PbtOptions(numTests: 300, seed: _b(12803)),
          (rng) => gen.sample(rng),
          (t) {
            String run() {
              try {
                final evidence = evaluateIpNameConstraints(t.$1, t.$2, t.$3);
                return 'ok:${evidence.count}:$evidence';
              } on IpNameConstraintError catch (e) {
                return 'err:$e';
              }
            }

            return run() == run();
          },
        ),
      );
    });
  });
}
