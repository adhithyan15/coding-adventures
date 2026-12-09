/// Edge tests: exact diagnostics, value semantics, byte tables,
/// check ordering, and integer boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_body_framing/http1_response_body_framing.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

Http1ResponseBodyFramingPolicy _bounded() =>
    Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject);

Http1ResponseFramingHeader _header(List<int> name, List<int> value) =>
    Http1ResponseFramingHeader(
        Uint8List.fromList(name), Uint8List.fromList(value));

void main() {
  test('error_message_text', () {
    expect(const InvalidStatusCode().toString(),
        'invalid HTTP response status code');
    expect(const InvalidHeaderName().toString(),
        'invalid HTTP response header name');
    expect(const InvalidHeaderValue().toString(),
        'invalid HTTP response header value');
    expect(const TransferEncodingForbidden().toString(),
        'HTTP transfer encoding is not supported');
    expect(const DuplicateContentLength().toString(),
        'duplicate HTTP Content-Length is forbidden');
    expect(
        const InvalidContentLength().toString(), 'invalid HTTP Content-Length');
    expect(const NonCanonicalContentLength().toString(),
        'noncanonical HTTP Content-Length');
    expect(const ContentLengthTooLarge().toString(),
        'HTTP Content-Length exceeds the body limit');
    expect(const ContentLengthForbidden().toString(),
        'HTTP Content-Length is forbidden for this response');
    expect(const CloseDelimitedForbidden().toString(),
        'close-delimited HTTP response body is forbidden');
    expect(const SuccessfulConnectUnsupported().toString(),
        'successful HTTP CONNECT tunnel framing is unsupported');
  });

  test('policy_header_result_and_error_value_semantics', () {
    expect(Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject),
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject));
    expect(
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject)
            .hashCode,
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject)
            .hashCode);
    expect(Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject),
        isNot(Http1ResponseBodyFramingPolicy(15, CloseDelimitedPolicy.reject)));
    expect(Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject),
        isNot(Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.allow)));
    expect(
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject) ==
            'policy',
        isFalse);
    expect(
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject)
            .toString(),
        'Http1ResponseBodyFramingPolicy { maximum_body_bytes: 16, '
        'close_delimited: Reject }');
    expect(
        Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.allow)
            .toString(),
        'Http1ResponseBodyFramingPolicy { maximum_body_bytes: 16, '
        'close_delimited: Allow }');

    final first = _header('X-Test'.codeUnits, 'value'.codeUnits);
    final second = _header('X-Test'.codeUnits, 'value'.codeUnits);
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(
        first.toString(),
        'Http1ResponseFramingHeader { name: "[REDACTED]", '
        'value: "[REDACTED]", name_length: 6, value_length: 5 }');
    expect(first, isNot(_header('X-Test'.codeUnits, 'other'.codeUnits)));
    expect(first, isNot(_header('X-Othe'.codeUnits, 'value'.codeUnits)));
    expect(first, isNot(_header('X-Test!'.codeUnits, 'value'.codeUnits)));
    expect(first == 'header', isFalse);

    expect(const NoBody(), const NoBody());
    expect(const NoBody().hashCode, const NoBody().hashCode);
    expect(const NoBody().toString(), 'NoBody');
    expect(const ContentLength(16), const ContentLength(16));
    expect(const ContentLength(16).hashCode, const ContentLength(16).hashCode);
    expect(const ContentLength(16).toString(), 'ContentLength(16)');
    expect(const ContentLength(16), isNot(const ContentLength(15)));
    expect(const UntilClose(23), const UntilClose(23));
    expect(const UntilClose(23).hashCode, const UntilClose(23).hashCode);
    expect(const UntilClose(23).toString(),
        'UntilClose { maximum_body_bytes: 23 }');
    expect(const UntilClose(23), isNot(const UntilClose(22)));
    expect(const NoBody(), isNot(const ContentLength(0)));
    expect(const ContentLength(0), isNot(const UntilClose(0)));

    expect(const InvalidStatusCode(), const InvalidStatusCode());
    expect(const InvalidHeaderName(), const InvalidHeaderName());
    expect(const InvalidHeaderValue(), const InvalidHeaderValue());
    expect(
        const TransferEncodingForbidden(), const TransferEncodingForbidden());
    expect(const DuplicateContentLength(), const DuplicateContentLength());
    expect(const InvalidContentLength(), const InvalidContentLength());
    expect(
        const NonCanonicalContentLength(), const NonCanonicalContentLength());
    expect(const ContentLengthTooLarge(), const ContentLengthTooLarge());
    expect(const ContentLengthForbidden(), const ContentLengthForbidden());
    expect(const CloseDelimitedForbidden(), const CloseDelimitedForbidden());
    expect(const SuccessfulConnectUnsupported(),
        const SuccessfulConnectUnsupported());
    expect(const InvalidStatusCode(), isNot(const InvalidHeaderName()));
    expect(
        const ContentLengthTooLarge(), isNot(const ContentLengthForbidden()));
    expect(
        const InvalidStatusCode().hashCode, const InvalidStatusCode().hashCode);
    expect(
        const InvalidHeaderName().hashCode, const InvalidHeaderName().hashCode);
    expect(const InvalidHeaderValue().hashCode,
        const InvalidHeaderValue().hashCode);
    expect(const TransferEncodingForbidden().hashCode,
        const TransferEncodingForbidden().hashCode);
    expect(const DuplicateContentLength().hashCode,
        const DuplicateContentLength().hashCode);
    expect(const InvalidContentLength().hashCode,
        const InvalidContentLength().hashCode);
    expect(const NonCanonicalContentLength().hashCode,
        const NonCanonicalContentLength().hashCode);
    expect(const ContentLengthTooLarge().hashCode,
        const ContentLengthTooLarge().hashCode);
    expect(const ContentLengthForbidden().hashCode,
        const ContentLengthForbidden().hashCode);
    expect(const CloseDelimitedForbidden().hashCode,
        const CloseDelimitedForbidden().hashCode);
    expect(const SuccessfulConnectUnsupported().hashCode,
        const SuccessfulConnectUnsupported().hashCode);
  });

  test('token_table_and_same_length_mismatches', () {
    // Every token class in one name: digits, upper, lower, and all
    // 15 symbol token bytes. The name validates, so classification
    // proceeds past it.
    final all = _header('a0!#\$%&\'*+-.^_`|~'.codeUnits, 'x'.codeUnits);
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal, 200, [all], _bounded()),
        throwsA(const CloseDelimitedForbidden()));
    // Same length as Content-Length but one byte off: not a match.
    final nearMiss = _header('Content-LengtX'.codeUnits, '4'.codeUnits);
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal, 200, [nearMiss], _bounded()),
        throwsA(const CloseDelimitedForbidden()));
    // Case-insensitive Transfer-Encoding in both cases.
    for (final name in ['transfer-encoding', 'TRANSFER-ENCODING']) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                200,
                [_header(name.codeUnits, 'chunked'.codeUnits)],
                _bounded(),
              ),
          throwsA(const TransferEncodingForbidden()));
    }
  });

  test('field_value_bytes_accept_tabs_and_obs_text', () {
    // Tab and obs-text bytes are valid field values.
    final obs = _header('X-Test'.codeUnits, [0x09, 0x41, 0x80, 0xff]);
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal, 200, [obs], _bounded()),
        throwsA(const CloseDelimitedForbidden()));
    // Control bytes below 0x20 (other than tab) are not.
    for (final byte in [0x00, 0x0d, 0x0a, 0x1f]) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                200,
                [
                  _header('X-Test'.codeUnits, [0x41, byte])
                ],
                _bounded(),
              ),
          throwsA(const InvalidHeaderValue()));
    }
  });

  test('status_range_is_total_over_all_ints', () {
    for (final status in [-1, -600, 600, 65536, 1000000]) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                status,
                [],
                _bounded(),
              ),
          throwsA(const InvalidStatusCode()));
    }
    // 599 is the top of the valid range.
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal, 599, [], _bounded()),
        throwsA(const CloseDelimitedForbidden()));
    expect(
        () => Http1ResponseBodyFramingPolicy(-1, CloseDelimitedPolicy.reject),
        throwsArgumentError);
  });

  test('check_order_pins', () {
    // Head ignores even an invalid length only after parsing: an
    // unparsable length still fails during the header scan.
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.head,
              200,
              [_header('Content-Length'.codeUnits, 'abc'.codeUnits)],
              _bounded(),
            ),
        throwsA(const InvalidContentLength()));
    // Header syntax beats Transfer-Encoding: the bad name fails first.
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              200,
              [
                _header('Bad Name'.codeUnits, 'x'.codeUnits),
                _header('Transfer-Encoding'.codeUnits, 'chunked'.codeUnits),
              ],
              _bounded(),
            ),
        throwsA(const InvalidHeaderName()));
    // Duplication beats the second value's parse: "abc" is never read.
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              200,
              [
                _header('Content-Length'.codeUnits, '4'.codeUnits),
                _header('Content-Length'.codeUnits, 'abc'.codeUnits),
              ],
              _bounded(),
            ),
        throwsA(const DuplicateContentLength()));
    // Transfer-Encoding beats a later duplicate Content-Length.
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              200,
              [
                _header('Content-Length'.codeUnits, '4'.codeUnits),
                _header('Transfer-Encoding'.codeUnits, 'chunked'.codeUnits),
                _header('Content-Length'.codeUnits, '4'.codeUnits),
              ],
              _bounded(),
            ),
        throwsA(const TransferEncodingForbidden()));
  });

  test('uint64_and_int64_boundaries', () {
    // maxUint64 parses (no overflow) but exceeds every
    // representable caller limit.
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              200,
              [
                _header('Content-Length'.codeUnits,
                    '18446744073709551615'.codeUnits)
              ],
              Http1ResponseBodyFramingPolicy(
                  _maxInt64, CloseDelimitedPolicy.reject),
            ),
        throwsA(const ContentLengthTooLarge()));
    // maxInt64 parses and fits exactly.
    expect(
        classifyHttp1ResponseBody(
          Http1ResponseRequestSemantics.normal,
          200,
          [
            _header('Content-Length'.codeUnits, '9223372036854775807'.codeUnits)
          ],
          Http1ResponseBodyFramingPolicy(
              _maxInt64, CloseDelimitedPolicy.reject),
        ),
        const ContentLength(_maxInt64));
  });
}
