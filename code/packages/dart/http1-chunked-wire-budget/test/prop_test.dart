/// Property tests for `coding_adventures_http1_chunked_wire_budget`,
/// using the in-lane `pbt` package: the sequential accounting
/// model, the conservation invariant, determinism, and fixed
/// renderings — all with fixed seeds.
library;

import 'package:coding_adventures_http1_chunked_wire_budget/http1_chunked_wire_budget.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _runFold(int limit, List<int> segments) {
  try {
    var budget = Http1ChunkedWireBudget(Http1ChunkedWireLimit(limit));
    for (final segment in segments) {
      budget = budget.advance(segment);
    }
    return budget;
  } on Http1ChunkedWireBudgetError catch (e) {
    return e;
  }
}

const _messages = [
  'HTTP chunked wire accounting requires a positive length',
  'HTTP chunked wire length overflows the platform size',
  'HTTP chunked transfer exceeds its wire-byte limit',
];

void main() {
  group('properties', () {
    test('segments_match_the_sequential_model', () {
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(1000));
      final segmentsGen =
          Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(300)));
      final gen = Gen.tuple2(limitGen, segmentsGen);
      _check(
        'fold-model',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(9301),
          PbtOptions(numTests: 500, seed: BigInt.from(9301)),
          (rng) => gen.sample(rng),
          (pair) {
            final limit = pair.$1.toInt();
            final segments = [for (final s in pair.$2) s.toInt()];
            final result = _runFold(limit, segments);
            var accounted = 0;
            for (final segment in segments) {
              if (segment == 0) {
                return result is ZeroLengthAdvance;
              }
              accounted += segment;
              if (accounted > limit) {
                return result is WireBudgetExceeded;
              }
            }
            return result is Http1ChunkedWireBudget &&
                result.accountedWireBytes == accounted &&
                result.remainingWireBytes == limit - accounted;
          },
        ),
      );
    });

    test('accounting_is_conserved', () {
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(1000));
      final segmentsGen =
          Gen.list(0, 8, Gen.integer(BigInt.from(1), BigInt.from(300)));
      final gen = Gen.tuple2(limitGen, segmentsGen);
      _check(
        'conservation',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(9302),
          PbtOptions(numTests: 300, seed: BigInt.from(9302)),
          (rng) => gen.sample(rng),
          (pair) {
            final limit = pair.$1.toInt();
            final segments = [for (final s in pair.$2) s.toInt()];
            final result = _runFold(limit, segments);
            if (result is! Http1ChunkedWireBudget) {
              return result is WireBudgetExceeded;
            }
            return result.accountedWireBytes >= 0 &&
                result.remainingWireBytes >= 0 &&
                result.accountedWireBytes + result.remainingWireBytes == limit;
          },
        ),
      );
    });

    test('folding is deterministic', () {
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(1000));
      final segmentsGen =
          Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(300)));
      final gen = Gen.tuple2(limitGen, segmentsGen);
      _check(
        'determinism',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(9303),
          PbtOptions(numTests: 300, seed: BigInt.from(9303)),
          (rng) => gen.sample(rng),
          (pair) {
            final limit = pair.$1.toInt();
            final segments = [for (final s in pair.$2) s.toInt()];
            final a = _runFold(limit, segments);
            final b = _runFold(limit, segments);
            return a == b;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(1000));
      final segmentsGen =
          Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(300)));
      final gen = Gen.tuple2(limitGen, segmentsGen);
      _check(
        'fixed-text',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(9304),
          PbtOptions(numTests: 300, seed: BigInt.from(9304)),
          (rng) => gen.sample(rng),
          (pair) {
            final limit = pair.$1.toInt();
            final segments = [for (final s in pair.$2) s.toInt()];
            final result = _runFold(limit, segments);
            if (result is Http1ChunkedWireBudget) {
              return result.toString().startsWith(
                      'Http1ChunkedWireBudget { limit: Http1ChunkedWireLimit '
                      '{ maximum_wire_bytes: $limit }, ') &&
                  result.toString().endsWith(' }');
            }
            if (result is! Http1ChunkedWireBudgetError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
