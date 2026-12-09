/// Edge tests: exact diagnostics, value semantics, token/value
/// byte tables, limit edges, and encode boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';
import 'package:test/test.dart';

Http1RequestHeaderFieldLimits _limits() =>
    Http1RequestHeaderFieldLimits(64, 512, 580);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP/1 request-header field limits');
    expect(const EmptyName().toString(),
        'HTTP/1 request-header field name is empty');
    expect(const NameTooLong().toString(),
        'HTTP/1 request-header field name exceeds its byte limit');
    expect(const InvalidName().toString(),
        'invalid HTTP/1 request-header field name');
    expect(const ValueTooLong().toString(),
        'HTTP/1 request-header field value exceeds its byte limit');
    expect(const InvalidValue().toString(),
        'invalid HTTP/1 request-header field value');
    expect(const ValueHasOuterWhitespace().toString(),
        'HTTP/1 request-header field value has outer whitespace');
    expect(const LineTooLong().toString(),
        'HTTP/1 request-header field line exceeds its byte limit');
    expect(const OutputTooSmall().toString(),
        'HTTP/1 request-header field output is too small');
  });

  test('limits_and_error_value_semantics', () {
    expect(Http1RequestHeaderFieldLimits(64, 512, 580),
        Http1RequestHeaderFieldLimits(64, 512, 580));
    expect(Http1RequestHeaderFieldLimits(64, 512, 580).hashCode,
        Http1RequestHeaderFieldLimits(64, 512, 580).hashCode);
    expect(Http1RequestHeaderFieldLimits(64, 512, 580),
        isNot(Http1RequestHeaderFieldLimits(63, 512, 580)));
    expect(Http1RequestHeaderFieldLimits(64, 512, 580),
        isNot(Http1RequestHeaderFieldLimits(64, 511, 580)));
    expect(Http1RequestHeaderFieldLimits(64, 512, 580),
        isNot(Http1RequestHeaderFieldLimits(64, 512, 579)));
    expect(Http1RequestHeaderFieldLimits(64, 512, 580) == 'limits', isFalse);
    expect(
        Http1RequestHeaderFieldLimits(64, 512, 580).toString(),
        'Http1RequestHeaderFieldLimits { maximum_name_bytes: 64, '
        'maximum_value_bytes: 512, maximum_line_bytes: 580 }');

    expect(const InvalidLimits(), const InvalidLimits());
    expect(const EmptyName(), const EmptyName());
    expect(const NameTooLong(), const NameTooLong());
    expect(const InvalidName(), const InvalidName());
    expect(const ValueTooLong(), const ValueTooLong());
    expect(const InvalidValue(), const InvalidValue());
    expect(const ValueHasOuterWhitespace(), const ValueHasOuterWhitespace());
    expect(const LineTooLong(), const LineTooLong());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const EmptyName(), isNot(const InvalidName()));
    expect(const NameTooLong(), isNot(const ValueTooLong()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const EmptyName().hashCode, const EmptyName().hashCode);
    expect(const NameTooLong().hashCode, const NameTooLong().hashCode);
    expect(const InvalidName().hashCode, const InvalidName().hashCode);
    expect(const ValueTooLong().hashCode, const ValueTooLong().hashCode);
    expect(const InvalidValue().hashCode, const InvalidValue().hashCode);
    expect(const ValueHasOuterWhitespace().hashCode,
        const ValueHasOuterWhitespace().hashCode);
    expect(const LineTooLong().hashCode, const LineTooLong().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
  });

  test('token_byte_table', () {
    // Every tchar class in one name: digits, upper, lower, and all
    // 15 symbol token bytes.
    final all = _bytes('aZ0!#\$%&\'*+-.^_`|~'.codeUnits);
    final field =
        validateHttp1RequestHeaderField(all, _bytes([0x41]), _limits());
    expect(field.name, orderedEquals(all));
    // Every excluded delimiter, control, and non-ASCII byte fails.
    final excluded = [
      0x00,
      0x08,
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
    ];
    for (final byte in excluded) {
      expect(
          () => validateHttp1RequestHeaderField(
              _bytes([0x41, byte]), _bytes([0x41]), _limits()),
          throwsA(const InvalidName()));
    }
  });

  test('field_value_byte_table', () {
    // Every admissible value byte in one value: tab plus
    // 0x20..0x7e, framed by non-whitespace ends.
    final all = _bytes([0x41, 0x09, for (var b = 0x20; b <= 0x7e; b++) b]);
    final field =
        validateHttp1RequestHeaderField(_bytes([0x41]), all, _limits());
    expect(field.value, orderedEquals(all));
    // Every other byte fails, framed so outer whitespace cannot win.
    for (final byte in [
      for (var b = 0x00; b <= 0x08; b++) b,
      for (var b = 0x0a; b <= 0x1f; b++) b,
      0x7f,
      for (var b = 0x80; b <= 0xff; b++) b,
    ]) {
      expect(
          () => validateHttp1RequestHeaderField(
              _bytes([0x41]), _bytes([0x41, byte, 0x42]), _limits()),
          throwsA(const InvalidValue()));
    }
  });

  test('limit_edges', () {
    expect(maxHttp1RequestHeaderNameBytes, 256);
    expect(maxHttp1RequestHeaderValueBytes, 8192);
    expect(maxHttp1RequestHeaderLineBytes, 8192);
    // Negative name/line ceilings join the reference zero channel.
    expect(() => Http1RequestHeaderFieldLimits(-1, 0, 1),
        throwsA(const InvalidLimits()));
    expect(() => Http1RequestHeaderFieldLimits(1, 0, -1),
        throwsA(const InvalidLimits()));
    // A zero value ceiling is valid; only the empty value fits.
    final zeroValue = Http1RequestHeaderFieldLimits(64, 0, 580);
    expect(
        validateHttp1RequestHeaderField(_bytes([0x41]), _bytes([]), zeroValue)
            .encodedLength,
        1 + 0 + 4);
    expect(
        () => validateHttp1RequestHeaderField(
            _bytes([0x41]), _bytes([0x42]), zeroValue),
        throwsA(const ValueTooLong()));
    // A negative value ceiling is unrepresentable, not over-ceiling.
    expect(
        () => Http1RequestHeaderFieldLimits(64, -1, 580), throwsArgumentError);
  });

  test('exact_line_boundaries', () {
    final name = List<int>.filled(64, 0x61);
    final value = List<int>.filled(512, 0x62);
    // 64 + 512 + 4 == 580 fits exactly.
    final field =
        validateHttp1RequestHeaderField(_bytes(name), _bytes(value), _limits());
    expect(field.encodedLength, 580);
    // One line byte less fails the complete line, not the value.
    final tight = Http1RequestHeaderFieldLimits(64, 512, 579);
    expect(
        () =>
            validateHttp1RequestHeaderField(_bytes(name), _bytes(value), tight),
        throwsA(const LineTooLong()));
    // The repository limits fit a full 256-byte name with a
    // 7932-byte value: 256 + 7932 + 4 == 8192.
    final repo = Http1RequestHeaderFieldLimits(256, 8192, 8192);
    final max = validateHttp1RequestHeaderField(
        _bytes(List<int>.filled(256, 0x61)),
        _bytes(List<int>.filled(7932, 0x62)),
        repo);
    expect(max.encodedLength, 8192);
  });

  test('encode_exact_fit_and_view_borrows', () {
    final field = validateHttp1RequestHeaderField(
        _bytes('Host'.codeUnits), _bytes('value'.codeUnits), _limits());
    // An exactly-sized output is fully written.
    final exact = Uint8List(field.encodedLength);
    final encoded = encodeHttp1RequestHeaderField(field, exact);
    expect(encoded, orderedEquals('Host: value\r\n'.codeUnits));
    // The returned slice borrows the output.
    exact[0] = 0x58;
    expect(encoded[0], 0x58);
    // A short output is left untouched.
    final short =
        Uint8List.fromList(List<int>.filled(field.encodedLength - 1, 0xa5));
    expect(() => encodeHttp1RequestHeaderField(field, short),
        throwsA(const OutputTooSmall()));
    expect(short, orderedEquals(List<int>.filled(short.length, 0xa5)));
  });
}
