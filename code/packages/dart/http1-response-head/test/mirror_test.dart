/// Mirror tests for `coding_adventures_http1_response_head`:
/// the reference
/// `http1-response-head/tests/http1_response_head.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_head/http1_response_head.dart';
import 'package:test/test.dart';

Http1ResponseHeadLimits _limits() => Http1ResponseHeadLimits(1024, 256, 8);

Http1ResponseHeadError _error(List<int> input) {
  try {
    decodeHttp1ResponseHead(Uint8List.fromList(input), _limits());
  } on Http1ResponseHeadError catch (e) {
    return e;
  }
  throw StateError('expected an error for $input');
}

void main() {
  test('decodes_exact_head_headers_and_body_without_copying', () {
    final input = Uint8List.fromList(
        'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Trace:\t public \t\r\n\r\n{"ok":true}'
            .codeUnits);
    var headEnd = 0;
    for (var index = 0; index + 4 <= input.length; index++) {
      if (input[index] == 0x0d &&
          input[index + 1] == 0x0a &&
          input[index + 2] == 0x0d &&
          input[index + 3] == 0x0a) {
        headEnd = index + 4;
        break;
      }
    }
    final head = decodeHttp1ResponseHead(input, _limits());
    expect(head.version, Http1ResponseVersion.http11);
    expect(head.statusCode, 200);
    expect(head.reasonPhrase, orderedEquals('OK'.codeUnits));
    expect(head.encodedHead, orderedEquals(input.sublist(0, headEnd)));
    expect(head.bodyTail, orderedEquals('{"ok":true}'.codeUnits));
    expect(head.headers.length, 2);
    expect(head.headers[0].name, orderedEquals('Content-Type'.codeUnits));
    expect(head.headers[0].value, orderedEquals('application/json'.codeUnits));
    expect(head.headers[0].nameEqIgnoreAsciiCase('content-type'.codeUnits),
        isTrue);
    expect(head.headers[1].value, orderedEquals('public'.codeUnits));
    expect(head.headers[1].nameEqIgnoreAsciiCase('content-type'.codeUnits),
        isFalse);
    expect(head.toString().contains('reason_phrase: "[REDACTED]"'), isTrue);
    expect(head.toString().contains('application/json'), isFalse);
    expect(head.headers[0].toString().contains('Content-Type'), isFalse);
  });

  test('accepts_http10_empty_reason_empty_headers_and_obsolete_text', () {
    var input = Uint8List.fromList(
        [...'HTTP/1.0 204 '.codeUnits, 0x80, 0x0d, 0x0a, 0x0d, 0x0a]);
    var head = decodeHttp1ResponseHead(input, _limits());
    expect(head.version, Http1ResponseVersion.http10);
    expect(head.statusCode, 204);
    expect(head.reasonPhrase, orderedEquals([0x80]));
    expect(head.headers.isEmpty, isTrue);

    input = Uint8List.fromList([
      ...'HTTP/1.1 200 \r\nX-Bytes: '.codeUnits,
      0x80,
      0xff,
      0x0d,
      0x0a,
      0x0d,
      0x0a,
    ]);
    head = decodeHttp1ResponseHead(input, _limits());
    expect(head.reasonPhrase, orderedEquals(<int>[]));
    expect(head.headers[0].value, orderedEquals([0x80, 0xff]));
  });

  test('validates_and_exposes_caller_limits', () {
    for (final invalid in [
      (0, 1, 0),
      (maxHttp1ResponseHeadBytes + 1, 1, 0),
      (1, 0, 0),
      (
        maxHttp1ResponseHeadBytes,
        maxHttp1ResponseLineBytes + 1,
        0,
      ),
      (8, 9, 0),
      (8, 8, maxHttp1ResponseHeaders + 1),
    ]) {
      expect(() => Http1ResponseHeadLimits(invalid.$1, invalid.$2, invalid.$3),
          throwsA(const InvalidLimits()));
    }
    final limits = Http1ResponseHeadLimits(512, 128, 0);
    expect(limits.maximumHeadBytes, 512);
    expect(limits.maximumLineBytes, 128);
    expect(limits.maximumHeaders, 0);
  });

  test('rejects_incomplete_oversized_or_non_crlf_lines', () {
    expect(_error('HTTP/1.1 200 OK\r\n'.codeUnits), const IncompleteHead());
    expect(_error('HTTP/1.1 200 OK\r'.codeUnits), const IncompleteHead());
    expect(_error('HTTP/1.1 200 OK\n\n'.codeUnits), const InvalidLineEnding());
    expect(_error('HTTP/1.1 200 OK\rx'.codeUnits), const InvalidLineEnding());

    final short = Http1ResponseHeadLimits(16, 16, 0);
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList('HTTP/1.1 200 OK\r\n\r\n'.codeUnits), short),
        throwsA(const HeadTooLong()));
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList('123456789012345\r'.codeUnits), short),
        throwsA(const HeadTooLong()));
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList('1234567890123456'.codeUnits), short),
        throwsA(const HeadTooLong()));
    final shortLine = Http1ResponseHeadLimits(64, 8, 0);
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList('HTTP/1.1 200 OK\r\n\r\n'.codeUnits), shortLine),
        throwsA(const LineTooLong()));
  });

  test('rejects_invalid_status_lines_without_echoing_payload', () {
    final cases = [
      ('HTTP/1.1 200\r\n\r\n', const InvalidStatusLine()),
      ('HTTP/2.0 200 OK\r\n\r\n', const InvalidVersion()),
      ('HTTP/1.1 2x0 OK\r\n\r\n', const InvalidStatusCode()),
      ('HTTP/1.1 099 Nope\r\n\r\n', const InvalidStatusCode()),
      ('HTTP/1.1 600 Nope\r\n\r\n', const InvalidStatusCode()),
      (
        [...'HTTP/1.1 200 O'.codeUnits, 0x01, ...'K\r\n\r\n'.codeUnits],
        const InvalidReasonPhrase()
      ),
    ];
    for (final (text, expected) in cases) {
      final input = text is String ? text.codeUnits : (text as List<int>);
      final actual = _error(input);
      expect(actual, expected);
      expect(actual.toString().contains('Nope'), isFalse);
    }
  });

  test('rejects_malformed_or_excess_headers', () {
    final cases = [
      ('HTTP/1.1 200 OK\r\n folded\r\n\r\n', const ObsoleteLineFolding()),
      ('HTTP/1.1 200 OK\r\nMissing\r\n\r\n', const MissingHeaderColon()),
      ('HTTP/1.1 200 OK\r\n:value\r\n\r\n', const EmptyHeaderName()),
      ('HTTP/1.1 200 OK\r\nBad Name:value\r\n\r\n', const InvalidHeaderName()),
      ('HTTP/1.1 200 OK\r\nName : value\r\n\r\n', const InvalidHeaderName()),
      ('HTTP/1.1 200 OK\r\n\tfolded\r\n\r\n', const ObsoleteLineFolding()),
      (
        [...'HTTP/1.1 200 OK\r\nName:'.codeUnits, 0x01, 0x0d, 0x0a, 0x0d, 0x0a],
        const InvalidHeaderValue()
      ),
    ];
    for (final (text, expected) in cases) {
      final input = text is String ? text.codeUnits : (text as List<int>);
      expect(_error(input), expected);
    }

    final one = Http1ResponseHeadLimits(128, 64, 1);
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList(
                'HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\n\r\n'.codeUnits),
            one),
        throwsA(const TooManyHeaders()));

    final none = Http1ResponseHeadLimits(128, 64, 0);
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList('HTTP/1.1 200 OK\r\nA:\r\n\r\n'.codeUnits),
            none),
        throwsA(const TooManyHeaders()));
  });

  test('accepts_exact_limits_empty_values_and_arbitrary_body_bytes', () {
    final input = Uint8List.fromList([
      ...'HTTP/1.1 599 \r\nEmpty:\t \r\n\r\nbody\n\r'.codeUnits,
      0x00,
      0xff,
    ]);
    var headEnd = 0;
    for (var index = 0; index + 4 <= input.length; index++) {
      if (input[index] == 0x0d &&
          input[index + 1] == 0x0a &&
          input[index + 2] == 0x0d &&
          input[index + 3] == 0x0a) {
        headEnd = index + 4;
        break;
      }
    }
    final statusLineLength = 'HTTP/1.1 599 '.codeUnits.length;
    final exact = Http1ResponseHeadLimits(headEnd, statusLineLength, 1);
    final head = decodeHttp1ResponseHead(input, exact);
    expect(head.statusCode, 599);
    expect(head.reasonPhrase, orderedEquals(<int>[]));
    expect(head.headers[0].value, orderedEquals(<int>[]));
    expect(head.encodedHead.length, headEnd);
    expect(head.bodyTail, orderedEquals([...'body\n\r'.codeUnits, 0x00, 0xff]));
  });

  test('distinguishes_status_line_shape_from_version_and_code_failures', () {
    final cases = [
      ('\r\n\r\n', const InvalidStatusLine()),
      ('HTTP/1.1\t200 OK\r\n\r\n', const InvalidStatusLine()),
      ('HTTP/1.1 200\tOK\r\n\r\n', const InvalidStatusLine()),
      ('http/1.1 200 OK\r\n\r\n', const InvalidVersion()),
      ('HTTP/1.1 20 OK\r\n\r\n', const InvalidStatusLine()),
    ];
    for (final (text, expected) in cases) {
      expect(_error(text.codeUnits), expected);
    }
  });

  test('display_messages_cover_every_payload_free_category', () {
    final errors = [
      const InvalidLimits(),
      const IncompleteHead(),
      const HeadTooLong(),
      const InvalidLineEnding(),
      const LineTooLong(),
      const InvalidVersion(),
      const InvalidStatusLine(),
      const InvalidStatusCode(),
      const InvalidReasonPhrase(),
      const TooManyHeaders(),
      const ObsoleteLineFolding(),
      const MissingHeaderColon(),
      const EmptyHeaderName(),
      const InvalidHeaderName(),
      const InvalidHeaderValue(),
    ];
    for (final error in errors) {
      final message = error.toString();
      expect(message.isNotEmpty, isTrue);
      expect(message.contains('secret'), isFalse);
    }
  });
}
