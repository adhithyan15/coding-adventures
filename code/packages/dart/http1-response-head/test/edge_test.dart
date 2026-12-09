/// Edge tests: exact diagnostics, value semantics, byte tables,
/// matching edges, and count/order edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_head/http1_response_head.dart';
import 'package:test/test.dart';

Http1ResponseHeadLimits _limits() => Http1ResponseHeadLimits(1024, 256, 8);

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP/1 response-head limits');
    expect(
        const IncompleteHead().toString(), 'incomplete HTTP/1 response head');
    expect(const HeadTooLong().toString(),
        'HTTP/1 response head exceeds its byte limit');
    expect(const InvalidLineEnding().toString(),
        'invalid HTTP/1 response line ending');
    expect(const LineTooLong().toString(),
        'HTTP/1 response line exceeds its byte limit');
    expect(
        const InvalidVersion().toString(), 'unsupported HTTP response version');
    expect(const InvalidStatusLine().toString(),
        'invalid HTTP response status line');
    expect(const InvalidStatusCode().toString(),
        'invalid HTTP response status code');
    expect(const InvalidReasonPhrase().toString(),
        'invalid HTTP response reason phrase');
    expect(const TooManyHeaders().toString(),
        'HTTP response exceeds its header-count limit');
    expect(const ObsoleteLineFolding().toString(),
        'obsolete HTTP response line folding is forbidden');
    expect(const MissingHeaderColon().toString(),
        'HTTP response header is missing a colon');
    expect(const EmptyHeaderName().toString(),
        'HTTP response header name is empty');
    expect(const InvalidHeaderName().toString(),
        'invalid HTTP response header name');
    expect(const InvalidHeaderValue().toString(),
        'invalid HTTP response header value');
  });

  test('limits_header_and_error_value_semantics', () {
    expect(Http1ResponseHeadLimits(1024, 256, 8),
        Http1ResponseHeadLimits(1024, 256, 8));
    expect(Http1ResponseHeadLimits(1024, 256, 8).hashCode,
        Http1ResponseHeadLimits(1024, 256, 8).hashCode);
    expect(Http1ResponseHeadLimits(1024, 256, 8),
        isNot(Http1ResponseHeadLimits(1023, 256, 8)));
    expect(Http1ResponseHeadLimits(1024, 256, 8),
        isNot(Http1ResponseHeadLimits(1024, 255, 8)));
    expect(Http1ResponseHeadLimits(1024, 256, 8),
        isNot(Http1ResponseHeadLimits(1024, 256, 7)));
    expect(Http1ResponseHeadLimits(1024, 256, 8) == 'limits', isFalse);
    expect(
        Http1ResponseHeadLimits(1024, 256, 8).toString(),
        'Http1ResponseHeadLimits { maximum_head_bytes: 1024, '
        'maximum_line_bytes: 256, maximum_headers: 8 }');

    final head = decodeHttp1ResponseHead(
        Uint8List.fromList(
            'HTTP/1.1 200 OK\r\nContent-Type: text\r\n\r\n'.codeUnits),
        _limits());
    final same = decodeHttp1ResponseHead(
        Uint8List.fromList(
            'HTTP/1.1 200 OK\r\nContent-Type: text\r\n\r\n'.codeUnits),
        _limits());
    final first = head.headers[0];
    final firstAgain = same.headers[0];
    expect(first, firstAgain);
    expect(first.hashCode, firstAgain.hashCode);
    expect(
        first.toString(),
        'Http1ResponseHeader { name: "[REDACTED]", value: "[REDACTED]", '
        'name_length: 12, value_length: 4 }');
    final other = decodeHttp1ResponseHead(
            Uint8List.fromList(
                'HTTP/1.1 200 OK\r\nContent-Type: html\r\n\r\n'.codeUnits),
            _limits())
        .headers[0];
    expect(first, isNot(other));
    final renamed = decodeHttp1ResponseHead(
            Uint8List.fromList(
                'HTTP/1.1 200 OK\r\nX-Type: text\r\n\r\n'.codeUnits),
            _limits())
        .headers[0];
    expect(first, isNot(renamed));
    final shorter = decodeHttp1ResponseHead(
            Uint8List.fromList(
                'HTTP/1.1 200 OK\r\nContent-Type: tex\r\n\r\n'.codeUnits),
            _limits())
        .headers[0];
    expect(first, isNot(shorter));
    expect(first == 'header', isFalse);
    expect(
        head.toString(),
        'Http1ResponseHead { version: Http11, status_code: 200, '
        'reason_phrase: "[REDACTED]", header_count: 1, '
        'encoded_head: "[REDACTED]", body_tail: "[REDACTED]" }');
    final head10 = decodeHttp1ResponseHead(
        Uint8List.fromList('HTTP/1.0 200 OK\r\n\r\n'.codeUnits), _limits());
    expect(
        head10.toString(),
        'Http1ResponseHead { version: Http10, status_code: 200, '
        'reason_phrase: "[REDACTED]", header_count: 0, '
        'encoded_head: "[REDACTED]", body_tail: "[REDACTED]" }');

    expect(const InvalidLimits(), const InvalidLimits());
    expect(const IncompleteHead(), const IncompleteHead());
    expect(const HeadTooLong(), const HeadTooLong());
    expect(const InvalidLineEnding(), const InvalidLineEnding());
    expect(const LineTooLong(), const LineTooLong());
    expect(const InvalidVersion(), const InvalidVersion());
    expect(const InvalidStatusLine(), const InvalidStatusLine());
    expect(const InvalidStatusCode(), const InvalidStatusCode());
    expect(const InvalidReasonPhrase(), const InvalidReasonPhrase());
    expect(const TooManyHeaders(), const TooManyHeaders());
    expect(const ObsoleteLineFolding(), const ObsoleteLineFolding());
    expect(const MissingHeaderColon(), const MissingHeaderColon());
    expect(const EmptyHeaderName(), const EmptyHeaderName());
    expect(const InvalidHeaderName(), const InvalidHeaderName());
    expect(const InvalidHeaderValue(), const InvalidHeaderValue());
    expect(const IncompleteHead(), isNot(const HeadTooLong()));
    expect(const EmptyHeaderName(), isNot(const InvalidHeaderName()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const IncompleteHead().hashCode, const IncompleteHead().hashCode);
    expect(const HeadTooLong().hashCode, const HeadTooLong().hashCode);
    expect(
        const InvalidLineEnding().hashCode, const InvalidLineEnding().hashCode);
    expect(const LineTooLong().hashCode, const LineTooLong().hashCode);
    expect(const InvalidVersion().hashCode, const InvalidVersion().hashCode);
    expect(
        const InvalidStatusLine().hashCode, const InvalidStatusLine().hashCode);
    expect(
        const InvalidStatusCode().hashCode, const InvalidStatusCode().hashCode);
    expect(const InvalidReasonPhrase().hashCode,
        const InvalidReasonPhrase().hashCode);
    expect(const TooManyHeaders().hashCode, const TooManyHeaders().hashCode);
    expect(const ObsoleteLineFolding().hashCode,
        const ObsoleteLineFolding().hashCode);
    expect(const MissingHeaderColon().hashCode,
        const MissingHeaderColon().hashCode);
    expect(const EmptyHeaderName().hashCode, const EmptyHeaderName().hashCode);
    expect(
        const InvalidHeaderName().hashCode, const InvalidHeaderName().hashCode);
    expect(const InvalidHeaderValue().hashCode,
        const InvalidHeaderValue().hashCode);
  });

  test('header_name_token_table', () {
    // Every token class in one name: lower, digit, upper, and all
    // 15 symbol token bytes.
    final head = decodeHttp1ResponseHead(
        Uint8List.fromList(
            'HTTP/1.1 200 OK\r\na0Z!#\$%&\'*+-.^_`|~: v\r\n\r\n'.codeUnits),
        _limits());
    expect(head.headers[0].name.length, 18);
    // Every excluded delimiter, control, and non-ASCII byte fails.
    // Note: 0x09/0x20 first would fold, so every probe byte is
    // framed after a valid first byte.
    for (final byte in [
      0x00,
      0x09,
      0x1f,
      0x20,
      0x22,
      0x28,
      0x29,
      0x2c,
      0x2f,
      0x3b,
      0x3c,
      0x3d,
      0x3e,
      0x3f,
      0x40,
      0x5b,
      0x5c,
      0x5d,
      0x7b,
      0x7d,
      0x7f,
      0x80,
      0xff,
    ]) {
      final input = Uint8List.fromList([
        ...'HTTP/1.1 200 OK\r\nA'.codeUnits,
        byte,
        ...': v\r\n\r\n'.codeUnits,
      ]);
      expect(() => decodeHttp1ResponseHead(input, _limits()),
          throwsA(const InvalidHeaderName()));
    }
    // Bare line breaks fail framing before the name is examined.
    for (final byte in [0x0a, 0x0d]) {
      final input = Uint8List.fromList([
        ...'HTTP/1.1 200 OK\r\nA'.codeUnits,
        byte,
        ...': v\r\n\r\n'.codeUnits,
      ]);
      expect(() => decodeHttp1ResponseHead(input, _limits()),
          throwsA(const InvalidLineEnding()));
    }
  });

  test('header_value_byte_edges', () {
    // DEL is the only byte strictly between printable ASCII and
    // obs-text: rejected.
    expect(
        () => decodeHttp1ResponseHead(
            Uint8List.fromList([
              ...'HTTP/1.1 200 OK\r\nX: '.codeUnits,
              0x7f,
              0x0d,
              0x0a,
              0x0d,
              0x0a
            ]),
            _limits()),
        throwsA(const InvalidHeaderValue()));
    // Leading spaces trim like leading tabs.
    final head = decodeHttp1ResponseHead(
        Uint8List.fromList('HTTP/1.1 200 OK\r\nX:  v\r\n\r\n'.codeUnits),
        _limits());
    expect(head.headers[0].value, orderedEquals('v'.codeUnits));
  });

  test('name_matching_edges', () {
    final head = decodeHttp1ResponseHead(
        Uint8List.fromList(
            'HTTP/1.1 200 OK\r\nContent-Type: text\r\n\r\n'.codeUnits),
        _limits());
    final header = head.headers[0];
    // Uppercase expected names lowercase before comparing.
    expect(header.nameEqIgnoreAsciiCase('CONTENT-TYPE'.codeUnits), isTrue);
    // Same length but different bytes is not a match.
    expect(header.nameEqIgnoreAsciiCase('Content-Typo'.codeUnits), isFalse);
    expect(header.nameEqIgnoreAsciiCase('X-Type'.codeUnits), isFalse);
  });

  test('limit_edges', () {
    expect(maxHttp1ResponseHeaders, 64);
    expect(maxHttp1ResponseHeadBytes, 65535);
    expect(maxHttp1ResponseLineBytes, 8192);
    expect(() => Http1ResponseHeadLimits(-1, 1, 0),
        throwsA(const InvalidLimits()));
    expect(() => Http1ResponseHeadLimits(1, -1, 0),
        throwsA(const InvalidLimits()));
    expect(() => Http1ResponseHeadLimits(1, 1, -1), throwsArgumentError);
  });

  test('count_and_order_edges', () {
    // The 65th header fails the count even when malformed: the
    // count check runs before parsing.
    final many = 'HTTP/1.1 200 OK\r\n' +
        List<String>.filled(64, 'A: 1\r\n').join() +
        'Bad Name: x\r\n\r\n';
    expect(
        () => decodeHttp1ResponseHead(Uint8List.fromList(many.codeUnits),
            Http1ResponseHeadLimits(65535, 8192, 64)),
        throwsA(const TooManyHeaders()));
    // A full table still terminates cleanly on its CRLF.
    final full = 'HTTP/1.1 200 OK\r\n' +
        List<String>.filled(64, 'A: 1\r\n').join() +
        '\r\n';
    final head = decodeHttp1ResponseHead(Uint8List.fromList(full.codeUnits),
        Http1ResponseHeadLimits(65535, 8192, 64));
    expect(head.headers.length, 64);
  });
}
