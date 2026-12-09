/// Property tests for `coding_adventures_http1_fixed_request_body`,
/// using the in-lane `pbt` package: length round-trips,
/// determinism, the binding model, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_fixed_request_body/http1_fixed_request_body.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart'
    as header_field;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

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

const _messages = [
  'invalid HTTP/1 fixed request-body limits',
  'HTTP/1 fixed request body exceeds its byte limit',
  'HTTP/1 fixed request content-length output is too small',
  'HTTP/1 fixed request-body field is not Content-Length',
  'HTTP/1 fixed request-body Content-Length does not match the exact body length',
];

void main() {
  group('properties', () {
    test('lengths_round_trip_through_encode', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(2000));
      _check(
        'length-map',
        checkProperty<BigInt>(
          BigInt.from(9901),
          PbtOptions(numTests: 300, seed: BigInt.from(9901)),
          (rng) => gen.sample(rng),
          (k) {
            final length = k.toInt();
            final evidence = validateHttp1FixedRequestBody(
                Uint8List(length), Http1FixedRequestBodyLimits(length));
            final digits = length.toString().codeUnits;
            if (evidence.contentLength != length ||
                evidence.contentLengthValueLength != digits.length) {
              return false;
            }
            final output = Uint8List(digits.length + 4);
            final encoded =
                encodeHttp1FixedRequestContentLength(evidence, output);
            return _bytesEqual(encoded, digits);
          },
        ),
      );
    });

    test('validation_and_binding_are_deterministic', () {
      final bodyGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 8, Gen.integer(BigInt.from(48), BigInt.from(57)));
      final gen = Gen.tuple2(bodyGen, valueGen);
      final fieldLimits =
          header_field.Http1RequestHeaderFieldLimits(64, 64, 132);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9902),
          PbtOptions(numTests: 300, seed: BigInt.from(9902)),
          (rng) => gen.sample(rng),
          (pair) {
            final body =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final value =
                Uint8List.fromList([for (final b in pair.$2) b.toInt()]);
            Object run() {
              try {
                final evidence = validateHttp1FixedRequestBody(
                    body, Http1FixedRequestBodyLimits(4096));
                final field = header_field.validateHttp1RequestHeaderField(
                    Uint8List.fromList('Content-Length'.codeUnits),
                    value,
                    fieldLimits);
                return bindHttp1FixedRequestContentLengthField(evidence, field);
              } on Http1FixedRequestBodyError catch (e) {
                return e;
              } on Http1FixedRequestContentLengthFieldError catch (e) {
                return e;
              } on header_field.Http1RequestHeaderFieldError catch (e) {
                return 'FIELD $e';
              }
            }

            final a = run();
            final b = run();
            if (a is Http1FixedRequestContentLengthField &&
                b is Http1FixedRequestContentLengthField) {
              return a.toString() == b.toString();
            }
            return a == b;
          },
        ),
      );
    });

    test('binding_matches_the_model', () {
      final bodyGen =
          Gen.list(0, 64, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 8, Gen.integer(BigInt.from(32), BigInt.from(58)));
      final nameGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(bodyGen, valueGen, nameGen);
      final fieldLimits =
          header_field.Http1RequestHeaderFieldLimits(64, 64, 132);
      _check(
        'bind-model',
        checkProperty<(List<BigInt>, List<BigInt>, BigInt)>(
          BigInt.from(9903),
          PbtOptions(numTests: 500, seed: BigInt.from(9903)),
          (rng) => gen.sample(rng),
          (triple) {
            final body = [for (final b in triple.$1) b.toInt()];
            final value = [for (final b in triple.$2) b.toInt()];
            // Values 32..58 cover space, digits, and a few symbols;
            // outer whitespace and symbols outside the dep value
            // alphabet fail dep validation first (owned there).
            if (value.isNotEmpty &&
                (value.first == 0x20 ||
                    value.first == 0x09 ||
                    value.last == 0x20 ||
                    value.last == 0x09)) {
              return true;
            }
            if (!value.every((b) => b == 0x09 || (b >= 0x20 && b <= 0x7e))) {
              return true;
            }
            final name = triple.$3.toInt() == 0
                ? 'Content-Length'.codeUnits
                : 'X-Length'.codeUnits;
            final evidence = validateHttp1FixedRequestBody(
                Uint8List.fromList(body), Http1FixedRequestBodyLimits(4096));
            final field = header_field.validateHttp1RequestHeaderField(
                Uint8List.fromList(name),
                Uint8List.fromList(value),
                fieldLimits);
            Object result;
            try {
              result = bindHttp1FixedRequestContentLengthField(evidence, field);
            } on Http1FixedRequestContentLengthFieldError catch (e) {
              result = e;
            }
            if (!_iequals(name, 'Content-Length')) {
              return result is NotContentLength;
            }
            final canonical = body.length.toString().codeUnits;
            if (!_bytesEqual(Uint8List.fromList(value), canonical)) {
              return result is ContentLengthMismatch;
            }
            return result is Http1FixedRequestContentLengthField;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final bodyGen =
          Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 8, Gen.integer(BigInt.from(48), BigInt.from(57)));
      final gen = Gen.tuple2(bodyGen, valueGen);
      final fieldLimits =
          header_field.Http1RequestHeaderFieldLimits(64, 64, 132);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9904),
          PbtOptions(numTests: 300, seed: BigInt.from(9904)),
          (rng) => gen.sample(rng),
          (pair) {
            final body =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final value =
                Uint8List.fromList([for (final b in pair.$2) b.toInt()]);
            final evidence = validateHttp1FixedRequestBody(
                body, Http1FixedRequestBodyLimits(4096));
            if (!evidence.toString().startsWith('Http1FixedRequestBody { ') ||
                !evidence.toString().contains('"[REDACTED]"')) {
              return false;
            }
            final field = header_field.validateHttp1RequestHeaderField(
                Uint8List.fromList('Content-Length'.codeUnits),
                value,
                fieldLimits);
            try {
              final bound =
                  bindHttp1FixedRequestContentLengthField(evidence, field);
              final text = bound.toString();
              return text
                      .startsWith('Http1FixedRequestContentLengthField { ') &&
                  text.contains('"[REDACTED]"') &&
                  text.contains('body_length: ${body.length}');
            } on Http1FixedRequestContentLengthFieldError catch (e) {
              return _messages.contains(e.toString());
            }
          },
        ),
      );
    });
  });
}
