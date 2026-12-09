/// Edge tests: exact diagnostics, value semantics, check
/// ordering, overflow corners, borrowed views, and the
/// negative-input boundary adaptations.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_data_frame/http1_chunk_data_frame.dart';
import 'package:test/test.dart';

Uint8List bytes(String s) => Uint8List.fromList(utf8.encode(s));

const _maxInt64 = 9223372036854775807;

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP chunk-data-frame limits');
    expect(const TerminalChunkRequiresSeparateParsing().toString(),
        'terminal HTTP chunk requires separate trailer parsing');
    expect(const ChunkTooLarge().toString(),
        'HTTP chunk data exceeds the caller limit');
    expect(const EncodedFrameLengthOverflow().toString(),
        'HTTP chunk-data frame length overflows');
    expect(
        const IncompleteChunkData().toString(), 'incomplete HTTP chunk data');
    expect(const IncompleteChunkTerminator().toString(),
        'incomplete HTTP chunk-data terminator');
    expect(const InvalidChunkTerminator().toString(),
        'invalid HTTP chunk-data terminator');
  });

  test('error_value_semantics', () {
    expect(const InvalidLimits(), const InvalidLimits());
    expect(const TerminalChunkRequiresSeparateParsing(),
        const TerminalChunkRequiresSeparateParsing());
    expect(const ChunkTooLarge(), const ChunkTooLarge());
    expect(
        const EncodedFrameLengthOverflow(), const EncodedFrameLengthOverflow());
    expect(const IncompleteChunkData(), const IncompleteChunkData());
    expect(
        const IncompleteChunkTerminator(), const IncompleteChunkTerminator());
    expect(const InvalidChunkTerminator(), const InvalidChunkTerminator());
    expect(const InvalidLimits(), isNot(const ChunkTooLarge()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const TerminalChunkRequiresSeparateParsing().hashCode,
        const TerminalChunkRequiresSeparateParsing().hashCode);
    expect(const ChunkTooLarge().hashCode, const ChunkTooLarge().hashCode);
    expect(const EncodedFrameLengthOverflow().hashCode,
        const EncodedFrameLengthOverflow().hashCode);
    expect(const IncompleteChunkData().hashCode,
        const IncompleteChunkData().hashCode);
    expect(const IncompleteChunkTerminator().hashCode,
        const IncompleteChunkTerminator().hashCode);
    expect(const InvalidChunkTerminator().hashCode,
        const InvalidChunkTerminator().hashCode);
  });

  test('limits_value_semantics', () {
    expect(Http1ChunkDataFrameLimits(4), Http1ChunkDataFrameLimits(4));
    expect(Http1ChunkDataFrameLimits(4).hashCode,
        Http1ChunkDataFrameLimits(4).hashCode);
    expect(Http1ChunkDataFrameLimits(4), isNot(Http1ChunkDataFrameLimits(5)));
    expect(Http1ChunkDataFrameLimits(4), isNot('limits'));
  });

  test('negative_limit_rejected_like_zero', () {
    // Unrepresentable in the reference's `usize`; the lane
    // rejects it the same way, since limits must be positive.
    expect(() => Http1ChunkDataFrameLimits(-1), throwsA(const InvalidLimits()));
  });

  test('negative_chunk_size_is_a_contract_violation', () {
    // Also unrepresentable as `usize`, but unlike a zero size it
    // carries no protocol meaning, so it is an ArgumentError
    // rather than a framing failure.
    expect(
        () => decodeHttp1ChunkDataFrame(
            bytes('ab\r\n'), -1, Http1ChunkDataFrameLimits(4)),
        throwsA(isArgumentError));
  });

  test('check_order_limit_before_overflow', () {
    // A huge size under a small limit fails the limit first,
    // even though it would also overflow.
    expect(
        () => decodeHttp1ChunkDataFrame(
            Uint8List(0), _maxInt64, Http1ChunkDataFrameLimits(4)),
        throwsA(const ChunkTooLarge()));
  });

  test('overflow_corner_bounds', () {
    final huge = Http1ChunkDataFrameLimits(_maxInt64);
    // maxInt64 - 2 still adds safely (then fails on data).
    expect(() => decodeHttp1ChunkDataFrame(Uint8List(0), _maxInt64 - 2, huge),
        throwsA(const IncompleteChunkData()));
    for (final size in [_maxInt64 - 1, _maxInt64]) {
      expect(() => decodeHttp1ChunkDataFrame(Uint8List(0), size, huge),
          throwsA(const EncodedFrameLengthOverflow()));
    }
  });

  test('exact_end_of_input_has_empty_remainder', () {
    final frame = decodeHttp1ChunkDataFrame(
        bytes('ab\r\n'), 2, Http1ChunkDataFrameLimits(4));
    expect(frame.chunkData, bytes('ab'));
    expect(frame.encodedFrame, bytes('ab\r\n'));
    expect(frame.remainder, isEmpty);
  });

  test('single_byte_chunk', () {
    final frame = decodeHttp1ChunkDataFrame(
        bytes('Z\r\n!'), 1, Http1ChunkDataFrameLimits(1));
    expect(frame.chunkData, bytes('Z'));
    expect(frame.remainder, bytes('!'));
  });

  test('views_borrow_the_input', () {
    final input = bytes('secret\r\nnext');
    final frame =
        decodeHttp1ChunkDataFrame(input, 6, Http1ChunkDataFrameLimits(1024));
    input[0] = 0x58; // 'X'
    expect(frame.chunkData[0], 0x58);
    expect(frame.encodedFrame[0], 0x58);
    expect(frame.remainder, bytes('next'));
  });

  test('decode_accepts_views_with_offsets', () {
    final padded = bytes('##data\r\ntail');
    final input = Uint8List.view(padded.buffer, 2, 10);
    final frame =
        decodeHttp1ChunkDataFrame(input, 4, Http1ChunkDataFrameLimits(1024));
    expect(frame.chunkData, bytes('data'));
    expect(frame.encodedFrame, bytes('data\r\n'));
    expect(frame.remainder, bytes('tail'));
  });

  test('debug_rendering_is_byte_exact', () {
    final frame = decodeHttp1ChunkDataFrame(
        bytes('secret\r\nnext'), 6, Http1ChunkDataFrameLimits(1024));
    expect(
        frame.toString(),
        'Http1ChunkDataFrame { chunk_bytes: 6, chunk_data: "[REDACTED]", '
        'encoded_frame: "[REDACTED]", remainder: "[REDACTED]" }');
  });

  test('lf_only_and_cr_only_terminators_rejected', () {
    expect(
        () => decodeHttp1ChunkDataFrame(
            bytes('abcd\n\n'), 4, Http1ChunkDataFrameLimits(1024)),
        throwsA(const InvalidChunkTerminator()));
    expect(
        () => decodeHttp1ChunkDataFrame(
            bytes('abcd\r\r'), 4, Http1ChunkDataFrameLimits(1024)),
        throwsA(const InvalidChunkTerminator()));
  });
}
