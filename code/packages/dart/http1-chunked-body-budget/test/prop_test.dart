/// Property tests for
/// `coding_adventures_http1_chunked_body_budget`, using the in-lane
/// `pbt` package: cumulative accounting, limit enforcement,
/// determinism, and rendering stability — all with fixed seeds.
library;

import 'package:coding_adventures_http1_chunked_body_budget/http1_chunked_body_budget.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('accepted runs account exactly', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(200)),
        Gen.list(0, 8, Gen.integer(BigInt.from(1), BigInt.from(50))),
      );
      _check(
        'accounting',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6701),
          PbtOptions(numTests: 300, seed: BigInt.from(6701)),
          (rng) => gen.sample(rng),
          (t) {
            final byteLimit = t.$1.toInt();
            final sizes = [for (final s in t.$2) s.toInt()];
            var budget =
                Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(byteLimit, 1000));
            var total = 0;
            for (final size in sizes) {
              total += size;
              try {
                budget = budget.advance(size);
              } on Http1ChunkedBodyBudgetError {
                // Must fail exactly when the total first exceeds.
                return total > byteLimit;
              }
              if (budget.decodedBodyBytes != total) {
                return false;
              }
            }
            return budget.decodedBodyBytes == total &&
                budget.nonTerminalChunkCount == sizes.length &&
                budget.remainingDecodedBodyBytes == byteLimit - total;
          },
        ),
      );
    });

    test('count limit bites at exactly limit plus one', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(12)),
        Gen.integer(BigInt.from(1), BigInt.from(10)),
      );
      _check(
        'count-limit',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(6702),
          PbtOptions(numTests: 300, seed: BigInt.from(6702)),
          (rng) => gen.sample(rng),
          (t) {
            final countLimit = t.$1.toInt();
            final size = t.$2.toInt();
            var budget = Http1ChunkedBodyBudget(
                Http1ChunkedBodyLimits(1000000, countLimit));
            for (var i = 0; i < countLimit; i++) {
              budget = budget.advance(size);
            }
            if (budget.nonTerminalChunkCount != countLimit ||
                budget.remainingNonTerminalChunks != 0) {
              return false;
            }
            try {
              budget.advance(size);
            } on TooManyChunks {
              return true;
            }
            return false;
          },
        ),
      );
    });

    test('advance sequences are deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(200)),
        Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(50))),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6703),
          PbtOptions(numTests: 300, seed: BigInt.from(6703)),
          (rng) => gen.sample(rng),
          (t) {
            final byteLimit = t.$1.toInt();
            final sizes = [for (final s in t.$2) s.toInt()];
            String run() {
              var budget = Http1ChunkedBodyBudget(
                  Http1ChunkedBodyLimits(byteLimit, 1000));
              for (final size in sizes) {
                try {
                  budget = budget.advance(size);
                } on Http1ChunkedBodyBudgetError catch (e) {
                  return 'ERR $e';
                }
              }
              return 'OK $budget';
            }

            return run() == run();
          },
        ),
      );
    });

    test('renderings are stable functions of state', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(200)),
        Gen.list(0, 6, Gen.integer(BigInt.from(1), BigInt.from(50))),
      );
      _check(
        'rendering',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6704),
          PbtOptions(numTests: 300, seed: BigInt.from(6704)),
          (rng) => gen.sample(rng),
          (t) {
            final byteLimit = t.$1.toInt();
            final sizes = [for (final s in t.$2) s.toInt()];
            var budget =
                Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(byteLimit, 1000));
            for (final size in sizes) {
              try {
                budget = budget.advance(size);
              } on Http1ChunkedBodyBudgetError {
                return true;
              }
            }
            final total = sizes.fold(0, (sum, size) => sum + size);
            return budget.toString() ==
                'Http1ChunkedBodyBudget { limits: Http1ChunkedBodyLimits { '
                    'maximum_decoded_body_bytes: $byteLimit, '
                    'maximum_non_terminal_chunks: 1000 }, decoded_body_bytes: '
                    '$total, non_terminal_chunk_count: ${sizes.length} }';
          },
        ),
      );
    });
  });
}
