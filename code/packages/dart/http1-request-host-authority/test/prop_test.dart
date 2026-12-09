/// Property tests for `coding_adventures_http1_request_host_authority`,
/// using the in-lane `pbt` package: authority round-trips,
/// determinism, the DNS model, and fixed renderings — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_host_authority/http1_request_host_authority.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryValidate(
    Uint8List host, int? port, Http1RequestHostAuthorityLimits limits) {
  try {
    return validateHttp1RequestHostAuthority(host, port, limits);
  } on Http1RequestHostAuthorityError catch (e) {
    return e;
  }
}

bool _isAlnum(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a);

bool _isDigit(int byte) => byte >= 0x30 && byte <= 0x39;

bool _isHexDigit(int byte) =>
    _isDigit(byte) ||
    (byte >= 0x41 && byte <= 0x46) ||
    (byte >= 0x61 && byte <= 0x66);

bool _modelIsNumericComponent(List<int> component) {
  if (component.length >= 2 &&
      component[0] == 0x30 &&
      (component[1] == 0x78 || component[1] == 0x58)) {
    final rest = component.sublist(2);
    return rest.isNotEmpty && rest.every(_isHexDigit);
  }
  return component.isNotEmpty && component.every(_isDigit);
}

bool _modelIsLiteral(List<int> host) {
  final labels = <List<int>>[];
  var start = 0;
  for (var index = 0; index <= host.length; index++) {
    if (index == host.length || host[index] == 0x2e) {
      labels.add(host.sublist(start, index));
      start = index + 1;
    }
  }
  if (labels.length > 4) {
    return false;
  }
  return labels.every(_modelIsNumericComponent);
}

