/// Mirror tests for `coding_adventures_http1_request_line`:
/// the reference
/// `http1-request-line/tests/http1_request_line.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_line/http1_request_line.dart';
import 'package:test/test.dart';

Http1RequestLineLimits _limits() => Http1RequestLineLimits(16, 256, 300);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('validates_and_encodes_one_exact_http11_origin_form_line', () {
    final line = validateHttp1RequestLine(
      _bytes('POST'.codeUnits),
      _bytes('/oauth/token?mode=refresh'.codeUnits),
      Http1RequestVersion.http11,
      _limits(),
    );
    final output = Uint8List.fromList(List<int>.filled(300, 0xa5));
    final encoded = encodeHttp1RequestLine(line, output);

    expect(encoded,
        orderedEquals('POST /oauth/token?mode=refresh HTTP/1.1\r\n'.codeUnits));
    expect(line.method, orderedEquals('POST'.codeUnits));
    expect(line.target, orderedEquals('/oauth/token?mode=refresh'.codeUnits));
    expect(line.version, Http1RequestVersion.http11);
    expect(line.encodedLength, encoded.length);
    expect(output[encoded.length], 0xa5);
  });

  test('preserves_data_driven_token_methods_and_http10', () {
    final line = validateHttp1RequestLine(
      _bytes('CUSTOM-METHOD'.codeUnits),
      _bytes('/'.codeUnits),
      Http1RequestVersion.http10,
      _limits(),
    );
    final output = Uint8List(64);
    expect(encodeHttp1RequestLine(line, output),
        orderedEquals('CUSTOM-METHOD / HTTP/1.0\r\n'.codeUnits));
  });

  test('accepts_exact_origin_form_path_query_and_percent_encoding_grammar', () {
    final line = validateHttp1RequestLine(
      _bytes('GET'.codeUnits),
      _bytes('/a!\$&\'()*+,-._~;=:@/%2F?next=/b?c&value=%7e'.codeUnits),
      Http1RequestVersion.http11,
      _limits(),
    );
    expect(
        line.target,
        orderedEquals(
            '/a!\$&\'()*+,-._~;=:@/%2F?next=/b?c&value=%7e'.codeUnits));
  });

  test('validates_limit_construction_and_exposes_exact_ceilings', () {
    final limits = Http1RequestLineLimits(
      maxHttp1RequestMethodBytes,
      maxHttp1RequestTargetBytes,
      maxHttp1RequestLineBytes,
    );
    expect(limits.maximumMethodBytes, maxHttp1RequestMethodBytes);
    expect(limits.maximumTargetBytes, maxHttp1RequestTargetBytes);
    expect(limits.maximumLineBytes, maxHttp1RequestLineBytes);

    final invalid = [
      () => Http1RequestLineLimits(0, 1, 1),
      () => Http1RequestLineLimits(maxHttp1RequestMethodBytes + 1, 1, 1),
      () => Http1RequestLineLimits(1, 0, 1),
      () => Http1RequestLineLimits(1, maxHttp1RequestTargetBytes + 1, 1),
      () => Http1RequestLineLimits(1, 1, 0),
      () => Http1RequestLineLimits(1, 1, maxHttp1RequestLineBytes + 1),
    ];
    for (final thunk in invalid) {
      expect(thunk, throwsA(const InvalidLimits()));
    }
  });

  test('rejects_empty_oversized_and_non_token_methods', () {
    expect(
        () => validateHttp1RequestLine(_bytes([]), _bytes('/'.codeUnits),
            Http1RequestVersion.http11, _limits()),
        throwsA(const EmptyMethod()));
    expect(
        () => validateHttp1RequestLine(
            _bytes('METHOD-THAT-IS-TOO-LONG'.codeUnits),
            _bytes('/'.codeUnits),
            Http1RequestVersion.http11,
            _limits()),
        throwsA(const MethodTooLong()));
    for (final method in ['BAD METHOD', 'BAD\rMETHOD', 'BAD:METHOD']) {
      expect(
          () => validateHttp1RequestLine(_bytes(method.codeUnits),
              _bytes('/'.codeUnits), Http1RequestVersion.http11, _limits()),
          throwsA(const InvalidMethod()));
    }
  });

  test('rejects_non_origin_form_and_unsafe_targets', () {
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits), _bytes([]),
            Http1RequestVersion.http11, _limits()),
        throwsA(const EmptyTarget()));
    expect(
        () => validateHttp1RequestLine(
            _bytes('GET'.codeUnits),
            _bytes('https://provider.example/token'.codeUnits),
            Http1RequestVersion.http11,
            _limits()),
        throwsA(const TargetNotOriginForm()));
    final targets = [
      [0x2f, ...'token value'.codeUnits],
      [0x2f, ...'token#fragment'.codeUnits],
      [0x2f, ...'token\r\nInjected: value'.codeUnits],
      [0x2f, 0x74, 0x6f, 0x6b, 0x65, 0x6e, 0x7f],
      [0x2f, 0x61, 0x5c, 0x62],
      [0x2f, 0x61, 0x22, 0x62],
      [0x2f, 0x5b, 0x78, 0x5d],
      [0x2f, 0x78, 0x25, 0x47, 0x47],
      [0x2f, 0x78, 0x25, 0x32],
    ];
    for (final target in targets) {
      expect(
          () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
              _bytes(target), Http1RequestVersion.http11, _limits()),
          throwsA(const InvalidTarget()));
    }

    final oversized = List<int>.filled(_limits().maximumTargetBytes + 1, 0x61);
    oversized[0] = 0x2f;
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
            _bytes(oversized), Http1RequestVersion.http11, _limits()),
        throwsA(const TargetTooLong()));
  });

  test('enforces_complete_line_and_output_bounds_before_writing', () {
    final tight = Http1RequestLineLimits(16, 256, 16);
    expect(
        () => validateHttp1RequestLine(_bytes('GET'.codeUnits),
            _bytes('/token'.codeUnits), Http1RequestVersion.http11, tight),
        throwsA(const LineTooLong()));

    final line = validateHttp1RequestLine(_bytes('GET'.codeUnits),
        _bytes('/token'.codeUnits), Http1RequestVersion.http11, _limits());
    final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
    expect(() => encodeHttp1RequestLine(line, output),
        throwsA(const OutputTooSmall()));
    expect(output, orderedEquals(List<int>.filled(8, 0xa5)));
  });

  test('debug_and_errors_do_not_retain_or_render_request_bytes', () {
    final line = validateHttp1RequestLine(
      _bytes('SECRET-METHOD'.codeUnits),
      _bytes('/secret-target'.codeUnits),
      Http1RequestVersion.http11,
      _limits(),
    );
    final debug = line.toString();
    expect(debug.contains('SECRET-METHOD'), isFalse);
    expect(debug.contains('secret-target'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);

    try {
      validateHttp1RequestLine(
        _bytes('BAD METHOD'.codeUnits),
        _bytes('/secret-target'.codeUnits),
        Http1RequestVersion.http11,
        _limits(),
      );
      fail('expected an error');
    } on Http1RequestLineError catch (error) {
      expect(error.toString().contains('BAD METHOD'), isFalse);
      expect(error.toString().contains('secret-target'), isFalse);
    }
  });
}
