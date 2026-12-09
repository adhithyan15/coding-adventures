/// Property tests for `coding_adventures_http1_request_header_field`,
/// using the in-lane `pbt` package: encode round-trips,
/// determinism, the byte-class model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _tchars = 'aZ0!#\$%&\'*+-.^_`|~';
const _values = 'aZ09 \t!~';

Object _tryValidate(
    Uint8List name, Uint8List value, Http1RequestHeaderFieldLimits limits) {
  try {
    return validateHttp1RequestHeaderField(name, value, limits);
  } on Http1RequestHeaderFieldError catch (e) {
    return e;
  }
}

bool _isToken(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    '!#\$%&\'*+-.^_`|~'.codeUnits.contains(byte);

bool _isValueByte(int byte) => byte == 0x09 || (byte >= 0x20 && byte <= 0x7e);

/// Structural equality: values carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1RequestHeaderField && b is Http1RequestHeaderField) {
    return a.encodedLength == b.encodedLength && a.toString() == b.toString();
  }
  return a == b;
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

const _messages = [
  'invalid HTTP/1 request-header field limits',
  'HTTP/1 request-header field name is empty',
  'HTTP/1 request-header field name exceeds its byte limit',
  'invalid HTTP/1 request-header field name',
  'HTTP/1 request-header field value exceeds its byte limit',
  'invalid HTTP/1 request-header field value',
  'HTTP/1 request-header field value has outer whitespace',
  'HTTP/1 request-header field line exceeds its byte limit',
  'HTTP/1 request-header field output is too small',
];

void main() {
  group('properties', () {
    test('fields_round_trip_through_encode', () {
      final nameGen = Gen.list(
          1, 16, Gen.integer(BigInt.zero, BigInt.from(_tchars.length - 1)));
      final valueGen = Gen.list(
          0, 32, Gen.integer(BigInt.zero, BigInt.from(_values.length - 1)));
      final gen = Gen.tuple2(nameGen, valueGen);
      _check(
        'field-map',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9401),
          PbtOptions(numTests: 300, seed: BigInt.from(9401)),
          (rng) => gen.sample(rng),
          (pair) {
            final name = Uint8List.fromList(
                [for (final c in pair.$1) _tchars.codeUnitAt(c.toInt())]);
            var value = Uint8List.fromList(
                [for (final c in pair.$2) _values.codeUnitAt(c.toInt())]);
            // Frame non-empty values past the outer-whitespace rule.
            if (value.isNotEmpty) {
              value = Uint8List.fromList([0x41, ...value, 0x42]);
            }
            final limits = Http1RequestHeaderFieldLimits(64, 512, 2048);
            final result = _tryValidate(name, value, limits);
            if (result is! Http1RequestHeaderField) {
              return false;
            }
            if (result.encodedLength != name.length + value.length + 4) {
              return false;
            }
            final output = Uint8List(result.encodedLength + 8);
            final encoded = encodeHttp1RequestHeaderField(result, output);
            return _bytesEqual(encoded, [
              ...name,
              0x3a,
              0x20,
              ...value,
              0x0d,
              0x0a,
            ]);
          },
        ),
      );
    });

    test('validation is deterministic', () {
      final nameGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(nameGen, valueGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9402),
          PbtOptions(numTests: 300, seed: BigInt.from(9402)),
          (rng) => gen.sample(rng),
          (pair) {
            final name =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final value =
                Uint8List.fromList([for (final b in pair.$2) b.toInt()]);
            final limits = Http1RequestHeaderFieldLimits(64, 512, 580);
            final a = _tryValidate(name, value, limits);
            final b = _tryValidate(name, value, limits);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('validation_matches_the_byte_model', () {
      final nameGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(nameGen, valueGen);
      _check(
        'byte-model',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9403),
          PbtOptions(numTests: 500, seed: BigInt.from(9403)),
          (rng) => gen.sample(rng),
          (pair) {
            final name = [for (final b in pair.$1) b.toInt()];
            final value = [for (final b in pair.$2) b.toInt()];
            final limits = Http1RequestHeaderFieldLimits(8, 16, 24);
            final result = _tryValidate(
                Uint8List.fromList(name), Uint8List.fromList(value), limits);
            if (name.isEmpty) {
              return result is EmptyName;
            }
            if (name.length > 8) {
              return result is NameTooLong;
            }
            if (!name.every(_isToken)) {
              return result is InvalidName;
            }
            if (value.length > 16) {
              return result is ValueTooLong;
            }
            if (!value.every(_isValueByte)) {
              return result is InvalidValue;
            }
            if (value.isNotEmpty &&
                (value.first == 0x20 ||
                    value.first == 0x09 ||
                    value.last == 0x20 ||
                    value.last == 0x09)) {
              return result is ValueHasOuterWhitespace;
            }
            if (name.length + value.length + 4 > 24) {
              return result is LineTooLong;
            }
            return result is Http1RequestHeaderField &&
                result.encodedLength == name.length + value.length + 4;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final nameGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final valueGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(nameGen, valueGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(9404),
          PbtOptions(numTests: 300, seed: BigInt.from(9404)),
          (rng) => gen.sample(rng),
          (pair) {
            final name =
                Uint8List.fromList([for (final b in pair.$1) b.toInt()]);
            final value =
                Uint8List.fromList([for (final b in pair.$2) b.toInt()]);
            final limits = Http1RequestHeaderFieldLimits(64, 512, 580);
            final result = _tryValidate(name, value, limits);
            if (result is Http1RequestHeaderField) {
              final text = result.toString();
              if (!text.startsWith('Http1RequestHeaderField { ')) {
                return false;
              }
              return text.contains('"[REDACTED]"') &&
                  text.contains('name_length: ${name.length}') &&
                  text.contains('value_length: ${value.length}');
            }
            if (result is! Http1RequestHeaderFieldError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
