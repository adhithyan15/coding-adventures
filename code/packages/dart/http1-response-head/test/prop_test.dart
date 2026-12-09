/// Property tests for `coding_adventures_http1_response_head`,
/// using the in-lane `pbt` package: head round-trips,
/// determinism, the decode model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_head/http1_response_head.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded, Http1ResponseHeadLimits limits) {
  try {
    return decodeHttp1ResponseHead(encoded, limits);
  } on Http1ResponseHeadError catch (e) {
    return e;
  }
}

bool _isToken(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    '!#\$%&\'*+-.^_`|~'.codeUnits.contains(byte);

bool _isValueByte(int byte) =>
    byte == 0x09 || (byte >= 0x20 && byte <= 0x7e) || byte >= 0x80;

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// Structural equality: heads carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1ResponseHead && b is Http1ResponseHead) {
    return a.toString() == b.toString() &&
        a.encodedHead.length == b.encodedHead.length &&
        a.bodyTail.length == b.bodyTail.length &&
        a.headers.length == b.headers.length;
  }
  return a == b;
}

const _messages = [
  'invalid HTTP/1 response-head limits',
  'incomplete HTTP/1 response head',
  'HTTP/1 response head exceeds its byte limit',
  'invalid HTTP/1 response line ending',
  'HTTP/1 response line exceeds its byte limit',
  'unsupported HTTP response version',
  'invalid HTTP response status line',
  'invalid HTTP response status code',
  'invalid HTTP response reason phrase',
  'HTTP response exceeds its header-count limit',
  'obsolete HTTP response line folding is forbidden',
  'HTTP response header is missing a colon',
  'HTTP response header name is empty',
  'invalid HTTP response header name',
  'invalid HTTP response header value',
];

const _tchars = 'aZ0!#\$%&\'*+-.^_`|~';
const _vchars = 'aZ09 \t!~\x80';

