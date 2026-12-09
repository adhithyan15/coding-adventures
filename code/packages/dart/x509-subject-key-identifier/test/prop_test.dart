/// Property tests for `coding_adventures_x509_subject_key_identifier`,
/// using the in-lane `pbt` package: identifier round-trips,
/// decoding determinism, offset locality, and redaction — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_key_identifier/x509_subject_key_identifier.dart';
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

Object _tryDecode(Uint8List encoded, int maximumIdentifierBytes) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    final generic = decodeX509Extension(decoder, root);
    return decodeSubjectKeyIdentifier(
      decoder,
      generic,
      SubjectKeyIdentifierPolicy(maximumIdentifierBytes),
    );
  } on SubjectKeyIdentifierError catch (e) {
    return e;
  } on SubjectKeyIdentifierPolicyError catch (e) {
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

bool _bytesEqual(List<int> a, List<int> b) {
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
    test('identifiers_round_trip_under_fitting_ceilings', () {
      final gen = Gen.list(1, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'identifier-map',
        checkProperty<List<BigInt>>(
          BigInt.from(9001),
          PbtOptions(numTests: 300, seed: BigInt.from(9001)),
          (rng) => gen.sample(rng),
          (content) {
            final bytes = [for (final b in content) b.toInt()];
            final payload = _element(0x04, bytes);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x0e], payload));
            for (final ceiling in [bytes.length, bytes.length + 7, 4096]) {
              final result = _tryDecode(encoded, ceiling);
              if (result is! SubjectKeyIdentifier) {
                return false;
              }
              if (!_bytesEqual(result.identifier, bytes)) {
                return false;
              }
            }
            if (bytes.length >= 2) {
              final result = _tryDecode(encoded, bytes.length - 1);
              if (result is! SubjectKeyIdentifierError) {
                return false;
              }
              if (result.kind is! IdentifierTooLong) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(9002),
          PbtOptions(numTests: 300, seed: BigInt.from(9002)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded, 64);
            final b = _tryDecode(encoded, 64);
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
          BigInt.from(9003),
          PbtOptions(numTests: 300, seed: BigInt.from(9003)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded, 64);
            if (result is! SubjectKeyIdentifierError) {
              return true;
            }
            // Offsets point at or just past the input (the
            // structure/identifier analogues here are bounded by
            // small headers).
            return result.offset >= 0 && result.offset <= encoded.length + 2;
          },
        ),
      );
    });

    test('renderings_leak_no_identifier_bytes', () {
      final first = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'redacted',
        checkProperty<BigInt>(
          BigInt.from(9004),
          PbtOptions(numTests: 300, seed: BigInt.from(9004)),
          (rng) => first.sample(rng),
          (k) {
            final v = k.toInt();
            // A 21-byte identifier under a ceiling of 20 always
            // fails too-long; the rendering must not echo bytes.
            final bytes = [
              v,
              for (var index = 1; index < 21; index++) (v + index) & 0xff
            ];
            final payload = _element(0x04, bytes);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x0e], payload));
            final result = _tryDecode(encoded, 20);
            if (result is! SubjectKeyIdentifierError) {
              return false;
            }
            final text = result.toString();
            const prefix = 'X.509 Subject Key Identifier error ';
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
