/// Mirror tests for `coding_adventures_http1_chunk_data_frame`:
/// the reference
/// `http1-chunk-data-frame/tests/http1_chunk_data_frame.rs`
/// suite, ported 1:1.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_data_frame/http1_chunk_data_frame.dart';
import 'package:test/test.dart';

Uint8List bytes(String s) => Uint8List.fromList(utf8.encode(s));

Http1ChunkDataFrameLimits limits() => Http1ChunkDataFrameLimits(1024);

void main() {
  test('decodes_exact_borrowed_data_frame_and_remainder', () {
    final input = bytes('secret\r\nnext');
    final frame = decodeHttp1ChunkDataFrame(input, 6, limits());
    expect(frame.chunkData, bytes('secret'));
    expect(frame.encodedFrame, bytes('secret\r\n'));
    expect(frame.remainder, bytes('next'));
    final debug = frame.toString();
    expect(debug, contains('chunk_bytes: 6'));
    expect(debug, isNot(contains('secret')));
    expect(debug, isNot(contains('next')));
  });

  test('validates_and_exposes_positive_limit', () {
    expect(() => Http1ChunkDataFrameLimits(0), throwsA(const InvalidLimits()));
    final limits = Http1ChunkDataFrameLimits(17);
    expect(limits.maximumChunkBytes, 17);
  });

  test('rejects_terminal_chunk_before_consuming_trailer_bytes', () {
    expect(
        () => decodeHttp1ChunkDataFrame(
            bytes('\r\nHeader: value\r\n\r\n'), 0, limits()),
        throwsA(const TerminalChunkRequiresSeparateParsing()));
  });

  test('enforces_caller_limit_before_input_length', () {
    expect(
        () => decodeHttp1ChunkDataFrame(
            Uint8List(0), 5, Http1ChunkDataFrameLimits(4)),
        throwsA(const ChunkTooLarge()));
  });

  test('rejects_encoded_length_overflow_before_indexing', () {
    // The reference pins `usize::MAX`; Dart ints top out at
    // maxInt64, so the lane's overflow corner is maxInt64
    // (`maxInt64 + 2` overflows int64 exactly like
    // `usize::MAX + 2` overflows usize).
    const maxInt64 = 9223372036854775807;
    expect(
        () => decodeHttp1ChunkDataFrame(
            Uint8List(0), maxInt64, Http1ChunkDataFrameLimits(maxInt64)),
        throwsA(const EncodedFrameLengthOverflow()));
  });

  test('distinguishes_incomplete_data_and_terminator', () {
    final cases = [
      ('abc', const IncompleteChunkData()),
      ('abcd', const IncompleteChunkTerminator()),
      ('abcd\r', const IncompleteChunkTerminator()),
    ];
    for (final (input, expected) in cases) {
      expect(() => decodeHttp1ChunkDataFrame(bytes(input), 4, limits()),
          throwsA(expected));
    }
  });

  test('requires_exact_crlf_after_declared_data', () {
    for (final input in ['abcdX', 'abcd\n\r', 'abcd\rX', 'abcdXX']) {
      expect(() => decodeHttp1ChunkDataFrame(bytes(input), 4, limits()),
          throwsA(const InvalidChunkTerminator()));
    }
  });

  test('stable_errors_never_echo_input', () {
    const errors = [
      InvalidLimits(),
      TerminalChunkRequiresSeparateParsing(),
      ChunkTooLarge(),
      EncodedFrameLengthOverflow(),
      IncompleteChunkData(),
      IncompleteChunkTerminator(),
      InvalidChunkTerminator(),
    ];
    for (final error in errors) {
      expect(error.toString(), isNotEmpty);
      expect(error.toString(), isNot(contains('secret')));
    }
  });
}
