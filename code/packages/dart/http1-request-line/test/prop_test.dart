/// Property tests for `coding_adventures_http1_request_line`,
/// using the in-lane `pbt` package: line round-trips,
/// determinism, the validation model, and fixed renderings —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_line/http1_request_line.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryValidate(Uint8List method, Uint8List target,
    Http1RequestVersion version, Http1RequestLineLimits limits) {
  try {
    return validateHttp1RequestLine(method, target, version, limits);
  } on Http1RequestLineError catch (e) {
    return e;
  }
}

bool _isToken(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    '!#\$%&\'*+-.^_`|~'.codeUnits.contains(byte);

bool _isPchar(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    '-._~!\$&\'()*+,;=:@'.codeUnits.contains(byte);

bool _isHex(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x46) ||
    (byte >= 0x61 && byte <= 0x66);

bool _modelIsOriginForm(List<int> target) {
  var index = 0;
  var inQuery = false;
  while (index < target.length) {
    final byte = target[index];
    if (byte == 0x25) {
      if (index + 2 >= target.length ||
          !_isHex(target[index + 1]) ||
          !_isHex(target[index + 2])) {
        return false;
      }
      index += 3;
      continue;
    }
    if (!inQuery && byte == 0x3f) {
      inQuery = true;
    } else if (!(_isPchar(byte) || byte == 0x2f || (inQuery && byte == 0x3f))) {
      return false;
    }
    index += 1;
  }
  return true;
}

/// Structural equality: values carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1RequestLine && b is Http1RequestLine) {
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
  'invalid HTTP/1 request-line limits',
  'HTTP/1 request method is empty',
  'HTTP/1 request method exceeds its byte limit',
  'invalid HTTP/1 request method',
  'HTTP/1 request target is empty',
  'HTTP/1 request target exceeds its byte limit',
  'HTTP/1 request target is not origin-form',
  'invalid HTTP/1 request target',
  'HTTP/1 request line exceeds its byte limit',
  'HTTP/1 request-line output is too small',
];

const _tchars = 'aZ0!#\$%&\'*+-.^_`|~';
const _pchars = 'aZ09-._~!\$&\'()*+,;=:@/%?';

void main() {
  group('properties', () {
    test('lines_round_trip_through_encode', () {
      final methodGen = Gen.list(
          1, 8, Gen.integer(BigInt.zero, BigInt.from(_tchars.length - 1)));
      final targetGen = Gen.list(
          0, 24, Gen.integer(BigInt.zero, BigInt.from(_pchars.length - 1)));
      final versionGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(methodGen, targetGen, versionGen);
      _check(
        'line-map',
        checkProperty<(List<BigInt>, List<BigInt>, BigInt)>(
          BigInt.from(10101),
          PbtOptions(numTests: 300, seed: BigInt.from(10101)),
          (rng) => gen.sample(rng),
          (triple) {
            final method = Uint8List.fromList(
                [for (final c in triple.$1) _tchars.codeUnitAt(c.toInt())]);
            // Escape every '%' so the target keeps its grammar.
            final raw = [
              for (final c in triple.$2) _pchars.codeUnitAt(c.toInt())
            ];
            final cooked = <int>[0x2f];
            for (final byte in raw) {
              if (byte == 0x25) {
                cooked.addAll([0x25, 0x32, 0x35]);
              } else {
                cooked.add(byte);
              }
            }
            final target = Uint8List.fromList(cooked);
            final version = triple.$3.toInt() == 0
                ? Http1RequestVersion.http10
                : Http1RequestVersion.http11;
            final limits = Http1RequestLineLimits(32, 8192, 8192);
            final result = _tryValidate(method, target, version, limits);
            if (result is! Http1RequestLine) {
              return false;
            }
            final versionBytes = version == Http1RequestVersion.http10
                ? 'HTTP/1.0'.codeUnits
                : 'HTTP/1.1'.codeUnits;
            final expected = [
              ...method,
              0x20,
              ...target,
              0x20,
              ...versionBytes,
              0x0d,
              0x0a,
            ];
            if (result.encodedLength != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length + 8);
            final encoded = encodeHttp1RequestLine(result, output);
            return _bytesEqual(encoded, expected);
          },
        ),
      );
    });

    test('validation is deterministic', () {
      final methodGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final targetGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final versionGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(methodGen, targetGen, versionGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>, BigInt)>(
          BigInt.from(10102),
          PbtOptions(numTests: 300, seed: BigInt.from(10102)),
          (rng) => gen.sample(rng),
          (triple) {
            final method =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            final target =
                Uint8List.fromList([for (final b in triple.$2) b.toInt()]);
            final version = triple.$3.toInt() == 0
                ? Http1RequestVersion.http10
                : Http1RequestVersion.http11;
            final limits = Http1RequestLineLimits(16, 256, 300);
            final a = _tryValidate(method, target, version, limits);
            final b = _tryValidate(method, target, version, limits);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('validation_matches_the_model', () {
      final methodGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final targetGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final versionGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(methodGen, targetGen, versionGen);
      _check(
        'line-model',
        checkProperty<(List<BigInt>, List<BigInt>, BigInt)>(
          BigInt.from(10103),
          PbtOptions(numTests: 500, seed: BigInt.from(10103)),
          (rng) => gen.sample(rng),
          (triple) {
            final method = [for (final b in triple.$1) b.toInt()];
            final target = [for (final b in triple.$2) b.toInt()];
            final version = triple.$3.toInt() == 0
                ? Http1RequestVersion.http10
                : Http1RequestVersion.http11;
            final limits = Http1RequestLineLimits(8, 16, 32);
            final result = _tryValidate(Uint8List.fromList(method),
                Uint8List.fromList(target), version, limits);
            if (method.isEmpty) {
              return result is EmptyMethod;
            }
            if (method.length > 8) {
              return result is MethodTooLong;
            }
            if (!method.every(_isToken)) {
              return result is InvalidMethod;
            }
            if (target.isEmpty) {
              return result is EmptyTarget;
            }
            if (target.length > 16) {
              return result is TargetTooLong;
            }
            if (target.first != 0x2f) {
              return result is TargetNotOriginForm;
            }
            if (!_modelIsOriginForm(target)) {
              return result is InvalidTarget;
            }
            if (method.length + target.length + 12 > 32) {
              return result is LineTooLong;
            }
            return result is Http1RequestLine &&
                result.encodedLength == method.length + target.length + 12;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final methodGen =
          Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      final targetGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final versionGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(methodGen, targetGen, versionGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, List<BigInt>, BigInt)>(
          BigInt.from(10104),
          PbtOptions(numTests: 300, seed: BigInt.from(10104)),
          (rng) => gen.sample(rng),
          (triple) {
            final method =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            final target =
                Uint8List.fromList([for (final b in triple.$2) b.toInt()]);
            final version = triple.$3.toInt() == 0
                ? Http1RequestVersion.http10
                : Http1RequestVersion.http11;
            final limits = Http1RequestLineLimits(16, 256, 300);
            final result = _tryValidate(method, target, version, limits);
            if (result is Http1RequestLine) {
              final text = result.toString();
              if (!text.startsWith('Http1RequestLine { ')) {
                return false;
              }
              return text.contains('"[REDACTED]"') &&
                  text.contains('method_length: ${method.length}') &&
                  text.contains('target_length: ${target.length}');
            }
            if (result is! Http1RequestLineError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
