/// Mirror tests for `coding_adventures_http1_chunk_size_line`:
/// the reference
/// `http1-chunk-size-line/tests/http1_chunk_size_line.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_size_line/http1_chunk_size_line.dart';
import 'package:test/test.dart';

Http1ChunkSizeLineLimits _limits() => Http1ChunkSizeLineLimits(32, 4096);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('decodes_zero_upper_lower_and_borrowed_remainder', () {
    final cases = [
      ('0\r\ntrailers', 0, 'trailers'),
      ('a\r\n0123456789', 10, '0123456789'),
      ('FF\r\nbody', 255, 'body'),
      ('000f\r\nbody', 15, 'body'),
    ];
    for (final (text, expected, remainderText) in cases) {
      final input = _bytes(text.codeUnits);
      final remainder = _bytes(remainderText.codeUnits);
      final line = decodeHttp1ChunkSizeLine(input, _limits());
      final end = input.length - remainder.length;
      expect(line.chunkSize, expected);
      expect(line.encodedLine, orderedEquals(input.sublist(0, end)));
      expect(line.remainder, orderedEquals(remainder));
      expect(line.toString().contains('body'), isFalse);
    }
  });

  test('validates_and_exposes_limits', () {
    for (final lineLimit in [0, maxHttp1ChunkSizeLineBytes + 1]) {
      expect(() => Http1ChunkSizeLineLimits(lineLimit, 1),
          throwsA(const InvalidLimits()));
    }
    final limits = Http1ChunkSizeLineLimits(7, 9);
    expect(limits.maximumLineBytes, 7);
    expect(limits.maximumChunkBytes, 9);
  });

  test('enforces_exact_line_limit_and_chunk_limit', () {
    final exact = Http1ChunkSizeLineLimits(2, 255);
    expect(
        decodeHttp1ChunkSizeLine(_bytes('ff\r\n'.codeUnits), exact).chunkSize,
        255);
    expect(() => decodeHttp1ChunkSizeLine(_bytes('100\r\n'.codeUnits), exact),
        throwsA(const LineTooLong()));
    expect(
        () => decodeHttp1ChunkSizeLine(
            _bytes('100\r\n'.codeUnits), Http1ChunkSizeLineLimits(32, 255)),
        throwsA(const ChunkTooLarge()));
  });

  test('enforces_repository_line_ceiling_before_value_parsing', () {
    final limits = Http1ChunkSizeLineLimits(maxHttp1ChunkSizeLineBytes, 1);
    final exactText = '${'0' * (maxHttp1ChunkSizeLineBytes - 1)}1\r\n';
    expect(
        decodeHttp1ChunkSizeLine(_bytes(exactText.codeUnits), limits).chunkSize,
        1);

    final overlongText = '${'0' * (maxHttp1ChunkSizeLineBytes + 1)}\r\n';
    expect(
        () => decodeHttp1ChunkSizeLine(_bytes(overlongText.codeUnits), limits),
        throwsA(const LineTooLong()));
  });

  test('rejects_incomplete_or_non_crlf_lines', () {
    final cases = [
      ('', const IncompleteLine()),
      ('4', const IncompleteLine()),
      ('4\r', const IncompleteLine()),
      ('4\n', const InvalidLineEnding()),
      ('4\rx', const InvalidLineEnding()),
    ];
    for (final (text, expected) in cases) {
      expect(() => decodeHttp1ChunkSizeLine(_bytes(text.codeUnits), _limits()),
          throwsA(expected));
    }
  });

  test('rejects_empty_invalid_extensions_and_overflow', () {
    final overflowText = '${'f' * 16}0\r\n';
    final cases = [
      ('\r\n', const EmptyChunkSize()),
      (' 4\r\n', const InvalidChunkSize()),
      ('+4\r\n', const InvalidChunkSize()),
      ('g\r\n', const InvalidChunkSize()),
      ('4;name=value\r\n', const ChunkExtensionsUnsupported()),
      (overflowText, const ChunkSizeOverflow()),
    ];
    for (final (text, expected) in cases) {
      expect(() => decodeHttp1ChunkSizeLine(_bytes(text.codeUnits), _limits()),
          throwsA(expected));
    }
  });

  test('stable_errors_never_echo_input', () {
    final errors = [
      const InvalidLimits(),
      const IncompleteLine(),
      const LineTooLong(),
      const InvalidLineEnding(),
      const EmptyChunkSize(),
      const InvalidChunkSize(),
      const ChunkSizeOverflow(),
      const ChunkTooLarge(),
      const ChunkExtensionsUnsupported(),
    ];
    for (final error in errors) {
      expect(error.toString().isNotEmpty, isTrue);
      expect(error.toString().contains('secret'), isFalse);
    }
  });
}
