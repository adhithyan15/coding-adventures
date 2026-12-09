/// Mirror tests for `coding_adventures_http1_fixed_request_body`:
/// the reference
/// `http1-fixed-request-body/tests/http1_fixed_request_body.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_fixed_request_body/http1_fixed_request_body.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart'
    as header_field;
import 'package:test/test.dart';

Http1FixedRequestBodyLimits _limits() => Http1FixedRequestBodyLimits(4096);

header_field.Http1RequestHeaderFieldLimits _fieldLimits() =>
    header_field.Http1RequestHeaderFieldLimits(64, 64, 132);

header_field.Http1RequestHeaderField _field(List<int> name, List<int> value) =>
    header_field.validateHttp1RequestHeaderField(
        Uint8List.fromList(name), Uint8List.fromList(value), _fieldLimits());

void main() {
  test('binds_exact_body_to_one_canonical_content_length_field', () {
    final body = 'grant_type=refresh_token&refresh_token=secret'.codeUnits;
    final bodyEvidence =
        validateHttp1FixedRequestBody(Uint8List.fromList(body), _limits());
    final expectedLength = body.length.toString();
    final field = _field('Content-Length'.codeUnits, expectedLength.codeUnits);

    final bound = bindHttp1FixedRequestContentLengthField(bodyEvidence, field);

    expect(bound.body.body, orderedEquals(body));
    expect(bound.field.name, orderedEquals('Content-Length'.codeUnits));
    expect(bound.field.value, orderedEquals(expectedLength.codeUnits));
  });

  test('accepts_mixed_case_name_and_empty_body_canonical_zero', () {
    final bodyEvidence = validateHttp1FixedRequestBody(Uint8List(0), _limits());
    final field = _field('cOnTeNt-LeNgTh'.codeUnits, '0'.codeUnits);

    final bound = bindHttp1FixedRequestContentLengthField(bodyEvidence, field);

    expect(bound.body.body, orderedEquals(<int>[]));
    expect(bound.field.name, orderedEquals('cOnTeNt-LeNgTh'.codeUnits));
    expect(bound.field.value, orderedEquals('0'.codeUnits));
  });

  test('rejects_a_different_field_name_without_retaining_input', () {
    final bodyEvidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('secret'.codeUnits), _limits());
    final field = _field('X-Length'.codeUnits, '6'.codeUnits);

    try {
      bindHttp1FixedRequestContentLengthField(bodyEvidence, field);
      fail('expected an error');
    } on Http1FixedRequestContentLengthFieldError catch (error) {
      expect(error, const NotContentLength());
      expect(error.toString().contains('X-Length'), isFalse);
    }
  });

  test(
      'rejects_noncanonical_or_mismatched_content_length_without_retaining_value',
      () {
    for (final value in ['06', '5', '7', '+6', '']) {
      final bodyEvidence = validateHttp1FixedRequestBody(
          Uint8List.fromList('secret'.codeUnits), _limits());
      final field = _field('Content-Length'.codeUnits, value.codeUnits);

      try {
        bindHttp1FixedRequestContentLengthField(bodyEvidence, field);
        fail('expected an error');
      } on Http1FixedRequestContentLengthFieldError catch (error) {
        expect(error, const ContentLengthMismatch());
        expect(error.toString(),
            'HTTP/1 fixed request-body Content-Length does not match the exact body length');
      }
    }
  });

  test('bound_debug_redacts_body_and_field_bytes', () {
    final bodyEvidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('refresh_token=secret'.codeUnits), _limits());
    final field = _field('Content-Length'.codeUnits, '20'.codeUnits);
    final bound = bindHttp1FixedRequestContentLengthField(bodyEvidence, field);

    final debug = bound.toString();
    expect(debug.contains('refresh_token'), isFalse);
    expect(debug.contains('secret'), isFalse);
    expect(debug.contains('Content-Length'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);
  });

  test('binds_body_and_encodes_exact_shortest_content_length', () {
    final body = 'grant_type=refresh_token&refresh_token=secret'.codeUnits;
    final evidence =
        validateHttp1FixedRequestBody(Uint8List.fromList(body), _limits());
    final output = Uint8List.fromList(
        List<int>.filled(maxHttp1FixedRequestContentLengthBytes + 1, 0xa5));
    final encoded = encodeHttp1FixedRequestContentLength(evidence, output);
    final encodedLength = encoded.length;

    expect(encoded, orderedEquals(body.length.toString().codeUnits));
    expect(evidence.body, orderedEquals(body));
    expect(evidence.contentLength, body.length);
    expect(evidence.contentLengthValueLength, encodedLength);
    expect(output[encodedLength], 0xa5);
  });

  test('encodes_empty_body_as_zero', () {
    final evidence = validateHttp1FixedRequestBody(Uint8List(0), _limits());
    final output = Uint8List(1);
    expect(encodeHttp1FixedRequestContentLength(evidence, output),
        orderedEquals('0'.codeUnits));
  });

  test('encodes_every_decimal_width_without_leading_zeroes', () {
    for (final length in [0, 1, 9, 10, 99, 100, 999, 1000, 9999, 10000]) {
      final body = Uint8List(length);
      final maximum =
          Http1FixedRequestBodyLimits(maxHttp1FixedRequestBodyBytes);
      final evidence = validateHttp1FixedRequestBody(body, maximum);
      final output = Uint8List(maxHttp1FixedRequestContentLengthBytes);
      final encoded = encodeHttp1FixedRequestContentLength(evidence, output);
      expect(encoded, orderedEquals(length.toString().codeUnits));
      expect(encoded[0] != 0x30 || encoded.length == 1, isTrue);
    }
  });

  test('validates_zero_and_maximum_limits', () {
    final zero = Http1FixedRequestBodyLimits(0);
    expect(zero.maximumBodyBytes, 0);
    expect(() => validateHttp1FixedRequestBody(Uint8List(0), zero),
        returnsNormally);
    expect(
        () => validateHttp1FixedRequestBody(
            Uint8List.fromList('x'.codeUnits), zero),
        throwsA(const BodyTooLong()));

    final maximum = Http1FixedRequestBodyLimits(maxHttp1FixedRequestBodyBytes);
    expect(maximum.maximumBodyBytes, maxHttp1FixedRequestBodyBytes);
    final maximumBody = Uint8List(maxHttp1FixedRequestBodyBytes);
    final maximumEvidence = validateHttp1FixedRequestBody(maximumBody, maximum);
    final output = Uint8List(maxHttp1FixedRequestContentLengthBytes);
    expect(encodeHttp1FixedRequestContentLength(maximumEvidence, output),
        orderedEquals('1048576'.codeUnits));
    expect(() => Http1FixedRequestBodyLimits(maxHttp1FixedRequestBodyBytes + 1),
        throwsA(const InvalidLimits()));
  });

  test('rejects_body_above_caller_limit_without_retaining_payload', () {
    final body = 'secret-value'.codeUnits;
    final tight = Http1FixedRequestBodyLimits(body.length - 1);
    try {
      validateHttp1FixedRequestBody(Uint8List.fromList(body), tight);
      fail('expected an error');
    } on Http1FixedRequestBodyError catch (error) {
      expect(error, const BodyTooLong());
      expect(error.toString().contains('secret-value'), isFalse);
    }
  });

  test('leaves_undersized_output_unchanged', () {
    final body = Uint8List(100);
    final evidence = validateHttp1FixedRequestBody(body, _limits());
    final output = Uint8List.fromList(List<int>.filled(2, 0xa5));
    expect(() => encodeHttp1FixedRequestContentLength(evidence, output),
        throwsA(const OutputTooSmall()));
    expect(output, orderedEquals([0xa5, 0xa5]));
  });

  test('debug_redacts_potentially_sensitive_body', () {
    final evidence = validateHttp1FixedRequestBody(
        Uint8List.fromList('refresh_token=secret-value'.codeUnits), _limits());
    final debug = evidence.toString();
    expect(debug.contains('refresh_token'), isFalse);
    expect(debug.contains('secret-value'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);
  });
}
