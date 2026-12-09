/// Property tests for `coding_adventures_http1_response_body_framing`,
/// using the in-lane `pbt` package: length round-trips,
/// determinism, the classification model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_response_body_framing/http1_response_body_framing.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Http1ResponseFramingHeader _header(List<int> name, List<int> value) =>
    Http1ResponseFramingHeader(
        Uint8List.fromList(name), Uint8List.fromList(value));

Object _tryClassify(
    Http1ResponseRequestSemantics request,
    int status,
    List<Http1ResponseFramingHeader> headers,
    Http1ResponseBodyFramingPolicy policy) {
  try {
    return classifyHttp1ResponseBody(request, status, headers, policy);
  } on Http1ResponseBodyFramingError catch (e) {
    return e;
  }
}

const _messages = [
  'invalid HTTP response status code',
  'invalid HTTP response header name',
  'invalid HTTP response header value',
  'HTTP transfer encoding is not supported',
  'duplicate HTTP Content-Length is forbidden',
  'invalid HTTP Content-Length',
  'noncanonical HTTP Content-Length',
  'HTTP Content-Length exceeds the body limit',
  'HTTP Content-Length is forbidden for this response',
  'close-delimited HTTP response body is forbidden',
  'successful HTTP CONNECT tunnel framing is unsupported',
];

