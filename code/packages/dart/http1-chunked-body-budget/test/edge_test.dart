/// Edge tests: exact diagnostics, value semantics, check
/// ordering, overflow corners, remaining-count math, and the
/// negative-input boundary adaptations.
library;

import 'package:coding_adventures_http1_chunked_body_budget/http1_chunked_body_budget.dart';
import 'package:test/test.dart';

const maxInt = 9223372036854775807;

void main() {
  test('error_message_text', () {
    expect(const ZeroSizedDataChunk().toString(),
        'zero-sized HTTP data chunk is terminal framing');
    expect(const TooManyChunks().toString(),
        'HTTP chunked body exceeds its non-terminal chunk limit');
    expect(const DecodedLengthOverflow().toString(),
        'HTTP decoded body length overflows the platform size');
    expect(const DecodedBodyTooLarge().toString(),
        'HTTP decoded body exceeds its byte limit');
  });

  test('error_value_semantics', () {
    expect(const ZeroSizedDataChunk(), const ZeroSizedDataChunk());
    expect(const TooManyChunks(), const TooManyChunks());
    expect(const DecodedLengthOverflow(), const DecodedLengthOverflow());
    expect(const DecodedBodyTooLarge(), const DecodedBodyTooLarge());
    expect(const ZeroSizedDataChunk(), isNot(const TooManyChunks()));
    expect(const ZeroSizedDataChunk().hashCode,
        const ZeroSizedDataChunk().hashCode);
    expect(const TooManyChunks().hashCode, const TooManyChunks().hashCode);
    expect(const DecodedLengthOverflow().hashCode,
        const DecodedLengthOverflow().hashCode);
    expect(const DecodedBodyTooLarge().hashCode,
        const DecodedBodyTooLarge().hashCode);
  });

  test('limits_value_semantics', () {
    expect(Http1ChunkedBodyLimits(10, 2), Http1ChunkedBodyLimits(10, 2));
    expect(Http1ChunkedBodyLimits(10, 2).hashCode,
        Http1ChunkedBodyLimits(10, 2).hashCode);
    expect(Http1ChunkedBodyLimits(10, 2), isNot(Http1ChunkedBodyLimits(10, 3)));
    expect(Http1ChunkedBodyLimits(10, 2), isNot(Http1ChunkedBodyLimits(11, 2)));
    expect(Http1ChunkedBodyLimits(10, 2), isNot('limits'));
  });

  test('budget_value_semantics', () {
    final limits = Http1ChunkedBodyLimits(10, 2);
    expect(Http1ChunkedBodyBudget(limits), Http1ChunkedBodyBudget(limits));
    expect(Http1ChunkedBodyBudget(limits).hashCode,
        Http1ChunkedBodyBudget(limits).hashCode);
    expect(Http1ChunkedBodyBudget(limits).advance(1),
        Http1ChunkedBodyBudget(limits).advance(1));
    expect(Http1ChunkedBodyBudget(limits),
        isNot(Http1ChunkedBodyBudget(limits).advance(1)));
    expect(Http1ChunkedBodyBudget(limits),
        isNot(Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(9, 2))));
    expect(Http1ChunkedBodyBudget(limits), isNot('budget'));
  });

  test('negative_limits_rejected', () {
    // Unrepresentable in the reference's `usize`; limits are
    // ceilings, so negatives are contract violations.
    expect(() => Http1ChunkedBodyLimits(-1, 2), throwsA(isArgumentError));
    expect(() => Http1ChunkedBodyLimits(2, -1), throwsA(isArgumentError));
  });

  test('negative_chunk_size_is_a_contract_violation', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 2)).advance(-1),
        throwsA(isArgumentError));
  });

  test('zero_limits_reject_everything', () {
    final budget = Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(0, 0));
    // Count is checked first, so even the smallest chunk reports
    // TooManyChunks rather than a length failure.
    expect(() => budget.advance(1), throwsA(const TooManyChunks()));
    expect(() => budget.advance(0), throwsA(const ZeroSizedDataChunk()));
  });

  test('check_order_count_before_length', () {
    // Both dimensions would fail; the count error wins.
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(0, 0))
            .advance(maxInt),
        throwsA(const TooManyChunks()));
  });

  test('check_order_overflow_before_too_large', () {
    // An overflowing addition reports overflow even though the
    // (unrepresentable) sum would also exceed the byte limit.
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(maxInt, maxInt))
            .advance(maxInt)
            .advance(maxInt),
        throwsA(const DecodedLengthOverflow()));
  });

  test('overflow_corner_bounds', () {
    final budget =
        Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(maxInt, maxInt))
            .advance(maxInt - 1);
    // maxInt - 1 + 1 fits exactly.
    final full = budget.advance(1);
    expect(full.decodedBodyBytes, maxInt);
    expect(full.remainingDecodedBodyBytes, 0);
    // Anything more overflows.
    expect(() => full.advance(1), throwsA(const DecodedLengthOverflow()));
  });

  test('advance_does_not_mutate_the_prior_budget', () {
    // The consumed-and-replaced discipline: the old value is
    // unchanged; only the returned budget advances.
    final before = Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 2));
    final after = before.advance(4);
    expect(before.decodedBodyBytes, 0);
    expect(before.nonTerminalChunkCount, 0);
    expect(after.decodedBodyBytes, 4);
    expect(after.nonTerminalChunkCount, 1);
  });

  test('renderings_are_byte_exact', () {
    expect(
        Http1ChunkedBodyLimits(10, 2).toString(),
        'Http1ChunkedBodyLimits { maximum_decoded_body_bytes: 10, '
        'maximum_non_terminal_chunks: 2 }');
    final budget =
        Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 2)).advance(4);
    expect(
        budget.toString(),
        'Http1ChunkedBodyBudget { limits: Http1ChunkedBodyLimits { '
        'maximum_decoded_body_bytes: 10, maximum_non_terminal_chunks: 2 }, '
        'decoded_body_bytes: 4, non_terminal_chunk_count: 1 }');
  });

  test('remaining_counts_track_advances', () {
    final budget = Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 3))
        .advance(4)
        .advance(3);
    expect(budget.remainingDecodedBodyBytes, 3);
    expect(budget.remainingNonTerminalChunks, 1);
  });
}
