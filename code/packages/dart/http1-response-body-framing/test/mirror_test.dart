/// Mirror tests for `coding_adventures_http1_response_body_framing`:
/// the reference
/// `http1-response-body-framing/tests/http1_response_body_framing.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_body_framing/http1_response_body_framing.dart';
import 'package:test/test.dart';

Http1ResponseBodyFramingPolicy _bounded() =>
    Http1ResponseBodyFramingPolicy(16, CloseDelimitedPolicy.reject);

Http1ResponseFramingHeader _header(List<int> name, List<int> value) =>
    Http1ResponseFramingHeader(
        Uint8List.fromList(name), Uint8List.fromList(value));

void main() {
  test('classifies_canonical_fixed_and_zero_lengths', () {
    final cases = [
      ('0', const ContentLength(0)),
      ('16', const ContentLength(16)),
      (' \t7\t ', const ContentLength(7)),
    ];
    for (final (value, expected) in cases) {
      expect(
          classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal,
            200,
            [_header('content-length'.codeUnits, value.codeUnits)],
            _bounded(),
          ),
          expected);
    }
  });

  test('close_delimited_consumption_is_explicit_and_bounded', () {
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal, 200, [], _bounded()),
        throwsA(const CloseDelimitedForbidden()));

    final allow =
        Http1ResponseBodyFramingPolicy(23, CloseDelimitedPolicy.allow);
    expect(allow.maximumBodyBytes, 23);
    expect(allow.closeDelimited, CloseDelimitedPolicy.allow);
    expect(
        classifyHttp1ResponseBody(
          Http1ResponseRequestSemantics.normal,
          200,
          [],
          allow,
        ),
        const UntilClose(23));
  });

  test('rejects_transfer_encoding_and_content_length_ambiguity', () {
    for (final headers in [
      [_header('Transfer-Encoding'.codeUnits, 'chunked'.codeUnits)],
      [
        _header('Content-Length'.codeUnits, '4'.codeUnits),
        _header('Transfer-Encoding'.codeUnits, 'chunked'.codeUnits),
      ],
    ]) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                200,
                headers,
                _bounded(),
              ),
          throwsA(const TransferEncodingForbidden()));
    }

    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              200,
              [
                _header('Content-Length'.codeUnits, '4'.codeUnits),
                _header('content-length'.codeUnits, '4'.codeUnits),
              ],
              _bounded(),
            ),
        throwsA(const DuplicateContentLength()));
  });

  test('rejects_invalid_noncanonical_oversized_or_overflowing_lengths', () {
    const overflow = '184467440737095516150';
    final cases = [
      ('', const InvalidContentLength()),
      ('1, 1', const InvalidContentLength()),
      ('+1', const InvalidContentLength()),
      ('01', const NonCanonicalContentLength()),
      (overflow, const InvalidContentLength()),
      ('17', const ContentLengthTooLarge()),
    ];
    for (final (value, expected) in cases) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                200,
                [_header('Content-Length'.codeUnits, value.codeUnits)],
                _bounded(),
              ),
          throwsA(expected));
    }
  });

  test('enforces_bodyless_status_and_request_semantics', () {
    for (final status in [100, 199, 204]) {
      expect(
          classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal,
            status,
            [],
            _bounded(),
          ),
          const NoBody());
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                status,
                [_header('Content-Length'.codeUnits, '0'.codeUnits)],
                _bounded(),
              ),
          throwsA(const ContentLengthForbidden()));
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.head,
                status,
                [_header('Content-Length'.codeUnits, '0'.codeUnits)],
                _bounded(),
              ),
          throwsA(const ContentLengthForbidden()));
    }

    for (final headers in [
      <Http1ResponseFramingHeader>[],
      [_header('Content-Length'.codeUnits, '999'.codeUnits)],
    ]) {
      expect(
          classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.head,
            200,
            headers,
            _bounded(),
          ),
          const NoBody());
      expect(
          classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.normal,
            304,
            headers,
            _bounded(),
          ),
          const NoBody());
    }

    expect(
        classifyHttp1ResponseBody(
          Http1ResponseRequestSemantics.normal,
          205,
          [_header('Content-Length'.codeUnits, '0'.codeUnits)],
          _bounded(),
        ),
        const ContentLength(0));
    expect(
        () => classifyHttp1ResponseBody(
              Http1ResponseRequestSemantics.normal,
              205,
              [],
              _bounded(),
            ),
        throwsA(const CloseDelimitedForbidden()));
  });

  test('rejects_successful_connect_tunnels_but_frames_failed_connect', () {
    expect(
        () => classifyHttp1ResponseBody(
            Http1ResponseRequestSemantics.connect, 200, [], _bounded()),
        throwsA(const SuccessfulConnectUnsupported()));
    expect(
        classifyHttp1ResponseBody(
          Http1ResponseRequestSemantics.connect,
          407,
          [_header('Content-Length'.codeUnits, '4'.codeUnits)],
          _bounded(),
        ),
        const ContentLength(4));
  });

  test('validates_status_and_all_header_syntax_before_classifying', () {
    for (final status in [0, 99, 600, 65535]) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                status,
                [],
                _bounded(),
              ),
          throwsA(const InvalidStatusCode()));
    }
    final cases = [
      (_header([], 'x'.codeUnits), const InvalidHeaderName()),
      (_header('Bad Name'.codeUnits, 'x'.codeUnits), const InvalidHeaderName()),
      (
        _header('X-Test'.codeUnits, [0x62, 0x61, 0x64, 0x7f]),
        const InvalidHeaderValue()
      ),
    ];
    for (final (field, expected) in cases) {
      expect(
          () => classifyHttp1ResponseBody(
                Http1ResponseRequestSemantics.normal,
                200,
                [field],
                _bounded(),
              ),
          throwsA(expected));
    }
  });

  test('borrowed_headers_are_redacted_and_payload_free_errors_are_stable', () {
    final field = _header('X-Secret'.codeUnits, 'token-value'.codeUnits);
    expect(field.name, orderedEquals('X-Secret'.codeUnits));
    expect(field.value, orderedEquals('token-value'.codeUnits));
    final debug = field.toString();
    expect(debug.contains('X-Secret'), isFalse);
    expect(debug.contains('token-value'), isFalse);

    final errors = [
      const InvalidStatusCode(),
      const InvalidHeaderName(),
      const InvalidHeaderValue(),
      const TransferEncodingForbidden(),
      const DuplicateContentLength(),
      const InvalidContentLength(),
      const NonCanonicalContentLength(),
      const ContentLengthTooLarge(),
      const ContentLengthForbidden(),
      const CloseDelimitedForbidden(),
      const SuccessfulConnectUnsupported(),
    ];
    for (final error in errors) {
      expect(error.toString().isNotEmpty, isTrue);
      expect(error.toString().contains('token-value'), isFalse);
    }
  });
}
