/// Edge tests: exact diagnostics, value semantics, negative
/// inputs, int64 ceiling edges, and replacement semantics.
library;

import 'package:coding_adventures_http1_chunked_wire_budget/http1_chunked_wire_budget.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('error_message_text', () {
    expect(const ZeroLengthAdvance().toString(),
        'HTTP chunked wire accounting requires a positive length');
    expect(const WireLengthOverflow().toString(),
        'HTTP chunked wire length overflows the platform size');
    expect(const WireBudgetExceeded().toString(),
        'HTTP chunked transfer exceeds its wire-byte limit');
  });

  test('limit_budget_and_error_value_semantics', () {
    expect(Http1ChunkedWireLimit(12), Http1ChunkedWireLimit(12));
    expect(
        Http1ChunkedWireLimit(12).hashCode, Http1ChunkedWireLimit(12).hashCode);
    expect(Http1ChunkedWireLimit(12), isNot(Http1ChunkedWireLimit(11)));
    expect(Http1ChunkedWireLimit(12) == 'limit', isFalse);
    expect(Http1ChunkedWireLimit(12).toString(),
        'Http1ChunkedWireLimit { maximum_wire_bytes: 12 }');

    // Equal states reached by different segment paths compare equal.
    final segmented =
        Http1ChunkedWireBudget(Http1ChunkedWireLimit(12)).advance(5).advance(7);
    final direct =
        Http1ChunkedWireBudget(Http1ChunkedWireLimit(12)).advance(12);
    expect(segmented, direct);
    expect(segmented.hashCode, direct.hashCode);
    expect(
        segmented.toString(),
        'Http1ChunkedWireBudget { limit: Http1ChunkedWireLimit '
        '{ maximum_wire_bytes: 12 }, accounted_wire_bytes: 12 }');
    expect(segmented, isNot(Http1ChunkedWireBudget(Http1ChunkedWireLimit(12))));
    expect(segmented,
        isNot(Http1ChunkedWireBudget(Http1ChunkedWireLimit(13)).advance(12)));
    expect(segmented == 'budget', isFalse);

    expect(const ZeroLengthAdvance(), const ZeroLengthAdvance());
    expect(const WireLengthOverflow(), const WireLengthOverflow());
    expect(const WireBudgetExceeded(), const WireBudgetExceeded());
    expect(const ZeroLengthAdvance(), isNot(const WireBudgetExceeded()));
    expect(
        const ZeroLengthAdvance().hashCode, const ZeroLengthAdvance().hashCode);
    expect(const WireLengthOverflow().hashCode,
        const WireLengthOverflow().hashCode);
    expect(const WireBudgetExceeded().hashCode,
        const WireBudgetExceeded().hashCode);
  });

  test('negative_inputs_throw_argument_error', () {
    expect(() => Http1ChunkedWireLimit(-1), throwsArgumentError);
    expect(() => Http1ChunkedWireBudget(Http1ChunkedWireLimit(12)).advance(-1),
        throwsArgumentError);
  });

  test('int64_ceiling_edges', () {
    final full = Http1ChunkedWireBudget(Http1ChunkedWireLimit(_maxInt64))
        .advance(_maxInt64);
    expect(full.accountedWireBytes, _maxInt64);
    expect(full.remainingWireBytes, 0);
    // A near-ceiling total plus any positive advance exceeds the
    // limit without any arithmetic wrapping.
    final near = Http1ChunkedWireBudget(Http1ChunkedWireLimit(_maxInt64))
        .advance(_maxInt64 - 1);
    expect(near.remainingWireBytes, 1);
    expect(
        () => near.advance(1).advance(1), throwsA(const WireBudgetExceeded()));
    expect(
        () => Http1ChunkedWireBudget(Http1ChunkedWireLimit(_maxInt64))
            .advance(_maxInt64)
            .advance(_maxInt64),
        throwsA(const WireBudgetExceeded()));
  });

  test('advance_returns_a_replacement_and_keeps_the_prior', () {
    final initial = Http1ChunkedWireBudget(Http1ChunkedWireLimit(12));
    final advanced = initial.advance(5);
    expect(initial.accountedWireBytes, 0);
    expect(initial.remainingWireBytes, 12);
    expect(advanced.accountedWireBytes, 5);
    expect(advanced.remainingWireBytes, 7);
    expect(advanced.limit, initial.limit);
  });
}