void main() {
  group('properties', () {
    test('heads_round_trip', () {
      final statusGen = Gen.integer(BigInt.from(100), BigInt.from(599));
      final nameGen = Gen.list(
          1, 10, Gen.integer(BigInt.zero, BigInt.from(_tchars.length - 1)));
      final valueGen = Gen.list(
          0, 16, Gen.integer(BigInt.zero, BigInt.from(_vchars.length - 1)));
      final headersGen = Gen.list(0, 3, Gen.tuple2(nameGen, valueGen));
      final gen = Gen.tuple3(
          statusGen, headersGen, Gen.integer(BigInt.zero, BigInt.one));
      _check(
        'head-map',
        checkProperty<(BigInt, List<(List<BigInt>, List<BigInt>)>, BigInt)>(
          BigInt.from(10501),
          PbtOptions(numTests: 300, seed: BigInt.from(10501)),
          (rng) => gen.sample(rng),
          (triple) {
            final status = triple.$1.toInt();
            final version = triple.$3.toInt() == 0 ? 'HTTP/1.0' : 'HTTP/1.1';
            final fields = <List<int>>[];
            final names = <List<int>>[];
            final values = <List<int>>[];
            for (final (rawName, rawValue) in triple.$2) {
              final name = [
                for (final c in rawName) _tchars.codeUnitAt(c.toInt())
              ];
              var value = [
                for (final c in rawValue) _vchars.codeUnitAt(c.toInt())
              ];
              // Frame values past the stray-whitespace rules.
              value = [0x41, ...value, 0x42];
              names.add(name);
              values.add(value);
              fields.add([...name, 0x3a, 0x20, ...value, 0x0d, 0x0a]);
            }
            final encoded = Uint8List.fromList([
              ...'$version $status OK'.codeUnits,
              0x0d,
              0x0a,
              for (final field in fields) ...field,
              0x0d,
              0x0a,
              0xaa,
              0xbb,
            ]);
            final limits = Http1ResponseHeadLimits(1024, 256, 8);
            final result = _tryDecode(encoded, limits);
            if (result is! Http1ResponseHead) {
              return false;
            }
            if (result.statusCode != status ||
                result.headers.length != names.length) {
              return false;
            }
            for (var index = 0; index < names.length; index++) {
              if (!_bytesEqual(result.headers[index].name, names[index]) ||
                  !_bytesEqual(result.headers[index].value, values[index])) {
                return false;
              }
            }
            return result.encodedHead.length + result.bodyTail.length ==
                    encoded.length &&
                result.bodyTail.length == 2;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(10502),
          PbtOptions(numTests: 300, seed: BigInt.from(10502)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = Http1ResponseHeadLimits(1024, 256, 8);
            final a = _tryDecode(encoded, limits);
            final b = _tryDecode(encoded, limits);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('decode_matches_the_model', () {
      final gen = Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'head-model',
        checkProperty<List<BigInt>>(
          BigInt.from(10503),
          PbtOptions(numTests: 500, seed: BigInt.from(10503)),
          (rng) => gen.sample(rng),
          (bytes) {
            final input = [for (final b in bytes) b.toInt()];
            const maxHead = 64;
            const maxLine = 32;
            const maxHeaders = 4;
            final limits =
                Http1ResponseHeadLimits(maxHead, maxLine, maxHeaders);
            final result = _tryDecode(Uint8List.fromList(input), limits);

            // Independent transcription of the reference
            // `next_line`, including every limit interaction.
            List<int> scanLine(int start) {
              var index = start;
              while (index < input.length && index < maxHead) {
                if (input[index] == 0x0d) {
                  if (index + 1 >= input.length) {
                    throw input.length >= maxHead
                        ? const HeadTooLong()
                        : const IncompleteHead();
                  }
                  if (input[index + 1] != 0x0a) {
                    throw const InvalidLineEnding();
                  }
                  if (index + 2 > maxHead) {
                    throw const HeadTooLong();
                  }
                  if (index - start > maxLine) {
                    throw const LineTooLong();
                  }
                  return [index, index + 2];
                }
                if (input[index] == 0x0a) {
                  throw const InvalidLineEnding();
                }
                index += 1;
              }
              throw index >= maxHead
                  ? const HeadTooLong()
                  : const IncompleteHead();
            }

            Object model() {
              late final List<int> statusScanned;
              try {
                statusScanned = scanLine(0);
              } on Http1ResponseHeadError catch (e) {
                return e;
              }
              final found = statusScanned[0];
              var next = statusScanned[1];
              final status = input.sublist(0, found);
              if (status.length < 13 ||
                  status[8] != 0x20 ||
                  status[12] != 0x20) {
                return const InvalidStatusLine();
              }
              final head = status.sublist(0, 8);
              if (!_bytesEqual(
                      Uint8List.fromList(head), 'HTTP/1.0'.codeUnits) &&
                  !_bytesEqual(
                      Uint8List.fromList(head), 'HTTP/1.1'.codeUnits)) {
                return const InvalidVersion();
              }
              final digits = status.sublist(9, 12);
              if (!digits.every((b) => b >= 0x30 && b <= 0x39)) {
                return const InvalidStatusCode();
              }
              final code = (digits[0] - 0x30) * 100 +
                  (digits[1] - 0x30) * 10 +
                  (digits[2] - 0x30);
              if (code < 100 || code > 599) {
                return const InvalidStatusCode();
              }
              if (!status.sublist(13).every(_isValueByte)) {
                return const InvalidReasonPhrase();
              }
              var offset = next;
              var count = 0;
              while (true) {
                late final List<int> scanned;
                try {
                  scanned = scanLine(offset);
                } on Http1ResponseHeadError catch (e) {
                  return e;
                }
                final end = scanned[0];
                final lineStart = offset;
                offset = scanned[1];
                final line = input.sublist(lineStart, end);
                if (line.isEmpty) {
                  return 'OK';
                }
                if (count >= maxHeaders) {
                  return const TooManyHeaders();
                }
                if (line.first == 0x20 || line.first == 0x09) {
                  return const ObsoleteLineFolding();
                }
                final colon = line.indexOf(0x3a);
                if (colon < 0) {
                  return const MissingHeaderColon();
                }
                final name = line.sublist(0, colon);
                if (name.isEmpty) {
                  return const EmptyHeaderName();
                }
                if (!name.every(_isToken)) {
                  return const InvalidHeaderName();
                }
                if (!line.sublist(colon + 1).every(_isValueByte)) {
                  return const InvalidHeaderValue();
                }
                count += 1;
              }
            }

            final expected = model();
            if (expected is String) {
              return result is Http1ResponseHead;
            }
            return result == expected;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final gen = Gen.list(0, 48, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'fixed-text',
        checkProperty<List<BigInt>>(
          BigInt.from(10504),
          PbtOptions(numTests: 300, seed: BigInt.from(10504)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final limits = Http1ResponseHeadLimits(1024, 256, 8);
            final result = _tryDecode(encoded, limits);
            if (result is Http1ResponseHead) {
              final text = result.toString();
              if (!text.startsWith('Http1ResponseHead { ')) {
                return false;
              }
              return text.contains('"[REDACTED]"') &&
                  text.contains('status_code: ${result.statusCode}');
            }
            if (result is! Http1ResponseHeadError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
