/// Strict bounded HTTP/1 chunk-size-line decoding.
///
/// The Dart lane of the Rust `http1-chunk-size-line` crate. It
/// decodes only the hexadecimal size line and intentionally
/// stops before chunk data, aggregate length, terminal-chunk,
/// and trailer handling.
library;

import 'dart:typed_data';

/// Repository ceiling for one chunk-size line, excluding CRLF.
const maxHttp1ChunkSizeLineBytes = 8 * 1024;

/// The reference `usize` ceiling (64-bit): parsed sizes above it
/// are [ChunkSizeOverflow], exactly like the reference's
/// checked arithmetic.
final BigInt _maxUint64 = BigInt.parse('ffffffffffffffff', radix: 16);

/// Caller-owned line and chunk-size limits.
final class Http1ChunkSizeLineLimits {
  const Http1ChunkSizeLineLimits._(
      this.maximumLineBytes, this.maximumChunkBytes);

  /// Construct caller-owned line and chunk-size limits.
  ///
  /// Throws [InvalidLimits] when the line maximum is not in
  /// `1..=maxHttp1ChunkSizeLineBytes` (the reference rejects
  /// zero and over-ceiling values; negatives are
  /// unrepresentable there and rejected here the same way).
  /// The chunk maximum follows the reference exactly: any
  /// non-negative value is accepted, including zero; negatives
  /// are unrepresentable as the reference `usize` and throw
  /// [ArgumentError].
  factory Http1ChunkSizeLineLimits(
      int maximumLineBytes, int maximumChunkBytes) {
    if (maximumLineBytes <= 0 ||
        maximumLineBytes > maxHttp1ChunkSizeLineBytes) {
      throw const InvalidLimits();
    }
    if (maximumChunkBytes < 0) {
      throw ArgumentError.value(
          maximumChunkBytes, 'maximumChunkBytes', 'must not be negative');
    }
    return Http1ChunkSizeLineLimits._(maximumLineBytes, maximumChunkBytes);
  }

  final int maximumLineBytes;
  final int maximumChunkBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkSizeLineLimits &&
      other.maximumLineBytes == maximumLineBytes &&
      other.maximumChunkBytes == maximumChunkBytes;

  @override
  int get hashCode => Object.hash(maximumLineBytes, maximumChunkBytes);
}

/// One validated borrowed chunk-size line and unconsumed input.
///
/// Both byte views borrow the decoded input (never copied), like
/// the reference's borrows.
final class Http1ChunkSizeLine {
  const Http1ChunkSizeLine._({
    required this.chunkSize,
    required this.encodedLine,
    required this.remainder,
  });

  final int chunkSize;

  /// The size line including its CRLF.
  final Uint8List encodedLine;
  final Uint8List remainder;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the parsed size escapes.
  @override
  String toString() => 'Http1ChunkSizeLine { chunk_size: $chunkSize, '
      'encoded_line: "[REDACTED]", remainder: "[REDACTED]" }';
}

/// Stable payload-free decoding failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ChunkSizeLineError>`.
sealed class Http1ChunkSizeLineError implements Exception {
  const Http1ChunkSizeLineError();
}

final class InvalidLimits extends Http1ChunkSizeLineError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP chunk-size-line limits';
}

final class IncompleteLine extends Http1ChunkSizeLineError {
  const IncompleteLine();

  @override
  bool operator ==(Object other) => other is IncompleteLine;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'incomplete HTTP chunk-size line';
}

final class LineTooLong extends Http1ChunkSizeLineError {
  const LineTooLong();

  @override
  bool operator ==(Object other) => other is LineTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP chunk-size line exceeds its byte limit';
}

final class InvalidLineEnding extends Http1ChunkSizeLineError {
  const InvalidLineEnding();

  @override
  bool operator ==(Object other) => other is InvalidLineEnding;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'invalid HTTP chunk-size line ending';
}

final class EmptyChunkSize extends Http1ChunkSizeLineError {
  const EmptyChunkSize();

  @override
  bool operator ==(Object other) => other is EmptyChunkSize;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'HTTP chunk size is empty';
}

final class InvalidChunkSize extends Http1ChunkSizeLineError {
  const InvalidChunkSize();

  @override
  bool operator ==(Object other) => other is InvalidChunkSize;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'invalid HTTP chunk size';
}

final class ChunkSizeOverflow extends Http1ChunkSizeLineError {
  const ChunkSizeOverflow();

  @override
  bool operator ==(Object other) => other is ChunkSizeOverflow;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'HTTP chunk size overflows the platform size';
}

final class ChunkTooLarge extends Http1ChunkSizeLineError {
  const ChunkTooLarge();

  @override
  bool operator ==(Object other) => other is ChunkTooLarge;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'HTTP chunk size exceeds the caller limit';
}

final class ChunkExtensionsUnsupported extends Http1ChunkSizeLineError {
  const ChunkExtensionsUnsupported();

  @override
  bool operator ==(Object other) => other is ChunkExtensionsUnsupported;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'HTTP chunk extensions are unsupported';
}

int _hexDigit(int byte) {
  if (byte >= 0x30 && byte <= 0x39) {
    return byte - 0x30;
  }
  if (byte >= 0x61 && byte <= 0x66) {
    return byte - 0x61 + 10;
  }
  if (byte >= 0x41 && byte <= 0x46) {
    return byte - 0x41 + 10;
  }
  throw const InvalidChunkSize();
}

/// Decode one exact CRLF-terminated chunk-size line.
Http1ChunkSizeLine decodeHttp1ChunkSizeLine(
  Uint8List input,
  Http1ChunkSizeLineLimits limits,
) {
  var index = 0;
  while (index < input.length && index <= limits.maximumLineBytes) {
    final byte = input[index];
    if (byte == 0x0d) {
      if (index + 1 >= input.length) {
        throw const IncompleteLine();
      }
      if (input[index + 1] != 0x0a) {
        throw const InvalidLineEnding();
      }
      if (index == 0) {
        throw const EmptyChunkSize();
      }
      for (var cursor = 0; cursor < index; cursor++) {
        if (input[cursor] == 0x3b) {
          throw const ChunkExtensionsUnsupported();
        }
      }
      var chunkSize = BigInt.zero;
      for (var cursor = 0; cursor < index; cursor++) {
        // Left-to-right like the reference fold, so an invalid
        // digit before the overflow point still reports
        // InvalidChunkSize, and the first overflowing digit
        // reports ChunkSizeOverflow.
        chunkSize =
            chunkSize * BigInt.from(16) + BigInt.from(_hexDigit(input[cursor]));
        if (chunkSize > _maxUint64) {
          throw const ChunkSizeOverflow();
        }
      }
      if (chunkSize > BigInt.from(limits.maximumChunkBytes)) {
        throw const ChunkTooLarge();
      }
      final end = index + 2;
      return Http1ChunkSizeLine._(
        chunkSize: chunkSize.toInt(),
        encodedLine: Uint8List.view(input.buffer, input.offsetInBytes, end),
        remainder: Uint8List.view(
            input.buffer, input.offsetInBytes + end, input.length - end),
      );
    }
    if (byte == 0x0a) {
      throw const InvalidLineEnding();
    }
    index += 1;
  }

  if (index > limits.maximumLineBytes) {
    throw const LineTooLong();
  }
  throw const IncompleteLine();
}
