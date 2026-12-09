/// Edge tests: exact diagnostics, value semantics, byte tables,
/// percent/query edges, and line boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_line/http1_request_line.dart';
import 'package:test/test.dart';

Http1RequestLineLimits _limits() => Http1RequestLineLimits(16, 256, 300);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('error_message_text', () {
    expect(
        const InvalidLimits().toString(), 'invalid HTTP/1 request-line limits');
    expect(const EmptyMethod().toString(), 'HTTP/1 request method is empty');
    expect(const MethodTooLong().toString(),
        'HTTP/1 request method exceeds its byte limit');
    expect(const InvalidMethod().toString(), 'invalid HTTP/1 request method');
    expect(const EmptyTarget().toString(), 'HTTP/1 request target is empty');
    expect(const TargetTooLong().toString(),
        'HTTP/1 request target exceeds its byte limit');
    expect(const TargetNotOriginForm().toString(),
        'HTTP/1 request target is not origin-form');
    expect(const InvalidTarget().toString(), 'invalid HTTP/1 request target');
    expect(const LineTooLong().toString(),
        'HTTP/1 request line exceeds its byte limit');
    expect(const OutputTooSmall().toString(),
        'HTTP/1 request-line output is too small');
  });

  test('limits_and_error_value_semantics', () {
    expect(Http1RequestLineLimits(16, 256, 300),
        Http1RequestLineLimits(16, 256, 300));
    expect(Http1RequestLineLimits(16, 256, 300).hashCode,
        Http1RequestLineLimits(16, 256, 300).hashCode);
    expect(Http1RequestLineLimits(16, 256, 300),
        isNot(Http1RequestLineLimits(15, 256, 300)));
    expect(Http1RequestLineLimits(16, 256, 300),
        isNot(Http1RequestLineLimits(16, 255, 300)));
    expect(Http1RequestLineLimits(16, 256, 300),
        isNot(Http1RequestLineLimits(16, 256, 299)));
    expect(Http1RequestLineLimits(16, 256, 300) == 'limits', isFalse);
    expect(
        Http1RequestLineLimits(16, 256, 300).toString(),
        'Http1RequestLineLimits { maximum_method_bytes: 16, '
        'maximum_target_bytes: 256, maximum_line_bytes: 300 }');

    expect(const InvalidLimits(), const InvalidLimits());
    expect(const EmptyMethod(), const EmptyMethod());
    expect(const MethodTooLong(), const MethodTooLong());
    expect(const InvalidMethod(), const InvalidMethod());
    expect(const EmptyTarget(), const EmptyTarget());
    expect(const TargetTooLong(), const TargetTooLong());
    expect(const TargetNotOriginForm(), const TargetNotOriginForm());
    expect(const InvalidTarget(), const InvalidTarget());
    expect(const LineTooLong(), const LineTooLong());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const EmptyMethod(), isNot(const EmptyTarget()));
    expect(const MethodTooLong(), isNot(const TargetTooLong()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const EmptyMethod().hashCode, const EmptyMethod().hashCode);
    expect(const MethodTooLong().hashCode, const MethodTooLong().hashCode);
    expect(const InvalidMethod().hashCode, const InvalidMethod().hashCode);
    expect(const EmptyTarget().hashCode, const EmptyTarget().hashCode);
    expect(const TargetTooLong().hashCode, const TargetTooLong().hashCode);
    expect(const TargetNotOriginForm().hashCode,
        const TargetNotOriginForm().hashCode);
    expect(const InvalidTarget().hashCode, const InvalidTarget().hashCode);
    expect(const LineTooLong().hashCode, const LineTooLong().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
  });

  test('rendering_spells_both_versions', () {
    final line11 = validateHttp1RequestLine(_bytes('GET'.codeUnits),
        _bytes('/token'.codeUnits), Http1RequestVersion.http11, _limits());
    expect(
        line11.toString(),
        'Http1RequestLine { method: "[REDACTED]", method_length: 3, '
        'target: "[REDACTED]", target_length: 6, version: Http11, '
        'encoded_length: 21 }');
    final line10 = validateHttp1RequestLine(_bytes('GET'.codeUnits),
        _bytes('/token'.codeUnits), Http1RequestVersion.http10, _limits());
    expect(
        line10.toString(),
        'Http1RequestLine { method: "[REDACTED]", method_length: 3, '
        'target: "[REDACTED]", target_length: 6, version: Http10, '
        'encoded_length: 21 }');
  });

  test('method_token_table', () {
    final repo = Http1RequestLineLimits(32, 8192, 8192);
    // Every token class in one method: lower, digit, upper, and
    // all 15 symbol token bytes.
    final all = validateHttp1RequestLine(
        _bytes('a0Z!#\$%&\'*+-.^_`|~'.codeUnits),
        _bytes('/'.codeUnits),
        Http1RequestVersion.http11,
        repo);
    expect(all.method.length, 18);
    // Every excluded delimiter, control, and non-ASCII byte fails.
    for (final byte in [
      0x00,
      0x09,
      0x0a,
      0x0d,
      0x1f,
      0x20,
      0x22,
      0x28,
      0x29,
      0x2c,
      0x2f,
      0x3a,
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
      expect(
          () => validateHttp1RequestLine(_bytes([0x41, byte]),
              _bytes('/'.codeUnits), Http1RequestVersion.http11, repo),
          throwsA(const InvalidMethod()));
    }
  });

  test('percent_and_query_edges', () {
    // A bad second hex digit fails like a bad first one.
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
            _bytes('/x%2G'.codeUnits), Http1RequestVersion.http11, _limits()),
        throwsA(const InvalidTarget()));
    // Lowercase escapes and a bare '%' tail.
    expect(
        validateHttp1RequestLine(
                _bytes('GET'.codeUnits),
                _bytes('/x%4a'.codeUnits),
                Http1RequestVersion.http11,
                _limits())
            .encodedLength,
        3 + 5 + 12);
    for (final target in ['/x%', '/%']) {
      expect(
          () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
              _bytes(target.codeUnits), Http1RequestVersion.http11, _limits()),
          throwsA(const InvalidTarget()));
    }
    // An escape-shaped target that misses origin-form fails shape first.
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
            _bytes('%41'.codeUnits), Http1RequestVersion.http11, _limits()),
        throwsA(const TargetNotOriginForm()));
    // Empty and repeated queries are valid.
    for (final target in ['/?', '/a?b?c']) {
      expect(
          () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
              _bytes(target.codeUnits), Http1RequestVersion.http11, _limits()),
          returnsNormally);
    }
  });

  test('limit_edges', () {
    expect(maxHttp1RequestMethodBytes, 32);
    expect(maxHttp1RequestTargetBytes, 8192);
    expect(maxHttp1RequestLineBytes, 8192);
    expect(
        () => Http1RequestLineLimits(-1, 1, 1), throwsA(const InvalidLimits()));
    expect(
        () => Http1RequestLineLimits(1, -1, 1), throwsA(const InvalidLimits()));
    expect(
        () => Http1RequestLineLimits(1, 1, -1), throwsA(const InvalidLimits()));
  });

  test('exact_line_boundaries', () {
    // 3 + 8 + 12 == 23 fits exactly.
    final exact = Http1RequestLineLimits(16, 256, 23);
    final line = validateHttp1RequestLine(_bytes('GET'.codeUnits),
        _bytes('/1234567'.codeUnits), Http1RequestVersion.http11, exact);
    expect(line.encodedLength, 23);
    // One line byte less fails the complete line.
    final tight = Http1RequestLineLimits(16, 256, 22);
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
            _bytes('/1234567'.codeUnits), Http1RequestVersion.http11, tight),
        throwsA(const LineTooLong()));
  });

  test('encode_exact_fit_and_view_borrows', () {
    final line = validateHttp1RequestLine(_bytes('GET'.codeUnits),
        _bytes('/token'.codeUnits), Http1RequestVersion.http11, _limits());
    final exact = Uint8List(line.encodedLength);
    final encoded = encodeHttp1RequestLine(line, exact);
    expect(encoded, orderedEquals('GET /token HTTP/1.1\r\n'.codeUnits));
    exact[0] = 0x58;
    expect(encoded[0], 0x58);
  });
}
