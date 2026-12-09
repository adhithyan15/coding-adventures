/// Property tests for `coding_adventures_x509_basic_constraints`,
/// using the in-lane `pbt` package: cA/path-length round-trips,
/// decoding determinism, offset locality, and redaction — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_basic_constraints/x509_basic_constraints.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<int> _derLength(int length) {
  if (length < 128) {
    return [length];
  }
  final bytes = <int>[];
  var remaining = length;
  while (remaining > 0) {
    bytes.add(remaining & 0xff);
    remaining >>= 8;
  }
  return [0x80 | bytes.length, ...bytes.reversed];
}

List<int> _element(int tag, List<int> value) =>
    [tag, ..._derLength(value.length), ...value];

List<int> _extension(List<int> oidContents, List<int> payload) => _element(
    0x30, [..._element(0x06, oidContents), ..._element(0x04, payload)]);

Object _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    final generic = decodeX509Extension(decoder, root);
    return decodeBasicConstraints(decoder, generic);
  } on BasicConstraintsError catch (e) {
    return e;
  } on X509ExtensionError catch (e) {
    // Generic-extension failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'EXTENSION ${e.kind}';
  } on Asn1Exception catch (e) {
    // Outer framing failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'FRAMING ${e.kind}';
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

void main() {
  group('properties', () {
    test('ca_forms_round_trip', () {
      final firstGen = Gen.integer(BigInt.one, BigInt.from(127));
      final restGen =
          Gen.list(0, 7, Gen.integer(BigInt.zero, BigInt.from(255)));
      final shapeGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final gen = Gen.tuple3(firstGen, restGen, shapeGen);
      _check(
        'ca-map',
        checkProperty<(BigInt, List<BigInt>, BigInt)>(
          BigInt.from(9801),
          PbtOptions(numTests: 300, seed: BigInt.from(9801)),
          (rng) => gen.sample(rng),
          (triple) {
            final shape = triple.$3.toInt();
            final pathBytes = [
              triple.$1.toInt(),
              for (final b in triple.$2) b.toInt()
            ];
            final List<List<int>> children;
            if (shape == 0) {
              children = [];
            } else if (shape == 1) {
              children = [
                [0x01, 0x01, 0xff]
              ];
            } else {
              children = [
                [0x01, 0x01, 0xff],
                _element(0x02, pathBytes),
              ];
            }
            final payload =
                _element(0x30, [for (final child in children) ...child]);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x13], payload));
            final result = _tryDecode(encoded);
            if (result is! BasicConstraints) {
              return false;
            }
            if (shape == 0) {
              return !result.isCa && result.pathLenConstraint == null;
            }
            if (!result.isCa) {
              return false;
            }
            if (shape == 1) {
              return result.pathLenConstraint == null;
            }
            final pathLen = result.pathLenConstraint;
            return pathLen != null &&
                _bytesEqual(pathLen.signedBytes, pathBytes);
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(9802),
          PbtOptions(numTests: 300, seed: BigInt.from(9802)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            return a == b;
          },
        ),
      );
    });

    test('error_offsets_stay_local', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'locality',
        checkProperty<List<BigInt>>(
          BigInt.from(9803),
          PbtOptions(numTests: 300, seed: BigInt.from(9803)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is! BasicConstraintsError) {
              return true;
            }
            // Offsets point at or just past the input (the
            // structure/ca/path-length analogues here are bounded
            // by small headers).
            return result.offset >= 0 && result.offset <= encoded.length + 2;
          },
        ),
      );
    });

    test('renderings_leak_no_value_bytes', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'redacted',
        checkProperty<BigInt>(
          BigInt.from(9804),
          PbtOptions(numTests: 300, seed: BigInt.from(9804)),
          (rng) => gen.sample(rng),
          (k) {
            final v = k.toInt();
            // A negative path length with a varying low byte: the
            // failure must name only the kind and offset.
            final payload = _element(0x30, [
              ...[0x01, 0x01, 0xff],
              ..._element(0x02, [0x80 | (v & 0x7f)]),
            ]);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x13], payload));
            final result = _tryDecode(encoded);
            if (result is BasicConstraints) {
              return false;
            }
            if (result is! BasicConstraintsError) {
              return false;
            }
            final text = result.toString();
            const prefix = 'X.509 basic constraints error ';
            if (!text.startsWith(prefix) || !text.contains('at byte ')) {
              return false;
            }
            // Multi-digit values must not appear verbatim past the
            // fixed prefix (which itself contains '50' via X.509).
            final body = text.substring(prefix.length);
            if (v >= 10 &&
                body.contains(v.toString()) &&
                v.toString() != result.offset.toString()) {
              return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
