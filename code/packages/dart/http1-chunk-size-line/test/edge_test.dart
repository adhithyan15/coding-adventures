/// Edge tests: exact diagnostics, value semantics, check
/// ordering, int64/uint64 boundaries, and limit edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_chunk_size_line/http1_chunk_size_line.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

Uint8List _bytes(String text) => Uint8List.fromList(text.codeUnits);

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP chunk-size-line limits');
    expect(
        const IncompleteLine().toString(), 'incomplete HTTP chunk-size line');
    expect(const LineTooLong().toString(),
        'HTTP chunk-size line exceeds its byte limit');
    expect(const InvalidLineEnding().toString(),
        'invalid HTTP chunk-size line ending');
    expect(const EmptyChunkSize().toString(), 'HTTP chunk size is empty');
    expect(const InvalidChunkSize().toString(), 'invalid HTTP chunk size');
    expect(const ChunkSizeOverflow().toString(),
        'HTTP chunk size overflows the platform size');
    expect(const ChunkTooLarge().toString(),
        'HTTP chunk size exceeds the caller limit');
    expect(const ChunkExtensionsUnsupported().toString(),
        'HTTP chunk extensions are unsupported');
  });

  test('error_and_limits_value_semantics', () {
    expect(const InvalidLimits(), const InvalidLimits());
    expect(const IncompleteLine(), const IncompleteLine());
    expect(const LineTooLong(), const LineTooLong());
    expect(const InvalidLineEnding(), const InvalidLineEnding());
    expect(const EmptyChunkSize(), const EmptyChunkSize());
    expect(const InvalidChunkSize(), const InvalidChunkSize());
    expect(const ChunkSizeOverflow(), const ChunkSizeOverflow());
    expect(const ChunkTooLarge(), const ChunkTooLarge());
    expect(
        const ChunkExtensionsUnsupported(), const ChunkExtensionsUnsupported());
    expect(const InvalidLimits(), isNot(const IncompleteLine()));
    expect(const ChunkTooLarge(), isNot(const ChunkSizeOverflow()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const IncompleteLine().hashCode, const IncompleteLine().hashCode);
    expect(const LineTooLong().hashCode, const LineTooLong().hashCode);
    expect(
        const InvalidLineEnding().hashCode, const InvalidLineEnding().hashCode);
    expect(const EmptyChunkSize().hashCode, const EmptyChunkSize().hashCode);
    expect(
        const InvalidChunkSize().hashCode, const InvalidChunkSize().hashCode);
    expect(
        const ChunkSizeOverflow().hashCode, const ChunkSizeOverflow().hashCode);
    expect(const ChunkTooLarge().hashCode, const ChunkTooLarge().hashCode);
    expect(const ChunkExtensionsUnsupported().hashCode,
        const ChunkExtensionsUnsupported().hashCode);
    expect(
        Http1ChunkSizeLineLimits(32, 4096), Http1ChunkSizeLineLimits(32, 4096));
    expect(Http1ChunkSizeLineLimits(32, 4096).hashCode,
        Http1ChunkSizeLineLimits(32, 4096).hashCode);
    expect(Http1ChunkSizeLineLimits(32, 4096),
        isNot(Http1ChunkSizeLineLimits(31, 4096)));
    expect(Http1ChunkSizeLineLimits(32, 4096),
        isNot(Http1ChunkSizeLineLimits(32, 4095)));
    expect(Http1ChunkSizeLineLimits(32, 4096) == 'limits', isFalse);
  });

  test('value_rendering_and_borrows', () {
    final input = _bytes('a\r\n0123456789');
    final line =
        decodeHttp1ChunkSizeLine(input, Http1ChunkSizeLineLimits(32, 4096));
    expect(
        line.toString(),
        'Http1ChunkSizeLine { chunk_size: 10, encoded_line: "[REDACTED]", '
        'remainder: "[REDACTED]" }');
    expect(line.encodedLine, orderedEquals('a\r\n'.codeUnits));
    // Views borrow: mutating the input is visible through them.
    input[0] = 'b'.codeUnitAt(0);
    expect(line.encodedLine[0], 'b'.codeUnitAt(0));
  });

  test('check_order_extension_before_hex_before_overflow', () {
    final limits = Http1ChunkSizeLineLimits(32, 4096);
    // An invalid digit loses to a later semicolon: the extension
    // scan runs before any hex parsing.
    expect(() => decodeHttp1ChunkSizeLine(_bytes('Z;\r\n'), limits),
        throwsA(const ChunkExtensionsUnsupported()));
    expect(() => decodeHttp1ChunkSizeLine(_bytes(';\r\n'), limits),
        throwsA(const ChunkExtensionsUnsupported()));
    // An invalid digit before the overflow point reports first.
    expect(() => decodeHttp1ChunkSizeLine(_bytes('Z${'f' * 17}\r\n'), limits),
        throwsA(const InvalidChunkSize()));
    // ... while overflow before any invalid digit reports first.
    expect(() => decodeHttp1ChunkSizeLine(_bytes('${'f' * 17}Z\r\n'), limits),
        throwsA(const ChunkSizeOverflow()));
    // A non-ASCII size byte is invalid, not an extension.
    expect(
        () => decodeHttp1ChunkSizeLine(
            Uint8List.fromList([0x80, 0x0d, 0x0a]), limits),
        throwsA(const InvalidChunkSize()));
  });

  test('uint64_and_int64_boundaries', () {
    final limits = Http1ChunkSizeLineLimits(32, _maxInt64);
    // maxUint64 parses (no overflow) but exceeds every
    // representable caller limit.
    expect(() => decodeHttp1ChunkSizeLine(_bytes('${'f' * 16}\r\n'), limits),
        throwsA(const ChunkTooLarge()));
    // maxInt64 parses and fits exactly.
    final line =
        decodeHttp1ChunkSizeLine(_bytes('7fffffffffffffff\r\n'), limits);
    expect(line.chunkSize, _maxInt64);
    // maxInt64 + 1 parses but exceeds the int64 ceiling limit.
    expect(
        () => decodeHttp1ChunkSizeLine(_bytes('8000000000000000\r\n'), limits),
        throwsA(const ChunkTooLarge()));
  });

  test('zero_chunk_limit_is_accepted_but_only_fits_zero', () {
    final limits = Http1ChunkSizeLineLimits(32, 0);
    expect(limits.maximumChunkBytes, 0);
    expect(decodeHttp1ChunkSizeLine(_bytes('0\r\n'), limits).chunkSize, 0);
    expect(() => decodeHttp1ChunkSizeLine(_bytes('1\r\n'), limits),
        throwsA(const ChunkTooLarge()));
    expect(() => Http1ChunkSizeLineLimits(32, -1), throwsArgumentError);
    expect(() => Http1ChunkSizeLineLimits(-1, 4096),
        throwsA(const InvalidLimits()));
    expect(() => Http1ChunkSizeLineLimits(maxHttp1ChunkSizeLineBytes, 4096),
        returnsNormally);
  });

  test('carriage_return_exactly_at_the_line_limit', () {
    final limits = Http1ChunkSizeLineLimits(1, 4096);
    expect(decodeHttp1ChunkSizeLine(_bytes('4\r\n'), limits).chunkSize, 4);
    expect(() => decodeHttp1ChunkSizeLine(_bytes('44\r\n'), limits),
        throwsA(const LineTooLong()));
    expect(maxHttp1ChunkSizeLineBytes, 8192);
  });
}
