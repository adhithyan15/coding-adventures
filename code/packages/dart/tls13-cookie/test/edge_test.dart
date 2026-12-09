/// Edge tests: exact diagnostics, value semantics, check
/// ordering, limit edges, and borrow pinning.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cookie/tls13_cookie.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('error_message_text', () {
    expect(const InvalidMaximumCookieLength().toString(),
        'invalid maximum TLS cookie length');
    expect(const TruncatedLength().toString(), 'truncated TLS cookie length');
    expect(const EmptyCookie().toString(), 'empty TLS cookie');
    expect(const CookieTooLong().toString(),
        'TLS cookie exceeds the configured limit');
    expect(const LengthMismatch().toString(), 'TLS cookie length mismatch');
    expect(const OutputTooSmall().toString(),
        'output is too small for the TLS cookie');
    expect(const EchoMismatch().toString(),
        'retried ClientHello changed the TLS cookie');
  });

  test('limits_cookie_and_error_value_semantics', () {
    expect(CookieLimits(8), CookieLimits(8));
    expect(CookieLimits(8).hashCode, CookieLimits(8).hashCode);
    expect(CookieLimits(8), isNot(CookieLimits(7)));
    expect(CookieLimits(8) == 'limits', isFalse);
    expect(CookieLimits(8).toString(),
        'CookieLimits { maximum_cookie_length: 8 }');

    final limits = CookieLimits(8);
    final first = decodeCookie(_bytes([0x00, 0x02, 0xaa, 0xbb]), limits);
    final second = decodeCookie(_bytes([0x00, 0x02, 0xaa, 0xbb]), limits);
    final different = decodeCookie(_bytes([0x00, 0x02, 0xaa, 0xbc]), limits);
    final shorter = decodeCookie(_bytes([0x00, 0x01, 0xaa]), limits);
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(different));
    expect(first, isNot(shorter));
    expect(first == 'cookie', isFalse);
    expect(first.toString(), 'Tls13Cookie');

    expect(
        const InvalidMaximumCookieLength(), const InvalidMaximumCookieLength());
    expect(const TruncatedLength(), const TruncatedLength());
    expect(const EmptyCookie(), const EmptyCookie());
    expect(const CookieTooLong(), const CookieTooLong());
    expect(const LengthMismatch(), const LengthMismatch());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const EchoMismatch(), const EchoMismatch());
    expect(const EmptyCookie(), isNot(const CookieTooLong()));
    expect(const TruncatedLength(), isNot(const LengthMismatch()));
    expect(const InvalidMaximumCookieLength().hashCode,
        const InvalidMaximumCookieLength().hashCode);
    expect(const TruncatedLength().hashCode, const TruncatedLength().hashCode);
    expect(const EmptyCookie().hashCode, const EmptyCookie().hashCode);
    expect(const CookieTooLong().hashCode, const CookieTooLong().hashCode);
    expect(const LengthMismatch().hashCode, const LengthMismatch().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(const EchoMismatch().hashCode, const EchoMismatch().hashCode);
  });

  test('limit_edges', () {
    expect(maxCookieLength, 65535);
    expect(() => CookieLimits(-1), throwsA(const InvalidMaximumCookieLength()));
    expect(CookieLimits(1).maximumCookieLength, 1);
    expect(CookieLimits(65535).maximumCookieLength, 65535);
  });

  test('limit_is_checked_before_payload_availability', () {
    final limits = CookieLimits(4);
    // Declared over-limit with the full payload present still
    // reports the limit, not a mismatch.
    expect(() => decodeCookie(_bytes([0x00, 0x05, 1, 2, 3, 4, 5]), limits),
        throwsA(const CookieTooLong()));
    // Declared empty with trailing bytes still reports empty.
    expect(() => decodeCookie(_bytes([0x00, 0x00, 1, 2]), limits),
        throwsA(const EmptyCookie()));
  });

  test('echo_identity_and_length_mismatch', () {
    final limits = CookieLimits(8);
    final cookie = decodeCookie(_bytes([0x00, 0x03, 1, 2, 3]), limits);
    final echoed = bindCookieEcho(cookie, cookie);
    expect(echoed.toString(), 'EchoedCookie');
    expect(echoed.helloRetryRequest, cookie);
    expect(echoed.clientHello, cookie);
    final other = decodeCookie(_bytes([0x00, 0x02, 1, 2]), limits);
    expect(() => bindCookieEcho(cookie, other), throwsA(const EchoMismatch()));
  });

  test('views_borrow_their_inputs', () {
    final limits = CookieLimits(8);
    final input = _bytes([0x00, 0x02, 0xaa, 0xbb]);
    final decoded = decodeCookie(input, limits);
    input[2] = 0xcc;
    expect(decoded.cookie[0], 0xcc);
    expect(decoded.length, 2);
    expect(decoded.isEmpty, isFalse);

    final output = Uint8List(8);
    final encoded = encodeCookie(_bytes([0x11, 0x22]), limits, output);
    output[2] = 0x33;
    expect(encoded.cookie[0], 0x33);
    expect(encoded.extensionData[0], 0x00);
    expect(encoded.extensionData[1], 0x02);
  });
}
