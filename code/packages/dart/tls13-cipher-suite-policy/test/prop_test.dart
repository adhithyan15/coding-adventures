/// Property tests for
/// `coding_adventures_tls13_cipher_suite_policy`, using the
/// in-lane `pbt` package: entry bounds, policy membership,
/// wire round-trips, and limit passthrough — all with fixed
/// seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Boundary-clustered u64-ish limits: zero, one, the AES
/// ceiling and its neighbors, large values, and u64::MAX.
Gen<BigInt> _limitGen() => Gen((rng) {
      final pick = Gen.integer(_b(0), _b(9)).sample(rng).toInt();
      final raw = Gen.integer(_b(0), _b((1 << 24) + 2)).sample(rng);
      return [
        BigInt.zero,
        BigInt.one,
        aesGcmMaxRecordsPerKey - BigInt.one,
        aesGcmMaxRecordsPerKey,
        aesGcmMaxRecordsPerKey + BigInt.one,
        raw,
        raw * BigInt.from(1 << 40),
        BigInt.parse('18446744073709551614'),
        BigInt.parse('18446744073709551615'),
        BigInt.parse('18446744073709551616'),
      ][pick];
    });

Gen<CipherSuite> _suiteGen() => Gen(
      (rng) =>
          CipherSuite.values[Gen.integer(_b(0), _b(2)).sample(rng).toInt()],
    );

void main() {
  group('properties', () {
    test('entries accept exactly 1 through the suite maximum', () {
      final gen = Gen.tuple2(_suiteGen(), _limitGen());
      _check(
        'entry bounds',
        checkProperty<(CipherSuite, BigInt)>(
          _b(13201),
          PbtOptions(numTests: 400, seed: _b(13201)),
          (rng) => gen.sample(rng),
          (t) {
            final max = t.$1.parameters.maximumRecordsPerKey;
            final valid = t.$2 > BigInt.zero && t.$2 <= max;
            try {
              final entry = CipherSuitePolicyEntry(t.$1, t.$2);
              return valid && entry.suite == t.$1 && entry.recordLimit == t.$2;
            } on PolicyError catch (error) {
              if (valid) {
                return false;
              }
              return error ==
                  (t.$2 <= BigInt.zero
                      ? PolicyError.invalidRecordLimit
                      : PolicyError.recordLimitExceeded);
            }
          },
        ),
      );
    });

    test('policies admit exactly distinct nonempty suites', () {
      final gen = Gen.tuple2(
        Gen.list(0, 5, Gen.integer(_b(0), _b(2))),
        Gen.list(0, 5, _limitGen()),
      );
      _check(
        'policy membership',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          _b(13202),
          PbtOptions(numTests: 400, seed: _b(13202)),
          (rng) => gen.sample(rng),
          (t) {
            // Pair suite indexes with limits (shortest length wins).
            final n = t.$1.length < t.$2.length ? t.$1.length : t.$2.length;
            // All limits must be valid for the membership model;
            // invalid limits fail at entry construction instead.
            final entries = <CipherSuitePolicyEntry>[];
            for (var i = 0; i < n; i++) {
              final suite = CipherSuite.values[t.$1[i].toInt()];
              try {
                entries.add(CipherSuitePolicyEntry(suite, t.$2[i]));
              } on PolicyError {
                return true; // Entry failure, not a policy verdict.
              }
            }
            final suites = entries.map((e) => e.suite).toSet();
            final distinct = suites.length == entries.length;
            try {
              final policy = CipherSuitePolicy(entries);
              if (!distinct || entries.isEmpty) {
                return false;
              }
              for (final suite in CipherSuite.values) {
                if (policy.allows(suite) != suites.contains(suite)) {
                  return false;
                }
              }
              return true;
            } on PolicyError catch (error) {
              if (entries.isEmpty) {
                return error == PolicyError.emptyPolicy;
              }
              return !distinct && error == PolicyError.duplicateCipherSuite;
            }
          },
        ),
      );
    });

    test('wire ids round-trip through every suite', () {
      _check(
        'wire round-trip',
        checkProperty<CipherSuite>(
          _b(13203),
          PbtOptions(numTests: 400, seed: _b(13203)),
          (rng) => _suiteGen().sample(rng),
          (suite) => CipherSuite.fromWireId(suite.wireId) == suite,
        ),
      );
    });

    test('selection passes the entry limit through', () {
      final gen = Gen.tuple2(_suiteGen(), _limitGen());
      _check(
        'limit passthrough',
        checkProperty<(CipherSuite, BigInt)>(
          _b(13204),
          PbtOptions(numTests: 400, seed: _b(13204)),
          (rng) => gen.sample(rng),
          (t) {
            final max = t.$1.parameters.maximumRecordsPerKey;
            if (t.$2 <= BigInt.zero || t.$2 > max) {
              return true; // Entry failure, covered elsewhere.
            }
            final policy = CipherSuitePolicy(
              [CipherSuitePolicyEntry(t.$1, t.$2)],
            );
            for (final suite in CipherSuite.values) {
              try {
                final selected = policy.select(suite.wireId);
                if (suite != t.$1 ||
                    selected.recordLimit != t.$2 ||
                    selected.parameters != t.$1.parameters) {
                  return false;
                }
              } on PolicyError catch (error) {
                if (suite == t.$1 ||
                    error != PolicyError.disallowedCipherSuite) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