bool _isToken(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    '!#\$%&\'*+-.^_`|~'.codeUnits.contains(byte);

bool _isValueByte(int byte) =>
    byte == 0x09 || (byte >= 0x20 && byte <= 0x7e) || byte >= 0x80;

bool _iequals(List<int> name, String expected) {
  if (name.length != expected.length) {
    return false;
  }
  int lower(int byte) => byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte;
  for (var index = 0; index < name.length; index++) {
    if (lower(name[index]) != lower(expected.codeUnitAt(index))) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('lengths_round_trip_through_classification', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(1000));
      _check(
        'length-map',
        checkProperty<BigInt>(
          BigInt.from(9701),
          PbtOptions(numTests: 300, seed: BigInt.from(9701)),
          (rng) => gen.sample(rng),
          (k) {
            final length = k.toInt();
            final headers = [
              _header('Content-Length'.codeUnits, '$length'.codeUnits)
            ];
            final fitting = Http1ResponseBodyFramingPolicy(
                length, CloseDelimitedPolicy.reject);
            final result = _tryClassify(
                Http1ResponseRequestSemantics.normal, 200, headers, fitting);
            if (result != ContentLength(length)) {
              return false;
            }
            if (length >= 1) {
              final tight = Http1ResponseBodyFramingPolicy(
                  length - 1, CloseDelimitedPolicy.reject);
              final over = _tryClassify(
                  Http1ResponseRequestSemantics.normal, 200, headers, tight);
              if (over is! ContentLengthTooLarge) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('classification is deterministic', () {
      final statusGen = Gen.integer(BigInt.zero, BigInt.from(699));
      final nameGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple3(statusGen, nameGen, valueGen);
      _check(
        'determinism',
        checkProperty<(BigInt, List<BigInt>, List<BigInt>)>(
          BigInt.from(9702),
          PbtOptions(numTests: 300, seed: BigInt.from(9702)),
          (rng) => gen.sample(rng),
          (triple) {
            final status = triple.$1.toInt();
            final headers = [
              _header([for (final b in triple.$2) b.toInt()],
                  [for (final b in triple.$3) b.toInt()])
            ];
            final policy =
                Http1ResponseBodyFramingPolicy(64, CloseDelimitedPolicy.reject);
            final a = _tryClassify(
                Http1ResponseRequestSemantics.normal, status, headers, policy);
            final b = _tryClassify(
                Http1ResponseRequestSemantics.normal, status, headers, policy);
            return a == b;
          },
        ),
      );
    });

    test('classification_matches_the_model', () {
      final statusGen = Gen.integer(BigInt.zero, BigInt.from(699));
      final nameGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(100));
      final allowGen = Gen.integer(BigInt.zero, BigInt.one);
      final semGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final gen = Gen.tuple2(Gen.tuple3(statusGen, nameGen, valueGen),
          Gen.tuple3(limitGen, allowGen, semGen));
      const sems = [
        Http1ResponseRequestSemantics.normal,
        Http1ResponseRequestSemantics.head,
        Http1ResponseRequestSemantics.connect,
      ];
      _check(
        'classify-model',
        checkProperty<
            ((BigInt, List<BigInt>, List<BigInt>), (BigInt, BigInt, BigInt))>(
          BigInt.from(9703),
          PbtOptions(numTests: 600, seed: BigInt.from(9703)),
          (rng) => gen.sample(rng),
          (tuple) {
            final status = tuple.$1.$1.toInt();
            final name = [for (final b in tuple.$1.$2) b.toInt()];
            final value = [for (final b in tuple.$1.$3) b.toInt()];
            final limit = tuple.$2.$1.toInt();
            final allow = tuple.$2.$2.toInt() == 1;
            final request = sems[tuple.$2.$3.toInt()];
            final policy = Http1ResponseBodyFramingPolicy(
                limit,
                allow
                    ? CloseDelimitedPolicy.allow
                    : CloseDelimitedPolicy.reject);
            final result =
                _tryClassify(request, status, [_header(name, value)], policy);
            // Independent model of the reference order.
            if (status < 100 || status > 599) {
              return result is InvalidStatusCode;
            }
            if (name.isEmpty || !name.every(_isToken)) {
              return result is InvalidHeaderName;
            }
            if (!value.every(_isValueByte)) {
              return result is InvalidHeaderValue;
            }
            if (_iequals(name, 'Transfer-Encoding')) {
              return result is TransferEncodingForbidden;
            }
            BigInt? contentLength;
            if (_iequals(name, 'Content-Length')) {
              var trimmed = value;
              while (trimmed.isNotEmpty &&
                  (trimmed.first == 0x20 || trimmed.first == 0x09)) {
                trimmed = trimmed.sublist(1);
              }
              while (trimmed.isNotEmpty &&
                  (trimmed.last == 0x20 || trimmed.last == 0x09)) {
                trimmed = trimmed.sublist(0, trimmed.length - 1);
              }
              if (trimmed.isEmpty ||
                  !trimmed.every((b) => b >= 0x30 && b <= 0x39)) {
                return result is InvalidContentLength;
              }
              if (trimmed.length > 1 && trimmed.first == 0x30) {
                return result is NonCanonicalContentLength;
              }
              contentLength = BigInt.parse(String.fromCharCodes(trimmed));
              if (contentLength > BigInt.parse('ffffffffffffffff', radix: 16)) {
                return result is InvalidContentLength;
              }
            }
            if (status < 200 || status == 204) {
              if (contentLength != null) {
                return result is ContentLengthForbidden;
              }
              return result == const NoBody();
            }
            if (request == Http1ResponseRequestSemantics.head ||
                status == 304) {
              return result == const NoBody();
            }
            if (request == Http1ResponseRequestSemantics.connect &&
                status < 300) {
              return result is SuccessfulConnectUnsupported;
            }
            if (contentLength != null) {
              if (contentLength > BigInt.from(limit)) {
                return result is ContentLengthTooLarge;
              }
              return result == ContentLength(contentLength.toInt());
            }
            if (allow) {
              return result == UntilClose(limit);
            }
            return result is CloseDelimitedForbidden;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final statusGen = Gen.integer(BigInt.zero, BigInt.from(699));
      final nameGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple3(statusGen, nameGen, valueGen);
      _check(
        'fixed-text',
        checkProperty<(BigInt, List<BigInt>, List<BigInt>)>(
          BigInt.from(9704),
          PbtOptions(numTests: 300, seed: BigInt.from(9704)),
          (rng) => gen.sample(rng),
          (triple) {
            final status = triple.$1.toInt();
            final headers = [
              _header([for (final b in triple.$2) b.toInt()],
                  [for (final b in triple.$3) b.toInt()])
            ];
            final policy =
                Http1ResponseBodyFramingPolicy(64, CloseDelimitedPolicy.reject);
            final result = _tryClassify(
                Http1ResponseRequestSemantics.normal, status, headers, policy);
            if (result is Http1ResponseBodyFraming) {
              final text = result.toString();
              return text == 'NoBody' ||
                  text.startsWith('ContentLength(') ||
                  text.startsWith('UntilClose { maximum_body_bytes: ');
            }
            if (result is! Http1ResponseBodyFramingError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
