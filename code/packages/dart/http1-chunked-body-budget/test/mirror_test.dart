/// Mirror tests for `coding_adventures_http1_chunked_body_budget`:
/// the reference
/// `http1-chunked-body-budget/tests/http1_chunked_body_budget.rs`
/// suite, ported 1:1.
library;

import 'package:coding_adventures_http1_chunked_body_budget/http1_chunked_body_budget.dart';
import 'package:test/test.dart';

/// Dart's int64 ceiling stands in for the reference's `usize::MAX`
/// (a 64-bit platform `usize` is twice as wide, but both are the
/// lane's own addition-overflow corner — see the differential's
/// ceiling-relative corners).
const maxInt = 9223372036854775807;

void main() {
  test('starts_empty_with_exact_caller_limits', () {
    final limits = Http1ChunkedBodyLimits(10, 2);
    final budget = Http1ChunkedBodyBudget(limits);

    expect(limits.maximumDecodedBodyBytes, 10);
    expect(limits.maximumNonTerminalChunks, 2);
    expect(budget.limits, limits);
    expect(budget.decodedBodyBytes, 0);
    expect(budget.nonTerminalChunkCount, 0);
    expect(budget.remainingDecodedBodyBytes, 10);
    expect(budget.remainingNonTerminalChunks, 2);
  });

  test('advances_to_both_exact_boundaries', () {
    final limits = Http1ChunkedBodyLimits(10, 2);
    final budget = Http1ChunkedBodyBudget(limits).advance(4).advance(6);

    expect(budget.decodedBodyBytes, 10);
    expect(budget.nonTerminalChunkCount, 2);
    expect(budget.remainingDecodedBodyBytes, 0);
    expect(budget.remainingNonTerminalChunks, 0);
  });

  test('zero_size_is_reserved_for_terminal_framing', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 2)).advance(0),
        throwsA(const ZeroSizedDataChunk()));
  });

  test('chunk_count_limit_is_checked_before_length_arithmetic', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(0, 0))
            .advance(maxInt),
        throwsA(const TooManyChunks()));
  });

  test('rejects_a_chunk_beyond_the_decoded_body_limit', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(5, 1)).advance(6),
        throwsA(const DecodedBodyTooLarge()));
  });

  test('rejects_an_addition_that_overflows_platform_length', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(maxInt, 2))
            .advance(maxInt)
            .advance(1),
        throwsA(const DecodedLengthOverflow()));
  });

  test('rejects_a_non_terminal_chunk_beyond_the_count_limit', () {
    expect(
        () => Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(2, 1))
            .advance(1)
            .advance(1),
        throwsA(const TooManyChunks()));
  });

  test('stable_errors_carry_no_peer_bytes', () {
    const errors = [
      ZeroSizedDataChunk(),
      TooManyChunks(),
      DecodedLengthOverflow(),
      DecodedBodyTooLarge(),
    ];
    for (final error in errors) {
      expect(error.toString(), isNotEmpty);
      expect(error.toString(), isNot(contains('secret')));
    }
  });
}
