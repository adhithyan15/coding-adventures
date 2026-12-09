/// Strict borrowed decoding of one non-terminal HTTP/1
/// chunk-data frame.
///
/// The Dart lane of the Rust `http1-chunk-data-frame` crate. The
/// hexadecimal size line is caller-owned; this library validates
/// only the declared positive-size data bytes and their exact
/// trailing CRLF.
library;

import 'dart:typed_data';

/// Largest signed 64-bit int: Dart's `int` ceiling, against which
/// the frame-length overflow check is evaluated.
const int _maxInt64 = 9223372036854775807;

/// Caller-owned upper bound for one non-terminal chunk.
final class Http1ChunkDataFrameLimits {
  const Http1ChunkDataFrameLimits._(this.maximumChunkBytes);

  /// Construct a positive maximum for non-terminal chunks.
  ///
  /// Throws [InvalidLimits] when the maximum is not positive (the
  /// reference rejects zero; negatives are unrepresentable there
  /// and rejected here the same way).
  factory Http1ChunkDataFrameLimits(int maximumChunkBytes) {
    if (maximumChunkBytes <= 0) {
      throw const InvalidLimits();
    }
    return Http1ChunkDataFrameLimits._(maximumChunkBytes);
  }

  final int maximumChunkBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1ChunkDataFrameLimits &&
      other.maximumChunkBytes == maximumChunkBytes;

  @override
  int get hashCode => maximumChunkBytes.hashCode;
}

/// One validated borrowed non-terminal chunk-data frame.
///
/// All three views borrow the decoded input (never copied), like
/// the reference's borrows.
final class Http1ChunkDataFrame {
  const Http1ChunkDataFrame._({
    required this.chunkData,
    required this.encodedFrame,
    required this.remainder,
  });

  final Uint8List chunkData;
  final Uint8List encodedFrame;
  final Uint8List remainder;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the byte count escapes.
  @override
  String toString() =>
      'Http1ChunkDataFrame { chunk_bytes: ${chunkData.length}, '
      'chunk_data: "[REDACTED]", encoded_frame: "[REDACTED]", '
      'remainder: "[REDACTED]" }';
}

/// Stable payload-free framing failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ChunkDataFrameError>`.
sealed class Http1ChunkDataFrameError implements Exception {
  const Http1ChunkDataFrameError();
}

final class InvalidLimits extends Http1ChunkDataFrameError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP chunk-data-frame limits';
}

final class TerminalChunkRequiresSeparateParsing
    extends Http1ChunkDataFrameError {
  const TerminalChunkRequiresSeparateParsing();

  @override
  bool operator ==(Object other) =>
      other is TerminalChunkRequiresSeparateParsing;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'terminal HTTP chunk requires separate trailer parsing';
}

final class ChunkTooLarge extends Http1ChunkDataFrameError {
  const ChunkTooLarge();

  @override
  bool operator ==(Object other) => other is ChunkTooLarge;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP chunk data exceeds the caller limit';
}

final class EncodedFrameLengthOverflow extends Http1ChunkDataFrameError {
  const EncodedFrameLengthOverflow();

  @override
  bool operator ==(Object other) => other is EncodedFrameLengthOverflow;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'HTTP chunk-data frame length overflows';
}

final class IncompleteChunkData extends Http1ChunkDataFrameError {
  const IncompleteChunkData();

  @override
  bool operator ==(Object other) => other is IncompleteChunkData;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'incomplete HTTP chunk data';
}

final class IncompleteChunkTerminator extends Http1ChunkDataFrameError {
  const IncompleteChunkTerminator();

  @override
  bool operator ==(Object other) => other is IncompleteChunkTerminator;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'incomplete HTTP chunk-data terminator';
}

final class InvalidChunkTerminator extends Http1ChunkDataFrameError {
  const InvalidChunkTerminator();

  @override
  bool operator ==(Object other) => other is InvalidChunkTerminator;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'invalid HTTP chunk-data terminator';
}

/// Decode one positive-size chunk-data frame with an exact
/// trailing CRLF.
///
/// The checks run in reference order: terminal size, caller
/// limit, length overflow, data completeness, then the two
/// terminator bytes. Throws [ArgumentError] for a negative
/// [chunkSize], which the reference's `usize` cannot represent
/// (a contract violation, like passing the wrong type).
Http1ChunkDataFrame decodeHttp1ChunkDataFrame(
    Uint8List input, int chunkSize, Http1ChunkDataFrameLimits limits) {
  if (chunkSize < 0) {
    throw ArgumentError.value(chunkSize, 'chunkSize', 'must not be negative');
  }
  if (chunkSize == 0) {
    throw const TerminalChunkRequiresSeparateParsing();
  }
  if (chunkSize > limits.maximumChunkBytes) {
    throw const ChunkTooLarge();
  }
  // The reference's `checked_add(2)` on `usize`: Dart ints are
  // signed 64-bit, so the overflow corner is `maxInt64 - 1` up.
  if (chunkSize > _maxInt64 - 2) {
    throw const EncodedFrameLengthOverflow();
  }
  final encodedLength = chunkSize + 2;
  if (input.length < chunkSize) {
    throw const IncompleteChunkData();
  }
  final termLen = input.length - chunkSize;
  if (termLen == 0) {
    throw const IncompleteChunkTerminator();
  }
  if (input[chunkSize] != 0x0D) {
    throw const InvalidChunkTerminator();
  }
  if (termLen == 1) {
    throw const IncompleteChunkTerminator();
  }
  if (input[chunkSize + 1] != 0x0A) {
    throw const InvalidChunkTerminator();
  }

  return Http1ChunkDataFrame._(
    chunkData: Uint8List.view(input.buffer, input.offsetInBytes, chunkSize),
    encodedFrame:
        Uint8List.view(input.buffer, input.offsetInBytes, encodedLength),
    remainder: Uint8List.view(input.buffer, input.offsetInBytes + encodedLength,
        input.length - encodedLength),
  );
}
