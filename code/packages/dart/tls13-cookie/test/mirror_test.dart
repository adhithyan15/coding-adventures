/// Mirror tests for `coding_adventures_tls13_cookie`:
/// the reference
/// `tls13-cookie/tests/tls13_cookie.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cookie/tls13_cookie.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('decodes_one_exact_nonempty_cookie', () {
    final encoded = _bytes([0x00, 0x04, 0xde, 0xad, 0xbe, 0xef]);
    final cookie = decodeCookie(encoded, CookieLimits(8));

    expect(cookie.extensionData, orderedEquals(encoded));
    expect(cookie.cookie, orderedEquals([0xde, 0xad, 0xbe, 0xef]));
    expect(cookie.length, 4);
    expect(cookie.isEmpty, isFalse);
  });

  test('encodes_atomically_and_leaves_extra_capacity_untouched', () {
    final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
    final encoded =
        encodeCookie(_bytes([0x11, 0x22, 0x33]), CookieLimits(8), output);

    expect(
        encoded.extensionData, orderedEquals([0x00, 0x03, 0x11, 0x22, 0x33]));
    expect(encoded.cookie, orderedEquals([0x11, 0x22, 0x33]));
    expect(output.sublist(5), orderedEquals([0xa5, 0xa5, 0xa5]));
  });

  test('validates_limits', () {
    expect(() => CookieLimits(0), throwsA(const InvalidMaximumCookieLength()));
    expect(() => CookieLimits(maxCookieLength + 1),
        throwsA(const InvalidMaximumCookieLength()));
    expect(CookieLimits(maxCookieLength).maximumCookieLength, maxCookieLength);
    expect(cookieLengthPrefix, 2);
  });

  test('rejects_malformed_and_over_policy_decoding', () {
    final limits = CookieLimits(4);

    final cases = [
      (<int>[], const TruncatedLength()),
      ([0x00], const TruncatedLength()),
      ([0x00, 0x00], const EmptyCookie()),
      ([0x00, 0x05], const CookieTooLong()),
      ([0x00, 0x03, 1, 2], const LengthMismatch()),
      ([0x00, 0x02, 1, 2, 3], const LengthMismatch()),
    ];
    for (final (input, expected) in cases) {
      expect(() => decodeCookie(_bytes(input), limits), throwsA(expected));
    }
  });

  test('encoding_failures_do_not_change_output', () {
    final limits = CookieLimits(3);
    final output = Uint8List.fromList(List<int>.filled(4, 0x6c));

    expect(() => encodeCookie(_bytes([]), limits, output),
        throwsA(const EmptyCookie()));
    expect(output, orderedEquals(List<int>.filled(4, 0x6c)));
    expect(() => encodeCookie(_bytes([1, 2, 3, 4]), limits, output),
        throwsA(const CookieTooLong()));
    expect(output, orderedEquals(List<int>.filled(4, 0x6c)));
    expect(() => encodeCookie(_bytes([1, 2, 3]), limits, output),
        throwsA(const OutputTooSmall()));
    expect(output, orderedEquals(List<int>.filled(4, 0x6c)));
  });

  test('binds_the_exact_retry_cookie_echo', () {
    final limits = CookieLimits(8);
    final retryData = _bytes([0x00, 0x03, 1, 2, 3]);
    final clientData = _bytes([0x00, 0x03, 1, 2, 3]);
    final retry = decodeCookie(retryData, limits);
    final client = decodeCookie(clientData, limits);
    final echoed = bindCookieEcho(retry, client);

    expect(echoed.helloRetryRequest.extensionData, orderedEquals(retryData));
    expect(echoed.clientHello.extensionData, orderedEquals(clientData));
  });

  test('rejects_a_changed_retry_cookie_echo', () {
    final limits = CookieLimits(8);
    final retry = decodeCookie(_bytes([0x00, 0x03, 1, 2, 3]), limits);
    final client = decodeCookie(_bytes([0x00, 0x03, 1, 2, 4]), limits);

    expect(() => bindCookieEcho(retry, client), throwsA(const EchoMismatch()));
  });

  test('accepts_the_wire_format_maximum', () {
    final limits = CookieLimits(maxCookieLength);
    final value = Uint8List.fromList(List<int>.filled(maxCookieLength, 0x3c));
    final output = Uint8List(cookieLengthPrefix + maxCookieLength);
    final encoded = encodeCookie(value, limits, output);

    expect(encoded.extensionData.sublist(0, 2), orderedEquals([0xff, 0xff]));
    expect(encoded.cookie, orderedEquals(value));
    expect(decodeCookie(encoded.extensionData, limits).cookie,
        orderedEquals(value));
  });

  test('diagnostics_do_not_expose_cookie_data_or_lengths', () {
    final limits = CookieLimits(4);
    final retry =
        decodeCookie(_bytes([0x00, 0x04, 0xde, 0xad, 0xbe, 0xef]), limits);
    final client =
        decodeCookie(_bytes([0x00, 0x04, 0xde, 0xad, 0xbe, 0xef]), limits);
    final echoed = bindCookieEcho(retry, client);

    expect(echoed.helloRetryRequest.toString(), 'Tls13Cookie');
    expect(echoed.toString(), 'EchoedCookie');

    final errors = [
      const InvalidMaximumCookieLength(),
      const TruncatedLength(),
      const EmptyCookie(),
      const CookieTooLong(),
      const LengthMismatch(),
      const OutputTooSmall(),
      const EchoMismatch(),
    ];
    for (final error in errors) {
      for (final forbidden in ['222', '173', '190', '239', '65535']) {
        expect(error.toString().contains(forbidden), isFalse);
      }
    }
  });
}
