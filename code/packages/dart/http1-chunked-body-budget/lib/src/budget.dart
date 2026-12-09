/// Cumulative policy for a future HTTP/1 chunked-body decoder.
///
/// The Dart lane of the Rust `http1-chunked-body-budget` crate. A
/// per-chunk ceiling is not an aggregate response ceiling: many
/// individually acceptable chunks can still exceed the caller's
/// body limit, and tiny chunks can amplify framing work. This
/// library tracks both dimensions without seeing wire bytes,
/// allocating body storage, or performing transport effects.
library;

/// Largest signed 64-bit int: Dart's `int` ceiling, against which
/// the decoded-length overflow check is evaluated.
const int _maxInt64 = 9223372036854775807;

/// Caller-owned ceilings for one decoded chunked body.
///
/// Zero is meaningful for either ceiling, so construction cannot
/// fail within the `usize` domain — and no integer value is
/// overloaded to mean "unlimited". Negative ceilings are outside
/// that domain and throw [ArgumentError].
final class Http1ChunkedBodyLimits {
  const Http1ChunkedBodyLimits._(
      this.maximumDecodedBodyBytes, this.maximumNonTerminalChunks);

  /// Retain exact byte and non-terminal chunk ceilings.
  factory Http1ChunkedBodyLimits(
      int maximumDecodedBodyBytes, int maximumNonTerminalChunks) {
    if (maximumDecodedBodyBytes < 0 || maximumNonTerminalChunks < 0) {
      throw ArgumentError('limits must not be negative');
    }
    return Http1ChunkedBodyLimits._(
        maximumDecodedBodyBytes, maximumNonTerminalChunks);
  }

  final int maximumDecodedBodyBytes;
  final int maximumNonTerminalChunks;

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkedBodyLimits &&
      other.maximumDecodedBodyBytes == maximumDecodedBodyBytes &&
      other.maximumNonTerminalChunks == maximumNonTerminalChunks;

  @override
  int get hashCode =>
      Object.hash(maximumDecodedBodyBytes, maximumNonTerminalChunks);

  @override
  String toString() => 'Http1ChunkedBodyLimits { maximum_decoded_body_bytes: '
      '$maximumDecodedBodyBytes, maximum_non_terminal_chunks: '
      '$maximumNonTerminalChunks }';
}

/// Consumed-and-replaced cumulative state for one decoded chunked body.
///
/// The reference type implements neither `Clone` nor `Copy`:
/// advancing consumes the prior value and prevents accidental
/// direct branching. Dart cannot express move semantics, so this
/// class is immutable and [advance] returns the replacement —
/// callers must use the returned budget. It is not anti-replay or
/// stream-binding evidence: a later composition must own exactly
/// one budget for a complete response body and must not
/// reconstruct it before terminal completion.
final class Http1ChunkedBodyBudget {
  const Http1ChunkedBodyBudget._({
    required this.limits,
    required this.decodedBodyBytes,
    required this.nonTerminalChunkCount,
  });

  /// Start an empty cumulative budget under the supplied exact limits.
  factory Http1ChunkedBodyBudget(Http1ChunkedBodyLimits limits) =>
      Http1ChunkedBodyBudget._(
        limits: limits,
        decodedBodyBytes: 0,
        nonTerminalChunkCount: 0,
      );

  final Http1ChunkedBodyLimits limits;
  final int decodedBodyBytes;
  final int nonTerminalChunkCount;

  int get remainingDecodedBodyBytes =>
      limits.maximumDecodedBodyBytes - decodedBodyBytes;

  int get remainingNonTerminalChunks =>
      limits.maximumNonTerminalChunks - nonTerminalChunkCount;

  /// Account for one already validated, strictly positive
  /// data-chunk size.
  ///
  /// The chunk-count limit is checked before decoded-length
  /// arithmetic, exactly like the reference: a count-exhausted
  /// state fails without inspecting an attacker-sized length
  /// beyond the required zero/positive distinction. Throws
  /// [ArgumentError] for a negative [chunkSize], which the
  /// reference's `usize` cannot represent.
  Http1ChunkedBodyBudget advance(int chunkSize) {
    if (chunkSize < 0) {
      throw ArgumentError.value(chunkSize, 'chunkSize', 'must not be negative');
    }
    if (chunkSize == 0) {
      throw const ZeroSizedDataChunk();
    }

    // NOTE: the reference's `checked_add(1)` on the chunk count is
    // intentionally not mirrored. The count starts at 0 and grows
    // by exactly one per advance, so the addition overflows only
    // after 2^63 advances — physically unreachable in any
    // executable run (the lane-59/60 dead-arm precedent: remove
    // provably-dead checks with proof comments rather than
    // carrying untestable branches).
    final nextChunkCount = nonTerminalChunkCount + 1;
    if (nextChunkCount > limits.maximumNonTerminalChunks) {
      throw const TooManyChunks();
    }

    // The reference's `checked_add(chunk_size)`: reachable (a
    // near-ceiling decoded total plus any positive chunk), so the
    // pre-check below mirrors it exactly.
    if (chunkSize > _maxInt64 - decodedBodyBytes) {
      throw const DecodedLengthOverflow();
    }
    final nextDecodedBodyBytes = decodedBodyBytes + chunkSize;
    if (nextDecodedBodyBytes > limits.maximumDecodedBodyBytes) {
      throw const DecodedBodyTooLarge();
    }

    return Http1ChunkedBodyBudget._(
      limits: limits,
      decodedBodyBytes: nextDecodedBodyBytes,
      nonTerminalChunkCount: nextChunkCount,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkedBodyBudget &&
      other.limits == limits &&
      other.decodedBodyBytes == decodedBodyBytes &&
      other.nonTerminalChunkCount == nonTerminalChunkCount;

  @override
  int get hashCode =>
      Object.hash(limits, decodedBodyBytes, nonTerminalChunkCount);

  @override
  String toString() =>
      'Http1ChunkedBodyBudget { limits: $limits, decoded_body_bytes: '
      '$decodedBodyBytes, non_terminal_chunk_count: '
      '$nonTerminalChunkCount }';
}

/// Stable payload-free transition failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ChunkedBodyBudgetError>`.
sealed class Http1ChunkedBodyBudgetError implements Exception {
  const Http1ChunkedBodyBudgetError();
}

final class ZeroSizedDataChunk extends Http1ChunkedBodyBudgetError {
  const ZeroSizedDataChunk();

  @override
  bool operator ==(Object other) => other is ZeroSizedDataChunk;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'zero-sized HTTP data chunk is terminal framing';
}

final class TooManyChunks extends Http1ChunkedBodyBudgetError {
  const TooManyChunks();

  @override
  bool operator ==(Object other) => other is TooManyChunks;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP chunked body exceeds its non-terminal chunk limit';
}

final class DecodedLengthOverflow extends Http1ChunkedBodyBudgetError {
  const DecodedLengthOverflow();

  @override
  bool operator ==(Object other) => other is DecodedLengthOverflow;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP decoded body length overflows the platform size';
}

final class DecodedBodyTooLarge extends Http1ChunkedBodyBudgetError {
  const DecodedBodyTooLarge();

  @override
  bool operator ==(Object other) => other is DecodedBodyTooLarge;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'HTTP decoded body exceeds its byte limit';
}