/// Structural equality: values carry no `==` (like the
/// reference, which derives no `PartialEq` for them), so
/// determinism compares field by field.
bool _sameDecode(Object a, Object b) {
  if (a is Http1RequestHostAuthority && b is Http1RequestHostAuthority) {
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

int _lower(int byte) => byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte;

const _messages = [
  'invalid HTTP/1 request Host authority limits',
  'HTTP/1 request Host DNS name is empty',
  'HTTP/1 request Host DNS name exceeds its byte limit',
  'HTTP/1 request Host DNS name contains an empty label',
  'HTTP/1 request Host DNS label exceeds 63 bytes',
  'invalid HTTP/1 request Host DNS label',
  'HTTP/1 request Host authority is an IP literal',
  'HTTP/1 request Host authority port is zero',
  'HTTP/1 request Host authority exceeds its byte limit',
  'HTTP/1 request Host authority output is too small',
];

const _ldh = 'aZ09-';

void main() {
  group('properties', () {
    test('authorities_round_trip_through_encode', () {
      final labelGen =
          Gen.list(1, 12, Gen.integer(BigInt.zero, BigInt.from(4)));
      final labelsGen = Gen.list(1, 4, labelGen);
      final portGen = Gen.integer(BigInt.zero, BigInt.from(65535));
      final gen = Gen.tuple2(labelsGen, portGen);
      _check(
        'authority-map',
        checkProperty<(List<List<BigInt>>, BigInt)>(
          BigInt.from(9601),
          PbtOptions(numTests: 300, seed: BigInt.from(9601)),
          (rng) => gen.sample(rng),
          (pair) {
            // Letter-framed LDH labels: always valid DNS, never a
            // numeric literal.
            final labels = <List<int>>[];
            for (final raw in pair.$1) {
              final inner = [for (final c in raw) _ldh.codeUnitAt(c.toInt())];
              labels.add([0x68, ...inner, 0x78]);
            }
            final flat = <int>[];
            for (var index = 0; index < labels.length; index++) {
              if (index > 0) {
                flat.add(0x2e);
              }
              flat.addAll(labels[index]);
            }
            final host = Uint8List.fromList(flat);
            final port = pair.$2.toInt();
            final limits = Http1RequestHostAuthorityLimits(253, 259);
            final result = _tryValidate(host, port == 0 ? 1 : port, limits);
            if (result is! Http1RequestHostAuthority) {
              return false;
            }
            final effectivePort = port == 0 ? 1 : port;
            final expected = [
              ...host.map(_lower),
              0x3a,
              ...'$effectivePort'.codeUnits,
            ];
            if (result.encodedLength != expected.length) {
              return false;
            }
            final output = Uint8List(expected.length + 8);
            final encoded = encodeHttp1RequestHostAuthority(result, output);
            return _bytesEqual(encoded, expected);
          },
        ),
      );
    });

    test('validation is deterministic', () {
      final hostGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final portGen = Gen.integer(BigInt.zero, BigInt.from(65535));
      final nullGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(hostGen, portGen, nullGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(9602),
          PbtOptions(numTests: 300, seed: BigInt.from(9602)),
          (rng) => gen.sample(rng),
          (triple) {
            final host =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            final port = triple.$3.toInt() == 0 ? null : triple.$2.toInt();
            final limits = Http1RequestHostAuthorityLimits(253, 259);
            final a = _tryValidate(host, port, limits);
            final b = _tryValidate(host, port, limits);
            return _sameDecode(a, b);
          },
        ),
      );
    });

    test('validation_matches_the_dns_model', () {
      final hostGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final portGen = Gen.integer(BigInt.zero, BigInt.from(70000));
      final nullGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(hostGen, portGen, nullGen);
      _check(
        'dns-model',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(9603),
          PbtOptions(numTests: 500, seed: BigInt.from(9603)),
          (rng) => gen.sample(rng),
          (triple) {
            final host = [for (final b in triple.$1) b.toInt()];
            final rawPort = triple.$2.toInt();
            final port = triple.$3.toInt() == 0 ? null : rawPort;
            final limits = Http1RequestHostAuthorityLimits(16, 24);
            Object result;
            try {
              result = validateHttp1RequestHostAuthority(
                  Uint8List.fromList(host), port, limits);
            } on Http1RequestHostAuthorityError catch (e) {
              result = e;
            } on ArgumentError {
              return port != null && (port < 0 || port > 65535);
            }
            if (port != null && (port < 0 || port > 65535)) {
              return false;
            }
            if (host.isEmpty) {
              return result is EmptyHost;
            }
            if (host.length > 16) {
              return result is HostTooLong;
            }
            final labels = <List<int>>[];
            var start = 0;
            for (var index = 0; index <= host.length; index++) {
              if (index == host.length || host[index] == 0x2e) {
                labels.add(host.sublist(start, index));
                start = index + 1;
              }
            }
            for (final label in labels) {
              if (label.isEmpty) {
                return result is EmptyLabel;
              }
              if (label.length > 63) {
                return result is LabelTooLong;
              }
              if (!_isAlnum(label.first) ||
                  !_isAlnum(label.last) ||
                  !label.every((b) => _isAlnum(b) || b == 0x2d)) {
                return result is InvalidLabel;
              }
            }
            if (_modelIsLiteral(host)) {
              return result is IpLiteral;
            }
            if (port == 0) {
              return result is ZeroPort;
            }
            final encoded =
                host.length + (port == null ? 0 : 1 + '$port'.length);
            if (encoded > 24) {
              return result is AuthorityTooLong;
            }
            return result is Http1RequestHostAuthority &&
                result.encodedLength == encoded;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final hostGen =
          Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      final portGen = Gen.integer(BigInt.zero, BigInt.from(65535));
      final nullGen = Gen.integer(BigInt.zero, BigInt.one);
      final gen = Gen.tuple3(hostGen, portGen, nullGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, BigInt, BigInt)>(
          BigInt.from(9604),
          PbtOptions(numTests: 300, seed: BigInt.from(9604)),
          (rng) => gen.sample(rng),
          (triple) {
            final host =
                Uint8List.fromList([for (final b in triple.$1) b.toInt()]);
            final port = triple.$3.toInt() == 0 ? null : triple.$2.toInt();
            final limits = Http1RequestHostAuthorityLimits(253, 259);
            final result = _tryValidate(host, port, limits);
            if (result is Http1RequestHostAuthority) {
              final text = result.toString();
              if (!text.startsWith('Http1RequestHostAuthority { ')) {
                return false;
              }
              return text.contains('"[REDACTED]"') &&
                  text.contains('host_length: ${host.length}');
            }
            if (result is! Http1RequestHostAuthorityError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
