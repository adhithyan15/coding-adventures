/// Property tests for
/// `coding_adventures_tls13_traffic_secret_update`, using the
/// in-lane `pbt` package: determinism, the length model, and
/// chaining — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_traffic_secret_update/tls13_traffic_secret_update.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

bool _equal(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('updates are deterministic over random secrets', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.bytes(48, 48),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, Uint8List)>(
          _b(13801),
          PbtOptions(numTests: 200, seed: _b(13801)),
          (rng) => gen.sample(rng),
          (t) {
            final algorithm =
                t.$1.toInt() == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
            final secret = HkdfPrk.importExact(
              algorithm,
              t.$2.sublist(0, algorithm.hashLen),
            );
            try {
              Uint8List run() {
                final output = Uint8List(algorithm.hashLen);
                deriveNextTrafficSecret(secret, output);
                return output;
              }

              return _equal(run(), run());
            } finally {
              secret.dispose();
            }
          },
        ),
      );
    });

    test('outputs validate exactly the hash length', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(0), _b(64)),
      );
      _check(
        'length model',
        checkProperty<(BigInt, BigInt)>(
          _b(13802),
          PbtOptions(numTests: 200, seed: _b(13802)),
          (rng) => gen.sample(rng),
          (t) {
            final algorithm =
                t.$1.toInt() == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
            final secret = HkdfPrk.importExact(
              algorithm,
              Uint8List(algorithm.hashLen),
            );
            try {
              final length = t.$2.toInt();
              final output = Uint8List.fromList(
                List.filled(length, 0xa5),
              );
              try {
                deriveNextTrafficSecret(secret, output);
                return length == algorithm.hashLen;
              } on TrafficSecretUpdateError catch (e) {
                return length != algorithm.hashLen &&
                    e == const UpdateOutputLengthMismatch() &&
                    output.every((byte) => byte == 0xa5);
              }
            } finally {
              secret.dispose();
            }
          },
        ),
      );
    });

    test('chains advance deterministically', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(1), _b(4)),
      );
      _check(
        'chaining',
        checkProperty<(BigInt, BigInt)>(
          _b(13803),
          PbtOptions(numTests: 100, seed: _b(13803)),
          (rng) => gen.sample(rng),
          (t) {
            final algorithm =
                t.$1.toInt() == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
            Uint8List chain(Uint8List start) {
              var current = HkdfPrk.importExact(algorithm, start);
              final output = Uint8List(algorithm.hashLen);
              try {
                for (var i = 0; i < t.$2.toInt(); i++) {
                  deriveNextTrafficSecret(current, output);
                  current.dispose();
                  current = HkdfPrk.importExact(
                    algorithm,
                    Uint8List.fromList(output),
                  );
                }
                return Uint8List.fromList(output);
              } finally {
                current.dispose();
              }
            }

            final start = Uint8List.fromList(
              List.generate(algorithm.hashLen, (i) => (i * 7 + 3) & 0xff),
            );
            return _equal(chain(start), chain(start));
          },
        ),
      );
    });
  });
}
