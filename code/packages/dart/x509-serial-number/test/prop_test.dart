/// Property tests for `coding_adventures_x509_serial_number`,
/// using the in-lane `pbt` package: valid-value acceptance,
/// boundary enforcement, decoding determinism, and redaction —
/// all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Frame [content] as one DER INTEGER element.
Uint8List _frame(List<int> content) {
  if (content.length < 128) {
    return Uint8List.fromList([0x02, content.length, ...content]);
  }
  final lenBytes = <int>[];
  var n = content.length;
  while (n > 0) {
    lenBytes.insert(0, n & 0xFF);
    n >>= 8;
  }
  return Uint8List.fromList(
      [0x02, 0x80 | lenBytes.length, ...lenBytes, ...content]);
}

Object? _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    return decodeX509SerialNumber(decoder.decodeExact(encoded));
  } on X509SerialNumberError catch (e) {
    return e;
  } on Asn1Exception catch (e) {
    // Outer framing failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'FRAMING ${e.kind}';
  }
}

void main() {
  group('properties', () {
    test('canonical positive values decode', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(1), BigInt.from(20)),
        Gen.list(1, 20, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'acceptance',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6801),
          PbtOptions(numTests: 300, seed: BigInt.from(6801)),
          (rng) => gen.sample(rng),
          (t) {
            var content = [for (final b in t.$2) b.toInt()];
            // Canonicalize: positive, minimal, within the bound.
            if (content.length > 20) {
              content = content.sublist(0, 20);
            }
            if (content[0] == 0) {
              content[0] = 1;
            }
            if (content[0] & 0x80 != 0) {
              if (content.length == 20) {
                content[0] &= 0x7F;
                if (content[0] == 0) {
                  content[0] = 1;
                }
              } else {
                content.insert(0, 0);
              }
            }
            final result = _tryDecode(_frame(content));
            if (result is! X509SerialNumber) {
              return false;
            }
            return result.encodedLen == content.length &&
                result.magnitude.length ==
                    (content[0] == 0 ? content.length - 1 : content.length);
          },
        ),
      );
    });

    test('twenty-first octet always rejected', () {
      final gen = Gen.list(21, 40, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'too-long',
        checkProperty<List<BigInt>>(
          BigInt.from(6802),
          PbtOptions(numTests: 300, seed: BigInt.from(6802)),
          (rng) => gen.sample(rng),
          (bytes) {
            var content = [for (final b in bytes) b.toInt()];
            if (content[0] & 0x80 != 0) {
              content[0] &= 0x7F;
            }
            if (content[0] == 0) {
              content[0] = 1;
            }
            final result = _tryDecode(_frame(content));
            // Minimal positive over-long contents must report
            // TooLong (at worst the dep rejects first, which the
            // lane wraps as Structure — never success).
            if (result is X509SerialNumber) {
              return false;
            }
            if (result is X509SerialNumberError) {
              return result.kind is TooLong || result.kind is Structure;
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 28, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(6803),
          PbtOptions(numTests: 300, seed: BigInt.from(6803)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            if (a is X509SerialNumber && b is X509SerialNumber) {
              return a == b;
            }
            return a == b;
          },
        ),
      );
    });

    test('renderings leak no value bytes', () {
      final gen = Gen.list(1, 20, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'redacted',
        checkProperty<List<BigInt>>(
          BigInt.from(6804),
          PbtOptions(numTests: 300, seed: BigInt.from(6804)),
          (rng) => gen.sample(rng),
          (bytes) {
            var content = [for (final b in bytes) b.toInt()];
            if (content[0] & 0x80 != 0) {
              content = [0, ...content];
              if (content.length > 20) {
                content = content.sublist(0, 20);
                content[0] = 1;
              }
            }
            if (content[0] == 0 && content.length > 1) {
              content[0] = 1;
            }
            final result = _tryDecode(_frame(content));
            if (result is! X509SerialNumber) {
              return true;
            }
            return result.toString() ==
                'X509SerialNumber { encoded_len: ${content.length}, '
                    'magnitude_len: ${result.magnitude.length} }';
          },
        ),
      );
    });
  });
}
