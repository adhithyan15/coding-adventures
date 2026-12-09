/// Mirror tests for `coding_adventures_http1_chunked_wire_budget`:
/// the reference
/// `http1-chunked-wire-budget/tests/http1_chunked_wire_budget.rs`
/// suite, ported 1:1.
library;

import 'package:coding_adventures_http1_chunked_wire_budget/http1_chunked_wire_budget.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('starts_empty_with_the_exact_caller_limit', () {
    final limit = Http1ChunkedWireLimit(12);
    final budget = Http1ChunkedWireBudget(limit);

    expect(limit.maximumWireBytes, 12);
    expect(budget.limit, limit);
    expect(budget.accountedWireBytes, 0);
    expect(budget.remainingWireBytes, 12);
  });

  test('advances_in_segments_to_the_exact_boundary', () {
    final budget =
        Http1ChunkedWireBudget(Http1ChunkedWireLimit(12)).advance(5).advance(7);

    expect(budget.accountedWireBytes, 12);
    expect(budget.remainingWireBytes, 0);
  });

  test('zero_limit_accepts_only_the_initial_state', () {
    expect(() => Http1ChunkedWireBudget(Http1ChunkedWireLimit(0)).advance(1),
        throwsA(const WireBudgetExceeded()));
  });

  test('rejects_zero_length_accounting', () {
    expect(() => Http1ChunkedWireBudget(Http1ChunkedWireLimit(1)).advance(0),
        throwsA(const ZeroLengthAdvance()));
  });

  test('rejects_cumulative_wire_bytes_beyond_the_limit', () {
    expect(
        () => Http1ChunkedWireBudget(Http1ChunkedWireLimit(5))
            .advance(3)
            .advance(3),
        throwsA(const WireBudgetExceeded()));
  });

  test('rejects_an_addition_that_overflows_platform_length', () {
    // The reference drives this with `usize::MAX`, which Dart's
    // `int` cannot represent; the ported scenario uses the int64
    // ceiling instead. The sum (ceiling + 1) still fits `u64`, so
    // the reference reports WireBudgetExceeded here too — while a
    // sum past 2^64 - 1 is provably unreachable in the port (see
    // the proof comment on `advance`), and its error variant
    // survives only as a type with exact rendering tests.
    expect(
        () => Http1ChunkedWireBudget(Http1ChunkedWireLimit(_maxInt64))
            .advance(_maxInt64)
            .advance(1),
        throwsA(const WireBudgetExceeded()));
  });

  test('stable_errors_carry_no_peer_bytes', () {
    final errors = [
      const ZeroLengthAdvance(),
      const WireLengthOverflow(),
      const WireBudgetExceeded(),
    ];
    for (final error in errors) {
      expect(error.toString().isNotEmpty, isTrue);
      expect(error.toString().contains('secret'), isFalse);
    }
  });
}
