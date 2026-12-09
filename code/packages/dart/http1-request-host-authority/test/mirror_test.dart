/// Mirror tests for `coding_adventures_http1_request_host_authority`:
/// the reference
/// `http1-request-host-authority/tests/http1_request_host_authority.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_host_authority/http1_request_host_authority.dart';
import 'package:test/test.dart';

Http1RequestHostAuthorityLimits _limits() =>
    Http1RequestHostAuthorityLimits(253, 259);

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('validates_and_encodes_lowercase_host_without_port', () {
    final authority = validateHttp1RequestHostAuthority(
        _bytes('provider.example'.codeUnits), null, _limits());
    final output = Uint8List.fromList(List<int>.filled(259, 0xa5));
    final encoded = encodeHttp1RequestHostAuthority(authority, output);
    final encodedLength = encoded.length;

    expect(encoded, orderedEquals('provider.example'.codeUnits));
    expect(authority.host, orderedEquals('provider.example'.codeUnits));
    expect(authority.port, isNull);
    expect(authority.encodedLength, encodedLength);
    expect(output[encodedLength], 0xa5);
  });

  test('canonicalizes_dns_case_and_encodes_exact_explicit_ports', () {
    final cases = [
      ('OAuth.Example', 1, 'oauth.example:1'),
      ('OAuth.Example', 443, 'oauth.example:443'),
      ('OAuth.Example', 8443, 'oauth.example:8443'),
      ('OAuth.Example', 65535, 'oauth.example:65535'),
    ];
    for (final (host, port, expected) in cases) {
      final authority = validateHttp1RequestHostAuthority(
          _bytes(host.codeUnits), port, _limits());
      final output = Uint8List(259);
      expect(encodeHttp1RequestHostAuthority(authority, output),
          orderedEquals(expected.codeUnits));
    }
  });

  test('accepts_data_driven_ldh_names_and_idna_alabels', () {
    for (final host in [
      'a.example',
      'token-api.provider.example',
      'xn--bcher-kva.example',
      '7.example',
    ]) {
      expect(
          () => validateHttp1RequestHostAuthority(
              _bytes(host.codeUnits), null, _limits()),
          returnsNormally);
    }
  });

  test('validates_limit_construction_and_exact_ceilings', () {
    final limits = Http1RequestHostAuthorityLimits(
      maxHttp1RequestHostNameBytes,
      maxHttp1RequestHostAuthorityBytes,
    );
    expect(limits.maximumHostBytes, maxHttp1RequestHostNameBytes);
    expect(limits.maximumAuthorityBytes, maxHttp1RequestHostAuthorityBytes);

    final invalid = [
      () => Http1RequestHostAuthorityLimits(0, 1),
      () =>
          Http1RequestHostAuthorityLimits(maxHttp1RequestHostNameBytes + 1, 1),
      () => Http1RequestHostAuthorityLimits(1, 0),
      () => Http1RequestHostAuthorityLimits(
          1, maxHttp1RequestHostAuthorityBytes + 1),
    ];
    for (final thunk in invalid) {
      expect(thunk, throwsA(const InvalidLimits()));
    }
  });

  test('rejects_empty_oversized_and_malformed_dns_names', () {
    expect(() => validateHttp1RequestHostAuthority(_bytes([]), null, _limits()),
        throwsA(const EmptyHost()));
    final oversized = List<int>.filled(maxHttp1RequestHostNameBytes + 1, 0x61);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes(oversized), null, _limits()),
        throwsA(const HostTooLong()));
    for (final host in ['.example', 'example.', 'two..dots']) {
      expect(
          () => validateHttp1RequestHostAuthority(
              _bytes(host.codeUnits), null, _limits()),
          throwsA(const EmptyLabel()));
    }
    final longLabel = List<int>.filled(64, 0x61);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes(longLabel), null, _limits()),
        throwsA(const LabelTooLong()));
  });

  test('rejects_uri_delimiters_ip_literals_unicode_and_invalid_labels', () {
    for (final host in [
      '-bad.example',
      'bad-.example',
      'under_score.example',
      'provider.example:443',
      'user@provider.example',
      'provider.example/path',
      'provider example',
      'provider\r\nexample',
      '[2001:db8::1]',
      'b\xc3\xbccher.example',
    ]) {
      expect(
          () => validateHttp1RequestHostAuthority(
              _bytes(host.codeUnits), null, _limits()),
          throwsA(const InvalidLabel()));
    }
    for (final host in [
      '192.0.2.1',
      '001.002.003.004',
      '127.1',
      '2130706433',
      '017700000001',
      '0x7f.0.0.1',
      '0X7F000001',
      '999.999.999.999',
    ]) {
      expect(
          () => validateHttp1RequestHostAuthority(
              _bytes(host.codeUnits), null, _limits()),
          throwsA(const IpLiteral()));
    }
  });

  test(
      'enforces_nonzero_port_authority_limit_and_output_capacity_before_writing',
      () {
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('example.test'.codeUnits), 0, _limits()),
        throwsA(const ZeroPort()));
    final tight = Http1RequestHostAuthorityLimits(253, 15);
    expect(
        () => validateHttp1RequestHostAuthority(
            _bytes('example.test'.codeUnits), 443, tight),
        throwsA(const AuthorityTooLong()));

    final authority = validateHttp1RequestHostAuthority(
        _bytes('example.test'.codeUnits), 443, _limits());
    final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
    expect(() => encodeHttp1RequestHostAuthority(authority, output),
        throwsA(const OutputTooSmall()));
    expect(output, orderedEquals(List<int>.filled(8, 0xa5)));
  });

  test('debug_and_errors_do_not_render_hostname_bytes', () {
    final authority = validateHttp1RequestHostAuthority(
        _bytes('private.provider.example'.codeUnits), 443, _limits());
    final debug = authority.toString();
    expect(debug.contains('private.provider.example'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);

    try {
      validateHttp1RequestHostAuthority(
        _bytes('private.provider.example/path'.codeUnits),
        null,
        _limits(),
      );
      fail('expected an error');
    } on Http1RequestHostAuthorityError catch (error) {
      expect(error.toString().contains('private.provider.example'), isFalse);
    }
  });
}
