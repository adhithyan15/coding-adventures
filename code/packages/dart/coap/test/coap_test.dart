/// Reference mirrors and edge census for `coding_adventures_coap`.
///
/// The `ref/` group transcribes the six Rust `#[test]`s one by one (same
/// vectors, same mutations, same assertions). The remaining groups pin
/// the token/path/option gates, every byte limit, the correlation rules,
/// all 18 error messages byte-for-byte, the RangeError integer
/// boundaries, and the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_coap/coap.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

RequestContext ctx() => RequestContext.create(0x7d38, [0x53, 0x19]);

/// Throws unless [fn] raises the [CoapError] equal to [want].
void expectError(void Function() fn, CoapError want) {
  try {
    fn();
  } on CoapError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-confirmable-get-with-path-and-accept', (_) {
      final request = GetRequest.create('/sensors/temperature')
          .withAccept(contentFormatApplicationJson);
      expect(
        encodeConfirmableGet(ctx(), request),
      ).toEqual([
        0x42, 0x01, 0x7d, 0x38, 0x53, 0x19, 0xb7,
        115, 101, 110, 115, 111, 114, 115, // sensors
        0x0b, 116, 101, 109, 112, 101, 114, 97, 116, 117, 114,
        101, // temperature
        0x61, 50,
      ]);
      expect(request.path).toEqual('/sensors/temperature');
      return const Pass();
    })
    ..add('ref/decodes-correlated-piggybacked-content', (_) {
      const bytes = [
        0x62,
        0x45,
        0x7d,
        0x38,
        0x53,
        0x19,
        0xc1,
        50,
        0xff,
        123,
        125
      ];
      expect(decodeResponse(bytes, ctx()) ==
              Response(CoapResponse(
                messageType: MessageType.acknowledgement,
                messageId: 0x7d38,
                code: ResponseCode.content,
                contentFormat: contentFormatApplicationJson,
                payload: [123, 125],
              )))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/accepts-empty-ack-then-separate-response', (_) {
      expect(decodeResponse([0x60, 0, 0x7d, 0x38], ctx()) ==
              const EmptyAcknowledgement(messageId: 0x7d38))
          .toBeTruthy();
      const separate = [
        0x42,
        0x45,
        0xab,
        0xcd,
        0x53,
        0x19,
        0xc0,
        0xff,
        50,
        49,
        46,
        53
      ];
      final decoded = decodeResponse(separate, ctx());
      expect(decoded is Response).toBeTruthy();
      final response = (decoded as Response).response;
      expect(response.messageType == MessageType.confirmable).toBeTruthy();
      expect(response.contentFormat).toEqual(contentFormatTextPlain);
      expect(response.payload).toEqual([50, 49, 46, 53]);
      expect(encodeEmptyAck(response.messageId)).toEqual([0x60, 0, 0xab, 0xcd]);
      return const Pass();
    })
    ..add('ref/rejects-cross-request-responses', (_) {
      expectError(
        () => decodeResponse([0x61, 0x45, 0x7d, 0x38, 0x99], ctx()),
        const TokenMismatch(),
      );
      expectError(
        () => decodeResponse([0x62, 0x45, 0, 1, 0x53, 0x19], ctx()),
        const MessageIdMismatch(expected: 0x7d38, actual: 1),
      );
      return const Pass();
    })
    ..add('ref/rejects-observe-blockwise-unknown-critical', (_) {
      expectError(
        () => decodeResponse([0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0x60], ctx()),
        const UnsupportedOption(6),
      );
      expectError(
        () => decodeResponse(
            [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xd0, 10, 0xa0], ctx()),
        const UnsupportedOption(23),
      );
      expectError(
        () => decodeResponse([0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0x10], ctx()),
        const UnknownCriticalOption(1),
      );
      return const Pass();
    })
    ..add('ref/rejects-malformed-frames-and-paths', (_) {
      expect(() => GetRequest.create('temperature')).toThrow(InvalidPath);
      expect(() => GetRequest.create('/a//b')).toThrow(InvalidPath);
      expect(() => RequestContext.create(1, [])).toThrow(InvalidTokenLength);
      expectError(
        () => decodeResponse([0x40, 0x45, 0, 1], ctx()),
        const TokenMismatch(),
      );
      expectError(
        () => decodeResponse([0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xf0], ctx()),
        const InvalidOptionNibble(),
      );
      expectError(
        () => decodeResponse([0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xff], ctx()),
        const PayloadMarkerWithoutPayload(),
      );
      return const Pass();
    })
    ..add('context/token-length-and-copying', (_) {
      for (var len = 1; len <= 8; len++) {
        final token = List<int>.generate(len, (i) => i);
        expect(RequestContext.create(7, token).token).toEqual(token);
      }
      expectError(
        () => RequestContext.create(7, []),
        const InvalidTokenLength(0),
      );
      expectError(
        () => RequestContext.create(7, List.filled(9, 1)),
        const InvalidTokenLength(9),
      );
      // The token is copied: later caller mutation cannot corrupt it.
      final token = [1, 2, 3];
      final context = RequestContext.create(7, token);
      token[0] = 99;
      expect(context.token).toEqual([1, 2, 3]);
      // Unchecked contexts carry bad lengths into encode, which reports.
      final empty = RequestContext.unchecked(7, []);
      expectError(
        () => encodeConfirmableGet(empty, GetRequest.create('/a')),
        const InvalidTokenLength(0),
      );
      final long = RequestContext.unchecked(7, List.filled(12, 1));
      expectError(
        () => encodeConfirmableGet(long, GetRequest.create('/a')),
        const InvalidTokenLength(12),
      );
      return const Pass();
    })
    ..add('context/integer-bounds-are-range-errors', (_) {
      expectRangeError(() => RequestContext.create(-1, [1]));
      expectRangeError(() => RequestContext.create(0x10000, [1]));
      expectRangeError(() => RequestContext.create(0, [-1]));
      expectRangeError(() => RequestContext.create(0, [0x100]));
      expectRangeError(() => RequestContext.unchecked(0, [0x1ff]));
      expectRangeError(() => GetRequest.create('/a').withAccept(-1));
      expectRangeError(() => GetRequest.create('/a').withAccept(0x10000));
      expectRangeError(() => encodeEmptyAck(-1));
      expectRangeError(() => encodeEmptyAck(0x10000));
      expectRangeError(() => decodeResponse([0x40, 0x45, 0, 1, 0x100], ctx()));
      expectRangeError(() => decodeResponse([-1, 0x45, 0, 1], ctx()));
      // Boundaries themselves are legal.
      RequestContext.create(0, [0]);
      RequestContext.create(0xffff, [0xff]);
      GetRequest.create('/a').withAccept(0xffff);
      encodeEmptyAck(0xffff);
      return const Pass();
    })
    ..add('path/shape-and-message-census', (_) {
      const shapeMsg =
          'path must begin with `/` and contain no query or fragment';
      for (final bad in ['', 'temperature', '/a?b', '/a#b', '?', '#', '/a?']) {
        expectError(
          () => GetRequest.create(bad),
          const InvalidPath(shapeMsg),
        );
      }
      const segMsg = 'path must contain between 1 and 16 non-empty segments';
      for (final bad in ['/', '//', '/a//b', '/a/']) {
        expectError(
          () => GetRequest.create(bad),
          const InvalidPath(segMsg),
        );
      }
      expectError(
        () => GetRequest.create('/${List.filled(17, 's').join('/')}'),
        const InvalidPath(segMsg),
      );
      // 16 segments is the ceiling.
      final sixteen = GetRequest.create('/${List.filled(16, 's').join('/')}');
      expect(sixteen.pathSegments.length).toEqual(16);
      const bytesMsg =
          'path segments must be control-free, at most 255 bytes each, and at most 512 bytes total';
      expectError(
        () => GetRequest.create('/${'s' * 256}'),
        const InvalidPath(bytesMsg),
      );
      expectError(
        () => GetRequest.create('/${'a' * 255}/${'b' * 255}/ccc'),
        const InvalidPath(bytesMsg),
      );
      for (final bad in [
        '/a\x00b',
        '/a\nb',
        '/a\x7fb',
        '/a\x80b',
        '/a\u009fb'
      ]) {
        expectError(
          () => GetRequest.create(bad),
          const InvalidPath(bytesMsg),
        );
      }
      return const Pass();
    })
    ..add('path/byte-limits-count-utf8-bytes', (_) {
      const bytesMsg =
          'path segments must be control-free, at most 255 bytes each, and at most 512 bytes total';
      // 'é' is 2 bytes: 127 of them plus 'a' is exactly 255.
      GetRequest.create('/${'é' * 127}a');
      expectError(
        () => GetRequest.create('/${'é' * 127}ab'),
        const InvalidPath(bytesMsg),
      );
      // Total 512 across segments passes; 513 fails.
      final seg255 = '${'é' * 127}a';
      GetRequest.create('/$seg255/$seg255/cc');
      expectError(
        () => GetRequest.create('/$seg255/$seg255/ccc'),
        const InvalidPath(bytesMsg),
      );
      // NBSP (U+00A0) is not Cc: legal, and multibyte on the wire.
      final nbsp = GetRequest.create('/a\u00a0b');
      final encoded = encodeConfirmableGet(ctx(), nbsp);
      expect(encoded.sublist(7, 7 + 4)).toEqual([0x61, 0xc2, 0xa0, 0x62]);
      // Lone surrogates (unrepresentable in Rust) encode as U+FFFD,
      // measured the same way at validation and on the wire.
      final lone = GetRequest.create('/a\u{d800}');
      final loneEncoded = encodeConfirmableGet(ctx(), lone);
      expect(loneEncoded.sublist(7, 7 + 4)).toEqual([0x61, 0xef, 0xbf, 0xbd]);
      return const Pass();
    })
    ..add('encode/header-mid-token-prefix', (_) {
      final bytes = encodeConfirmableGet(
        RequestContext.create(0x0102, [9, 8, 7]),
        GetRequest.create('/x'),
      );
      expect(bytes.sublist(0, 7)).toEqual([0x43, 0x01, 0x01, 0x02, 9, 8, 7]);
      return const Pass();
    })
    ..add('encode/accept-minimal-uint', (_) {
      List<int> acceptTail(int format) {
        final bytes = encodeConfirmableGet(
          ctx(),
          GetRequest.create('/a').withAccept(format),
        );
        // Header(4) + token(2) + Uri-Path option(1 + 1) = 8; rest is Accept.
        return bytes.sublist(8);
      }

      expect(acceptTail(0)).toEqual([0x60]); // empty value
      expect(acceptTail(50)).toEqual([0x61, 50]);
      expect(acceptTail(255)).toEqual([0x61, 0xff]);
      expect(acceptTail(256)).toEqual([0x62, 0x01, 0x00]);
      expect(acceptTail(0xffff)).toEqual([0x62, 0xff, 0xff]);
      // Builder chains and reports the path back.
      final request =
          GetRequest.create('/a/b').withAccept(contentFormatTextPlain);
      expect(request.path).toEqual('/a/b');
      expect(request.accept).toEqual(0);
      return const Pass();
    })
    ..add('encode/datagram-too-large-unreachable-by-construction', (_) {
      // The largest valid request (16×255-byte segments + 2-byte Accept)
      // is ~4.2KB, far below the 8192 gate — same in Rust. The gate only
      // fires on the decode side; pin the encode ceiling instead.
      final biggest = GetRequest.create(
        '/${List.filled(16, 's' * 32).join('/')}',
      ).withAccept(0xffff);
      final bytes = encodeConfirmableGet(
        RequestContext.create(0, List.filled(8, 1)),
        biggest,
      );
      expect(bytes.length < maxDatagramBytes).toBeTruthy();
      return const Pass();
    })
    ..add('decode/gates-in-order', (_) {
      // Short beats large (can't be both); large beats version.
      for (var len = 0; len < 4; len++) {
        expectError(
          () => decodeResponse(List.filled(len, 0), ctx()),
          DatagramTooShort(len),
        );
      }
      expectError(
        () => decodeResponse(List.filled(8193, 0), ctx()),
        const DatagramTooLarge(actual: 8193, maximum: 8192),
      );
      // Exactly 8192 with a valid head parses (payload run).
      final big = [
        0x42,
        0x45,
        0,
        1,
        0x53,
        0x19,
        0xc0,
        0xff,
        ...List.filled(8184, 0x61)
      ];
      expect(big.length).toEqual(8192);
      final decoded = decodeResponse(
        big,
        RequestContext.unchecked(0x7d38, [0x53, 0x19]),
      );
      expect(decoded is Response).toBeTruthy();
      // Version beats reset beats token-length.
      expectError(
        () => decodeResponse([0x00, 0x45, 0, 1], ctx()),
        const UnsupportedVersion(0),
      );
      expectError(
        () => decodeResponse([0xc0, 0x45, 0, 1], ctx()),
        const UnsupportedVersion(3),
      );
      // Reset wins over a wild token length (checked before tkl).
      expectError(
        () => decodeResponse([0x7f, 0x45, 0, 1], ctx()),
        const ResetResponse(),
      );
      for (final tkl in [9, 15]) {
        expectError(
          () => decodeResponse([0x40 | tkl, 0x45, 0, 1], ctx()),
          InvalidTokenLength(tkl),
        );
      }
      // Token longer than the datagram tail.
      expectError(
        () => decodeResponse([0x42, 0x45, 0, 1, 0x53], ctx()),
        const InvalidTokenLength(2),
      );
      return const Pass();
    })
    ..add('decode/empty-message-shapes', (_) {
      // Non-ACK type, token present, or extra bytes: malformed.
      expectError(
        () => decodeResponse([0x40, 0, 0x7d, 0x38], ctx()),
        const InvalidEmptyMessage(),
      );
      expectError(
        () => decodeResponse([0x61, 0, 0x7d, 0x38, 0x53], ctx()),
        const InvalidEmptyMessage(),
      );
      expectError(
        () => decodeResponse([0x60, 0, 0x7d, 0x38, 0xff], ctx()),
        const InvalidEmptyMessage(),
      );
      // Right shape, wrong MID: mismatch (MID is checked, not ignored).
      expectError(
        () => decodeResponse([0x60, 0, 0, 1], ctx()),
        const MessageIdMismatch(expected: 0x7d38, actual: 1),
      );
      return const Pass();
    })
    ..add('decode/code-classes', (_) {
      // Classes 2/4/5 pass; everything else reports the raw code byte.
      for (final code in [0x42, 0x44, 0x45, 0x83, 0x84, 0xa0, 0xa1, 0x9f]) {
        final decoded = decodeResponse(
          [0x42, code, 0, 1, 0x53, 0x19],
          RequestContext.unchecked(0x7d38, [0x53, 0x19]),
        );
        expect(decoded is Response).toBeTruthy();
      }
      for (final code in [
        0x01,
        0x02,
        0x1f,
        0x20,
        0x3f,
        0x60,
        0x7f,
        0xc0,
        0xe0
      ]) {
        expectError(
          () => decodeResponse(
            [0x42, code, 0, 1, 0x53, 0x19],
            RequestContext.unchecked(0x7d38, [0x53, 0x19]),
          ),
          InvalidCode(code),
        );
      }
      // The Display renders the raw byte as lowercase 2-digit hex.
      expect(const InvalidCode(0x60).toString())
          .toEqual('invalid CoAP response code 0x60');
      expect(const InvalidCode(0x0f).toString())
          .toEqual('invalid CoAP response code 0x0f');
      return const Pass();
    })
    ..add('decode/token-and-mid-correlation', (_) {
      // Any token difference mismatches (length and content).
      expectError(
        () => decodeResponse([0x42, 0x45, 0, 1, 0x53, 0x1a], ctx()),
        const TokenMismatch(),
      );
      expectError(
        () => decodeResponse([0x41, 0x45, 0, 1, 0x53], ctx()),
        const TokenMismatch(),
      );
      // Empty wire token matches an empty unchecked-context token.
      final emptyCtx = RequestContext.unchecked(1, []);
      final decoded = decodeResponse([0x40, 0x45, 0, 1], emptyCtx);
      expect(decoded is Response).toBeTruthy();
      // ...but not a non-empty context token.
      expectError(
        () => decodeResponse([0x40, 0x45, 0, 1], ctx()),
        const TokenMismatch(),
      );
      // ACK checks the MID; CON and NON never do.
      expectError(
        () => decodeResponse([0x62, 0x45, 0, 1, 0x53, 0x19], ctx()),
        const MessageIdMismatch(expected: 0x7d38, actual: 1),
      );
      for (final type in [0x40, 0x50]) {
        final ok = decodeResponse(
          [type | 0x02, 0x45, 0x99, 0x99, 0x53, 0x19],
          ctx(),
        );
        expect(ok is Response).toBeTruthy();
      }
      return const Pass();
    })
    ..add('options/nibble-length-and-truncation', (_) {
      List<int> withOptions(List<int> options) =>
          [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, ...options];
      // Nibble 15 in either position.
      expectError(
        () => decodeResponse(withOptions([0xf0]), ctx()),
        const InvalidOptionNibble(),
      );
      expectError(
        () => decodeResponse(withOptions([0x0f]), ctx()),
        const InvalidOptionNibble(),
      );
      // Extension bytes cut off.
      expectError(
        () => decodeResponse(withOptions([0xd0]), ctx()),
        const TruncatedOption(),
      );
      expectError(
        () => decodeResponse(withOptions([0x0d]), ctx()),
        const TruncatedOption(),
      );
      expectError(
        () => decodeResponse(withOptions([0xe0, 0x01]), ctx()),
        const TruncatedOption(),
      );
      expectError(
        () => decodeResponse(withOptions([0x0e, 0x01]), ctx()),
        const TruncatedOption(),
      );
      // Value shorter than the declared length.
      expectError(
        () => decodeResponse(withOptions([0xc2, 0x01]), ctx()),
        const TruncatedOption(),
      );
      // One-byte extension: delta 13+87=100 (even unknown, ignored),
      // then delta 10 → option 110 (even unknown), ignored too.
      final decoded = decodeResponse(
        withOptions([0xd0, 87, 0xa0]),
        RequestContext.unchecked(0x7d38, [0x53, 0x19]),
      );
      expect(decoded is Response).toBeTruthy();
      // Two-byte extension (+269 bias): delta 731+269=1000, even, ignored.
      final wide = decodeResponse(
        withOptions([0xe0, 0x02, 0xdb]),
        RequestContext.unchecked(0x7d38, [0x53, 0x19]),
      );
      expect(wide is Response).toBeTruthy();
      return const Pass();
    })
    ..add('options/content-format-shapes', (_) {
      List<int> withCf(List<int> value) {
        final header = value.length <= 12
            ? [0xc0 | value.length]
            : [0xcd, value.length - 13];
        return [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, ...header, ...value];
      }

      int? decodeCf(List<int> value) {
        final decoded = decodeResponse(withCf(value), ctx());
        return (decoded as Response).response.contentFormat;
      }

      expect(decodeCf([])).toEqual(0); // empty value means zero
      expect(decodeCf([50])).toEqual(50);
      expect(decodeCf([1, 0])).toEqual(256);
      expect(decodeCf([0xff, 0xff])).toEqual(0xffff);
      for (final bad in [
        [0, 50], // leading zero
        [1, 2, 3], // past u16 without leading zero
        [1, 2, 3, 4, 5, 6, 7, 8], // len 8, still past u16
        [1, 2, 3, 4, 5, 6, 7, 8, 9], // past u64 minimal too
        List.filled(13, 1), // length nibble 13 header on the wire
      ]) {
        expectError(
          () => decodeResponse(withCf(bad), ctx()),
          const NonCanonicalOptionValue(option: 12),
        );
      }
      // Repeated Content-Format (second via delta 0).
      expectError(
        () => decodeResponse(
          [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, 1, 0x01, 2],
          ctx(),
        ),
        const DuplicateContentFormat(),
      );
      return const Pass();
    })
    ..add('options/tolerated-ignored-critical-rejected', (_) {
      List<int> withOptions(List<int> options) =>
          [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, ...options];
      // Tolerated pass-throughs (single option each, delta from 0).
      for (final num in [4, 8, 14, 20, 28]) {
        final delta = num <= 12 ? [num << 4 | 1, 0xaa] : [0xd1, num - 13, 0xaa];
        final decoded = decodeResponse(withOptions(delta), ctx());
        expect(decoded is Response).toBeTruthy();
      }
      // Even unknowns are elective: ignored at any number.
      final decoded = decodeResponse(
        withOptions([0xd1, 100 - 13, 0xaa]),
        ctx(),
      );
      expect(decoded is Response).toBeTruthy();
      // Odd unknowns are critical: rejected with the number.
      for (final num in [1, 5, 33, 101]) {
        List<int> option;
        if (num <= 12) {
          option = [num << 4 | 1, 0xaa];
        } else {
          option = [0xd1, num - 13, 0xaa];
        }
        expectError(
          () => decodeResponse(withOptions(option), ctx()),
          UnknownCriticalOption(num),
        );
      }
      // Observe and Block2 are known but unsupported (checked before the
      // critical/elective split: 6 is even yet rejected).
      expectError(
        () => decodeResponse(withOptions([0x60]), ctx()),
        const UnsupportedOption(6),
      );
      expectError(
        () => decodeResponse(withOptions([0xd0, 10, 0xa0]), ctx()),
        const UnsupportedOption(23),
      );
      return const Pass();
    })
    ..add('options/payload-marker-rules', (_) {
      // Marker with payload parses; marker alone errors; no marker
      // means empty payload.
      final withPayload = decodeResponse(
        [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc0, 0xff, 1, 2, 3],
        ctx(),
      );
      expect(((withPayload as Response).response.payload)).toEqual([1, 2, 3]);
      expectError(
        () => decodeResponse(
          [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc0, 0xff],
          ctx(),
        ),
        const PayloadMarkerWithoutPayload(),
      );
      final bare = decodeResponse(
        [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc0],
        ctx(),
      );
      final bareResponse = (bare as Response).response;
      expect(bareResponse.payload).toEqual([]);
      expect(bareResponse.contentFormat).toEqual(0);
      return const Pass();
    })
    ..add('values/all-18-messages-are-byte-exact', (_) {
      const cases = [
        (
          InvalidTokenLength(9),
          'InvalidTokenLength',
          'CoAP token length must be between 1 and 8, got 9'
        ),
        (InvalidPath('nope'), 'InvalidPath', 'invalid CoAP URI path: nope'),
        (
          DatagramTooShort(2),
          'DatagramTooShort',
          'CoAP datagram is too short: 2 bytes'
        ),
        (
          DatagramTooLarge(actual: 9000, maximum: 8192),
          'DatagramTooLarge',
          'CoAP datagram is 9000 bytes, exceeding the 8192-byte limit'
        ),
        (
          UnsupportedVersion(3),
          'UnsupportedVersion',
          'CoAP version must be 1, got 3'
        ),
        (InvalidCode(0xab), 'InvalidCode', 'invalid CoAP response code 0xab'),
        (
          InvalidEmptyMessage(),
          'InvalidEmptyMessage',
          'malformed empty CoAP message'
        ),
        (
          InvalidOptionNibble(),
          'InvalidOptionNibble',
          'CoAP option uses reserved nibble 15'
        ),
        (TruncatedOption(), 'TruncatedOption', 'truncated CoAP option'),
        (
          OptionNumberOverflow(),
          'OptionNumberOverflow',
          'CoAP option number overflow'
        ),
        (
          NonCanonicalOptionValue(option: 12),
          'NonCanonicalOptionValue',
          'CoAP option 12 uses a non-canonical unsigned value'
        ),
        (
          DuplicateContentFormat(),
          'DuplicateContentFormat',
          'CoAP response repeats Content-Format'
        ),
        (
          UnsupportedOption(23),
          'UnsupportedOption',
          'CoAP option 23 is outside this bounded runtime'
        ),
        (
          UnknownCriticalOption(33),
          'UnknownCriticalOption',
          'unknown critical CoAP option 33'
        ),
        (
          PayloadMarkerWithoutPayload(),
          'PayloadMarkerWithoutPayload',
          'CoAP payload marker is not followed by a payload'
        ),
        (TokenMismatch(), 'TokenMismatch', 'CoAP response token mismatch'),
        (
          MessageIdMismatch(expected: 7, actual: 8),
          'MessageIdMismatch',
          'CoAP acknowledgement message id mismatch: expected 7, got 8'
        ),
        (ResetResponse(), 'ResetResponse', 'CoAP peer reset the exchange'),
      ];
      expect(cases.length).toEqual(18);
      for (final (error, name, message) in cases) {
        expect(error.debugName).toEqual(name);
        expect(error.toString()).toEqual(message);
      }
      return const Pass();
    })
    ..add('values/types-equality-hash-and-display', (_) {
      expect(MessageType.fromWire(0) == MessageType.confirmable).toBeTruthy();
      expect(MessageType.fromWire(1) == MessageType.nonConfirmable)
          .toBeTruthy();
      expect(MessageType.fromWire(2) == MessageType.acknowledgement)
          .toBeTruthy();
      expect(MessageType.fromWire(3) == MessageType.reset).toBeTruthy();
      expect(MessageType.confirmable.wire).toEqual(0);
      expect(MessageType.nonConfirmable.wire).toEqual(1);
      expect(MessageType.acknowledgement.wire).toEqual(2);
      expect(MessageType.reset.wire).toEqual(3);
      expect(ResponseCode.content.isSuccess).toBeTruthy();
      expect(const ResponseCode(class_: 4, detail: 4).isSuccess).toBeFalsy();
      expect(const ResponseCode(class_: 2, detail: 5).wire).toEqual(0x45);
      expect(const ResponseCode(class_: 2, detail: 5).toString())
          .toEqual('2.05');
      expect(const ResponseCode(class_: 5, detail: 0).toString())
          .toEqual('5.00');
      expect(
        ResponseCode.content == const ResponseCode(class_: 2, detail: 5),
      ).toBeTruthy();
      expect(
        ResponseCode.content == const ResponseCode(class_: 2, detail: 4),
      ).toBeFalsy();
      // Request equality: segments plus accept.
      expect(
        GetRequest.create('/a') == GetRequest.create('/a'),
      ).toBeTruthy();
      expect(
        GetRequest.create('/a') == GetRequest.create('/a').withAccept(0),
      ).toBeFalsy();
      expect(
        GetRequest.create('/a') == GetRequest.create('/b'),
      ).toBeFalsy();
      expect(
        GetRequest.create('/a/b') == GetRequest.create('/a/b/c'),
      ).toBeFalsy();
      // Context equality: MID plus token bytes.
      expect(ctx() == RequestContext.create(0x7d38, [0x53, 0x19])).toBeTruthy();
      expect(ctx() == RequestContext.create(0x7d38, [0x53])).toBeFalsy();
      expect(ctx() == RequestContext.create(1, [0x53, 0x19])).toBeFalsy();
      // Decoded-response equality across variants.
      expect(
        const EmptyAcknowledgement(messageId: 1) ==
            const EmptyAcknowledgement(messageId: 1),
      ).toBeTruthy();
      expect(
        decodeResponse([0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, 50], ctx()) ==
            const EmptyAcknowledgement(messageId: 0x7d38),
      ).toBeFalsy();
      expect(ctx() == 'not a context').toBeFalsy();
      // hashCode consistency across every value type.
      expect(
        ResponseCode.content.hashCode ==
            const ResponseCode(class_: 2, detail: 5).hashCode,
      ).toBeTruthy();
      expect(ctx().hashCode ==
              RequestContext.create(0x7d38, [0x53, 0x19]).hashCode)
          .toBeTruthy();
      expect(
        GetRequest.create('/a').hashCode == GetRequest.create('/a').hashCode,
      ).toBeTruthy();
      final decoded = decodeResponse(
        [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, 50, 0xff, 1],
        ctx(),
      );
      expect(
        decoded.hashCode ==
            decodeResponse(
              [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, 50, 0xff, 1],
              ctx(),
            ).hashCode,
      ).toBeTruthy();
      expect(
        const EmptyAcknowledgement(messageId: 9).hashCode ==
            const EmptyAcknowledgement(messageId: 9).hashCode,
      ).toBeTruthy();
      // toString shapes across every value type.
      expect(ResponseCode.content.toString()).toEqual('2.05');
      expect(ctx().toString()).toEqual('RequestContext(mid=32056, token=2B)');
      expect(GetRequest.create('/a/b').toString()).toEqual('GetRequest(/a/b)');
      expect(GetRequest.create('/a').withAccept(50).toString())
          .toEqual('GetRequest(/a, accept=50)');
      expect(decoded.toString()).toEqual(
        'Response(CoapResponse(2.05, mid=32056))',
      );
      expect(const EmptyAcknowledgement(messageId: 9).toString())
          .toEqual('EmptyAcknowledgement(mid=9)');
      // The unreachable overflow error still compares and hashes.
      expect(
        const OptionNumberOverflow() == const OptionNumberOverflow(),
      ).toBeTruthy();
      expect(const OptionNumberOverflow().hashCode == 3).toBeTruthy();
      expect(const OptionNumberOverflow() == const TruncatedOption())
          .toBeFalsy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
