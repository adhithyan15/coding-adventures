/// Property tests for `coding_adventures_x509_revocation_policy`,
/// using the in-lane `pbt` package: the decision table,
/// determinism, and rendering stability — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_revocation_policy/x509_revocation_policy.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

String _two(int v) => v.toString().padLeft(2, '0');

/// A UTC day in October 2024: `day` 1..31, `second` selects the
/// time-of-day slot.
X509Time _day(int day, int second) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(Uint8List.fromList([
    0x17,
    13,
    ...'24${_two(10)}${_two(day)}0000${_two(second)}Z'.codeUnits
  ]));
  return decodeX509Time(root);
}

void main() {
  group('properties', () {
    test('verdicts follow the decision table', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(2)),
        Gen.tuple2(Gen.integer(_b(0), _b(1)), Gen.integer(_b(0), _b(1))),
        Gen.tuple3(Gen.integer(_b(1), _b(28)), Gen.integer(_b(1), _b(28)),
            Gen.integer(_b(1), _b(28))),
      );
      _check(
        'decision-table',
        // No explicit type argument: nested record type
        // arguments confuse the generic-invocation parser.
        checkProperty(
          _b(12501),
          PbtOptions(numTests: 400, seed: _b(12501)),
          (rng) => gen.sample(rng),
          (t) {
            final status = X509RevocationStatus.values[t.$1.toInt()];
            final hasThis = t.$2.$1.toInt() == 1;
            final hasNext = t.$2.$2.toInt() == 1;
            final thisDay = t.$3.$1.toInt();
            final nextDay = t.$3.$2.toInt();
            final observedDay = t.$3.$3.toInt();
            final observation = X509RevocationObservation(
              status,
              hasThis ? _day(thisDay, 0) : null,
              hasNext ? _day(nextDay, 0) : null,
            );
            final observed = _day(observedDay, 0);
            String expected;
            if (status != X509RevocationStatus.good) {
              expected =
                  'err:${status == X509RevocationStatus.revoked ? 'Revoked' : 'Unknown'}';
            } else if (!hasThis) {
              expected = 'err:MissingThisUpdate';
            } else if (!hasNext) {
              expected = 'err:MissingNextUpdate';
            } else if (nextDay < thisDay) {
              expected = 'err:InvertedUpdateRange';
            } else if (observedDay < thisDay) {
              expected = 'err:FutureThisUpdate';
            } else if (observedDay > nextDay) {
              expected = 'err:StaleNextUpdate';
            } else {
              expected = 'ok';
            }
            try {
              evaluateX509RevocationObservation(observation, observed);
              return expected == 'ok';
            } on X509RevocationPolicyError catch (e) {
              return 'err:${e.toString().split(' ').last}' == expected;
            }
          },
        ),
      );
    });

    test('evaluation is deterministic', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(3)),
        Gen.integer(_b(1), _b(28)),
        Gen.integer(_b(1), _b(28)),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(12502),
          PbtOptions(numTests: 300, seed: _b(12502)),
          (rng) => gen.sample(rng),
          (t) {
            String run() {
              final statusIndex = t.$1.toInt();
              final observation = statusIndex == 3
                  ? null
                  : X509RevocationObservation(
                      X509RevocationStatus.values[statusIndex],
                      _day(t.$2.toInt(), 0),
                      _day(t.$3.toInt(), 0),
                    );
              try {
                final accepted =
                    evaluateX509RevocationObservation(observation, _day(15, 0));
                return 'ok:$accepted:${accepted.observation}';
              } on X509RevocationPolicyError catch (e) {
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
