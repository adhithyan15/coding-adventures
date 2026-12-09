/// Property tests for `coding_adventures_x509_certificate_version`,
/// using the in-lane `pbt` package: small-value outcomes,
/// decoding determinism, offset locality, and redaction — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_certificate_version/x509_certificate_version.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Object _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    return decodeExplicitX509CertificateVersion(decoder, root);
  } on X509CertificateVersionError catch (e) {
    return e;
  } on Asn1Exception catch (e) {
    // Outer framing failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'FRAMING ${e.kind}';
  }
}

void main() {
  group('properties', () {
    test('single_byte_values_map_to_versions', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'value-map',
        checkProperty<BigInt>(
          BigInt.from(7201),
          PbtOptions(numTests: 300, seed: BigInt.from(7201)),
          (rng) => gen.sample(rng),
          (k) {
            final v = k.toInt();
            final encoded = Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, v]);
            final result = _tryDecode(encoded);
            if (v == 1) {
              return result == X509CertificateVersion.v2;
            }
            if (v == 2) {
              return result == X509CertificateVersion.v3;
            }
            if (result is! X509CertificateVersionError) {
              return false;
            }
            if (v == 0) {
              return result.kind is ExplicitDefault && result.offset == 4;
            }
            if (v < 128) {
              return result.kind is UnsupportedVersion && result.offset == 4;
            }
            return result.kind ==
                    const InvalidInteger(Asn1ErrorKind.negativeInteger) &&
                result.offset == 4;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(7202),
          PbtOptions(numTests: 300, seed: BigInt.from(7202)),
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
          BigInt.from(7203),
          PbtOptions(numTests: 300, seed: BigInt.from(7203)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is! X509CertificateVersionError) {
              return true;
            }
            // Offsets point at or just past the input (the TooLong
            // analogue here is bounded by small headers).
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
          BigInt.from(7204),
          PbtOptions(numTests: 300, seed: BigInt.from(7204)),
          (rng) => gen.sample(rng),
          (k) {
            final v = k.toInt();
            final encoded = Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, v]);
            final result = _tryDecode(encoded);
            if (result is X509CertificateVersion) {
              return true;
            }
            if (result is! X509CertificateVersionError) {
              return false;
            }
            final text = result.toString();
            const prefix = 'X.509 certificate version error ';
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
