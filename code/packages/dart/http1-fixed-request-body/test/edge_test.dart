/// Edge tests: exact diagnostics, value semantics, decimal
/// widths, name matching, and encode boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_fixed_request_body/http1_fixed_request_body.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart'
    as header_field;
import 'package:test/test.dart';

Http1FixedRequestBodyLimits _limits() => Http1FixedRequestBodyLimits(1 << 20);

header_field.Http1RequestHeaderFieldLimits _fieldLimits() =>
    header_field.Http1RequestHeaderFieldLimits(64, 64, 132);

header_field.Http1RequestHeaderField _field(List<int> name, List<int> value) =>
    header_field.validateHttp1RequestHeaderField(
        Uint8List.fromList(name), Uint8List.fromList(value), _fieldLimits());

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP/1 fixed request-body limits');
    expect(const BodyTooLong().toString(),
        'HTTP/1 fixed request body exceeds its byte limit');
    expect(const OutputTooSmall().toString(),
        'HTTP/1 fixed request content-length output is too small');
    expect(const NotContentLength().toString(),
        'HTTP/1 fixed request-body field is not Content-Length');
    expect(const ContentLengthMismatch().toString(),
        'HTTP/1 fixed request-body Content-Length does not match the exact body length');
  });

  test('limits_and_error_value_semantics', () {
    expect(
        Http1FixedRequestBodyLimits(4096), Http1FixedRequestBodyLimits(4096));
    expect(Http1FixedRequestBodyLimits(4096).hashCode,
        Http1FixedRequestBodyLimits(4096).hashCode);
    expect(Http1FixedRequestBodyLimits(4096),
        isNot(Http1FixedRequestBodyLimits(4095)));
    expect(Http1FixedRequestBodyLimits(4096) == 'limits', isFalse);
    expect(Http1FixedRequestBodyLimits(4096).toString(),
        'Http1FixedRequestBodyLimits { maximum_body_bytes: 4096 }');

    expect(const InvalidLimits(), const InvalidLimits());
    expect(const BodyTooLong(), const BodyTooLong());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const NotContentLength(), const NotContentLength());
    expect(const ContentLengthMismatch(), const ContentLengthMismatch());
    expect(const BodyTooLong(), isNot(const OutputTooSmall()));
    expect(const NotContentLength(), isNot(const ContentLengthMismatch()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const BodyTooLong().hashCode, const BodyTooLong().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(
        const NotContentLength().hashCode, const NotContentLength().hashCode);
    expect(const ContentLengthMismatch().hashCode,
        const ContentLengthMismatch().hashCode);
  });

  test('value_renderings_are_exact', () {
    final evidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('secret'.codeUnits), _limits());
    expect(
        evidence.toString(),
        'Http1FixedRequestBody { body: "[REDACTED]", body_length: 6, '
        'content_length_value_length: 1 }');
    final bound = bindHttp1FixedRequestContentLengthField(
        evidence, _field('Content-Length'.codeUnits, '6'.codeUnits));
    expect(
        bound.toString(),
        'Http1FixedRequestContentLengthField { body: "[REDACTED]", '
        'body_length: 6, field_name: "[REDACTED]", field_name_length: 14, '
        'field_value: "[REDACTED]", field_value_length: 1 }');
    expect(bound.body.contentLength, 6);
    expect(bound.field.name, orderedEquals('Content-Length'.codeUnits));
  });

  test('six_digit_widths', () {
    for (final length in [100000, 999999]) {
      final evidence = validateHttp1FixedRequestBody(Uint8List(length),
          Http1FixedRequestBodyLimits(maxHttp1FixedRequestBodyBytes));
      expect(evidence.contentLengthValueLength, 6);
      final output = Uint8List(7);
      expect(encodeHttp1FixedRequestContentLength(evidence, output),
          orderedEquals(length.toString().codeUnits));
    }
    expect(maxHttp1FixedRequestBodyBytes, 1048576);
    expect(maxHttp1FixedRequestContentLengthBytes, 7);
  });

  test('same_length_name_mismatch', () {
    final evidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('secret'.codeUnits), _limits());
    final field = _field('Xontent-Length'.codeUnits, '6'.codeUnits);
    expect(() => bindHttp1FixedRequestContentLengthField(evidence, field),
        throwsA(const NotContentLength()));
  });

  test('negative_limits_throw_argument_error', () {
    expect(() => Http1FixedRequestBodyLimits(-1), throwsArgumentError);
  });

  test('encode_exact_fit_and_view_borrows', () {
    final evidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('secret'.codeUnits), _limits());
    final exact = Uint8List(evidence.contentLengthValueLength);
    final encoded = encodeHttp1FixedRequestContentLength(evidence, exact);
    expect(encoded, orderedEquals('6'.codeUnits));
    exact[0] = 0x37;
    expect(encoded[0], 0x37);
  });
}
