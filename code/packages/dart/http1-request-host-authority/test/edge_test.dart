/// Edge tests: exact diagnostics, value semantics, literal
/// edges, port edges, and authority boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_host_authority/http1_request_host_authority.dart';
import 'package:test/test.dart';

Http1RequestHostAuthorityLimits _limits() =>
    Http1RequestHostAuthorityLimits(253, 259);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('error_message_text', () {
    expect(const InvalidLimits().toString(),
        'invalid HTTP/1 request Host authority limits');
    expect(
        const EmptyHost().toString(), 'HTTP/1 request Host DNS name is empty');
    expect(const HostTooLong().toString(),
        'HTTP/1 request Host DNS name exceeds its byte limit');
    expect(const EmptyLabel().toString(),
        'HTTP/1 request Host DNS name contains an empty label');
    expect(const LabelTooLong().toString(),
        'HTTP/1 request Host DNS label exceeds 63 bytes');
    expect(const InvalidLabel().toString(),
        'invalid HTTP/1 request Host DNS label');
    expect(const IpLiteral().toString(),
        'HTTP/1 request Host authority is an IP literal');
    expect(const ZeroPort().toString(),
        'HTTP/1 request Host authority port is zero');
    expect(const AuthorityTooLong().toString(),
        'HTTP/1 request Host authority exceeds its byte limit');
    expect(const OutputTooSmall().toString(),
        'HTTP/1 request Host authority output is too small');
  });

  test('limits_and_error_value_semantics', () {
    expect(Http1RequestHostAuthorityLimits(253, 259),
        Http1RequestHostAuthorityLimits(253, 259));
    expect(Http1RequestHostAuthorityLimits(253, 259).hashCode,
        Http1RequestHostAuthorityLimits(253, 259).hashCode);
    expect(Http1RequestHostAuthorityLimits(253, 259),
        isNot(Http1RequestHostAuthorityLimits(252, 259)));
    expect(Http1RequestHostAuthorityLimits(253, 259),
        isNot(Http1RequestHostAuthorityLimits(253, 258)));
    expect(Http1RequestHostAuthorityLimits(253, 259) == 'limits', isFalse);
    expect(
        Http1RequestHostAuthorityLimits(253, 259).toString(),
        'Http1RequestHostAuthorityLimits { maximum_host_bytes: 253, '
        'maximum_authority_bytes: 259 }');

    expect(const InvalidLimits(), const InvalidLimits());
    expect(const EmptyHost(), const EmptyHost());
    expect(const HostTooLong(), const HostTooLong());
    expect(const EmptyLabel(), const EmptyLabel());
    expect(const LabelTooLong(), const LabelTooLong());
    expect(const InvalidLabel(), const InvalidLabel());
    expect(const IpLiteral(), const IpLiteral());
    expect(const ZeroPort(), const ZeroPort());
    expect(const AuthorityTooLong(), const AuthorityTooLong());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const EmptyHost(), isNot(const EmptyLabel()));
    expect(const HostTooLong(), isNot(const AuthorityTooLong()));
    expect(const InvalidLimits().hashCode, const InvalidLimits().hashCode);
    expect(const EmptyHost().hashCode, const EmptyHost().hashCode);
    expect(const HostTooLong().hashCode, const HostTooLong().hashCode);
    expect(const EmptyLabel().hashCode, const EmptyLabel().hashCode);
    expect(const LabelTooLong().hashCode, const LabelTooLong().hashCode);
    expect(const InvalidLabel().hashCode, const InvalidLabel().hashCode);
    expect(const IpLiteral().hashCode, const IpLiteral().hashCode);
    expect(const ZeroPort().hashCode, const ZeroPort().hashCode);
    expect(
        const AuthorityTooLong().hashCode, const AuthorityTooLong().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
  });

  test('rendering_spells_ports_like_option_debug', () {
    final withPort = validateHttp1RequestHostAuthority(
        _bytes('example.test'.codeUnits), 443, _limits());
    expect(
        withPort.toString(),
        'Http1RequestHostAuthority { host: "[REDACTED]", host_length: 12, '
        'port: Some(443), encoded_length: 16 }');
    final withoutPort = validateHttp1RequestHostAuthority(
        _bytes('example.test'.codeUnits), null, _limits());
    expect(
        withoutPort.toString(),
        'Http1RequestHostAuthority { host: "[REDACTED]", host_length: 12, '
        'port: None, encoded_length: 12 }');
  });

  test('port_edges', () {
    // Two-digit ports complete the decimal-length table.
    final eighty = validateHttp1RequestHostAuthority(
        _bytes('example.test'.codeUnits), 80, _limits());
    expect(eighty.encodedLength, 12 + 1 + 2);
    final output = Uint8List(eighty.encodedLength);
    expect(encodeHttp1RequestHostAuthority(eighty, output),
        orderedEquals('example.test:80'.codeUnits));
    // Unrepresentable ports fail before any lane check runs.
    expect(() => validateHttp1RequestHostAuthority(_bytes([]), -1, _limits()),
        throwsArgumentError);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('example.test'.codeUnits), 65536, _limits()),
        throwsArgumentError);
    // Negative limits join the reference zero channel.
    expect(() => Http1RequestHostAuthorityLimits(-1, 1),
        throwsA(const InvalidLimits()));
    expect(() => Http1RequestHostAuthorityLimits(1, -1),
        throwsA(const InvalidLimits()));
  });

  test('numeric_literal_edges', () {
    // A bare `0x` prefix with no digits is not a literal.
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('0x.example'.codeUnits), null, _limits()),
        returnsNormally);
    // Neither is a `0x` prefix with a non-hex digit.
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('0xg.example'.codeUnits), null, _limits()),
        returnsNormally);
    // Five numeric components exceed the literal shape.
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('1.2.3.4.5'.codeUnits), null, _limits()),
        returnsNormally);
    // DNS validation runs before the literal check.
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('1.2.3.4.'.codeUnits), null, _limits()),
        throwsA(const EmptyLabel()));
    // Single-component and hex/decimal mixes are literals.
    for (final host in ['0x7f000001', '127.0x0.0.1', '0XABCDEF']) {
      expect(
          () => validateHttp1RequestHostAuthority(
              _bytes(host.codeUnits), null, _limits()),
          throwsA(const IpLiteral()));
    }
  });

  test('label_edges', () {
    // A 63-byte label fits exactly; single characters and digit
    // ends are fine.
    final label63 = List<int>.filled(63, 0x61);
    expect(
        validateHttp1RequestHostAuthority(
                _bytes([...label63, 0x2e, 0x62]), null, _limits())
            .encodedLength,
        63 + 1 + 1);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('a.b.c'.codeUnits), null, _limits()),
        returnsNormally);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('exampl3.4xample'.codeUnits), null, _limits()),
        returnsNormally);
    // A dash-only label fails the alphanumeric ends.
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('-.example'.codeUnits), null, _limits()),
        throwsA(const InvalidLabel()));
  });

  test('authority_boundaries', () {
    // A 253-byte DNS name (63.63.63.61) with a 5-digit port fills
    // the 259-byte authority exactly.
    final name = _bytes([
      ...List<int>.filled(63, 0x61),
      0x2e,
      ...List<int>.filled(63, 0x62),
      0x2e,
      ...List<int>.filled(63, 0x63),
      0x2e,
      ...List<int>.filled(61, 0x64),
    ]);
    expect(name.length, 253);
    final full = validateHttp1RequestHostAuthority(name, 12345, _limits());
    expect(full.encodedLength, 259);
    final output = Uint8List(259);
    final encoded = encodeHttp1RequestHostAuthority(full, output);
    expect(encoded.length, 259);
    expect(encoded.sublist(253), orderedEquals(':12345'.codeUnits));
    // One authority byte less fails the complete line.
    final tight = Http1RequestHostAuthorityLimits(253, 258);
    expect(() => validateHttp1RequestHostAuthority(name, 12345, tight),
        throwsA(const AuthorityTooLong()));
  });
}
