/// Mirror tests for `coding_adventures_http1_request_header_field`:
/// the reference
/// `http1-request-header-field/tests/http1_request_header_field.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';
import 'package:test/test.dart';

Http1RequestHeaderFieldLimits _limits() =>
    Http1RequestHeaderFieldLimits(64, 512, 580);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('validates_and_encodes_one_exact_field_line', () {
    final field = validateHttp1RequestHeaderField(_bytes('Host'.codeUnits),
        _bytes('provider.example'.codeUnits), _limits());
    final output = Uint8List.fromList(List<int>.filled(580, 0xa5));
    final encoded = encodeHttp1RequestHeaderField(field, output);
    final encodedLength = encoded.length;

    expect(encoded, orderedEquals('Host: provider.example\r\n'.codeUnits));
    expect(field.name, orderedEquals('Host'.codeUnits));
    expect(field.value, orderedEquals('provider.example'.codeUnits));
    expect(field.encodedLength, encodedLength);
    expect(output[encodedLength], 0xa5);
  });

  test('preserves_data_driven_token_names_empty_values_and_internal_whitespace',
      () {
    final output = Uint8List(128);
    final empty = validateHttp1RequestHeaderField(
        _bytes('X-Custom'.codeUnits), _bytes([]), _limits());
    expect(encodeHttp1RequestHeaderField(empty, output),
        orderedEquals('X-Custom: \r\n'.codeUnits));

    final spaced = validateHttp1RequestHeaderField(_bytes('X-Custom'.codeUnits),
        _bytes('one two\tthree'.codeUnits), _limits());
    expect(encodeHttp1RequestHeaderField(spaced, output),
        orderedEquals('X-Custom: one two\tthree\r\n'.codeUnits));
  });

  test('validates_limit_construction_and_exposes_exact_ceilings', () {
    final limits = Http1RequestHeaderFieldLimits(
      maxHttp1RequestHeaderNameBytes,
      maxHttp1RequestHeaderValueBytes,
      maxHttp1RequestHeaderLineBytes,
    );
    expect(limits.maximumNameBytes, maxHttp1RequestHeaderNameBytes);
    expect(limits.maximumValueBytes, maxHttp1RequestHeaderValueBytes);
    expect(limits.maximumLineBytes, maxHttp1RequestHeaderLineBytes);

    final invalid = [
      () => Http1RequestHeaderFieldLimits(0, 0, 1),
      () => Http1RequestHeaderFieldLimits(
          maxHttp1RequestHeaderNameBytes + 1, 0, 1),
      () => Http1RequestHeaderFieldLimits(
          1, maxHttp1RequestHeaderValueBytes + 1, 1),
      () => Http1RequestHeaderFieldLimits(1, 0, 0),
      () => Http1RequestHeaderFieldLimits(
          1, 0, maxHttp1RequestHeaderLineBytes + 1),
    ];
    for (final thunk in invalid) {
      expect(thunk, throwsA(const InvalidLimits()));
    }
  });

  test('rejects_empty_oversized_and_non_token_names', () {
    expect(
        () => validateHttp1RequestHeaderField(
            _bytes([]), _bytes('value'.codeUnits), _limits()),
        throwsA(const EmptyName()));
    final oversized = List<int>.filled(_limits().maximumNameBytes + 1, 0x61);
    expect(
        () => validateHttp1RequestHeaderField(
            _bytes(oversized), _bytes('value'.codeUnits), _limits()),
        throwsA(const NameTooLong()));
    for (final name in ['Bad Name', 'Bad:Name', 'Bad\r\nName']) {
      expect(
          () => validateHttp1RequestHeaderField(
              _bytes(name.codeUnits), _bytes('value'.codeUnits), _limits()),
          throwsA(const InvalidName()));
    }
  });

  test('rejects_unsafe_non_ascii_and_outer_whitespace_values', () {
    for (final value in [
      'bad\r\nInjected: value',
      'bad\x00value',
      'bad\x7fvalue',
      'bad\x80value',
    ]) {
      expect(
          () => validateHttp1RequestHeaderField(
              _bytes('X-Test'.codeUnits), _bytes(value.codeUnits), _limits()),
          throwsA(const InvalidValue()));
    }
    for (final value in [
      ' leading',
      'trailing ',
      '\tleading',
      'trailing\t',
    ]) {
      expect(
          () => validateHttp1RequestHeaderField(
              _bytes('X-Test'.codeUnits), _bytes(value.codeUnits), _limits()),
          throwsA(const ValueHasOuterWhitespace()));
    }

    final oversized = List<int>.filled(_limits().maximumValueBytes + 1, 0x61);
    expect(
        () => validateHttp1RequestHeaderField(
            _bytes('X-Test'.codeUnits), _bytes(oversized), _limits()),
        throwsA(const ValueTooLong()));
  });

  test('enforces_complete_line_and_output_bounds_before_writing', () {
    final tight = Http1RequestHeaderFieldLimits(16, 16, 8);
    expect(
        () => validateHttp1RequestHeaderField(
            _bytes('Host'.codeUnits), _bytes('value'.codeUnits), tight),
        throwsA(const LineTooLong()));

    final field = validateHttp1RequestHeaderField(
        _bytes('Host'.codeUnits), _bytes('value'.codeUnits), _limits());
    final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
    expect(() => encodeHttp1RequestHeaderField(field, output),
        throwsA(const OutputTooSmall()));
    expect(output, orderedEquals(List<int>.filled(8, 0xa5)));
  });

  test('debug_and_errors_do_not_render_potentially_sensitive_field_bytes', () {
    final field = validateHttp1RequestHeaderField(
        _bytes('Authorization'.codeUnits),
        _bytes('Bearer [REDACTED]'.codeUnits),
        _limits());
    final debug = field.toString();
    expect(debug.contains('Authorization'), isFalse);
    expect(debug.contains('secret-value'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);

    try {
      validateHttp1RequestHeaderField(
        _bytes('Authorization'.codeUnits),
        _bytes('Bearer [REDACTED]\r\nInjected: true'.codeUnits),
        _limits(),
      );
      fail('expected an error');
    } on Http1RequestHeaderFieldError catch (error) {
      expect(error.toString().contains('Authorization'), isFalse);
      expect(error.toString().contains('secret-value'), isFalse);
    }
  });
}
