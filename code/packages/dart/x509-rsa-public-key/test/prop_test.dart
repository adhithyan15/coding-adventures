/// Property tests for `coding_adventures_x509_rsa_public_key`,
/// using the in-lane `pbt` package: policy validation,
/// key-shape round-trips, and rendering redaction — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _sequence(List<Uint8List> fields) {
  final value = [for (final field in fields) ...field];
  assert(value.length < 128);
  return Uint8List.fromList([0x30, value.length, ...value]);
}

Uint8List _positiveInteger(List<int> magnitude) {
  final contents = <int>[];
  if (magnitude.isNotEmpty && magnitude.first & 0x80 != 0) {
    contents.add(0);
  }
  contents.addAll(magnitude);
  return Uint8List.fromList([0x02, contents.length, ...contents]);
}

Uint8List _spkiWith(List<int> key) => _sequence([
      _sequence([
        Uint8List.fromList(
          [0x06, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01],
        ),
        Uint8List.fromList([0x05, 0x00]),
      ]),
      Uint8List.fromList([0x03, key.length + 1, 0, ...key]),
    ]);

void main() {
  group('properties', () {
    test('policies validate exactly the documented rules', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(5000)),
        Gen.integer(_b(0), _b(5000)),
        Gen.list(0, 4, Gen.integer(_b(0), _b(70000))),
      );
      _check(
        'policy model',
        checkProperty<(BigInt, BigInt, List<BigInt>)>(
          _b(14501),
          PbtOptions(numTests: 400, seed: _b(14501)),
          (rng) => gen.sample(rng),
          (t) {
            final minimum = t.$1.toInt();
            final maximum = t.$2.toInt();
            final exponents = t.$3;
            RsaPublicKeyPolicyDefinitionErrorKind? expected;
            if (minimum == 0) {
              expected =
                  RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits;
            } else if (minimum > maximum) {
              expected =
                  RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange;
            } else if (exponents.isEmpty) {
              expected = RsaPublicKeyPolicyDefinitionErrorKind
                  .emptyAllowedPublicExponents;
            } else {
              final seen = <BigInt>{};
              for (final exponent in exponents) {
                if (exponent < BigInt.from(3) || exponent.isEven) {
                  expected = RsaPublicKeyPolicyDefinitionErrorKind
                      .invalidAllowedPublicExponent;
                  break;
                }
                if (!seen.add(exponent)) {
                  expected = RsaPublicKeyPolicyDefinitionErrorKind
                      .duplicateAllowedPublicExponent;
                  break;
                }
              }
            }
            try {
              final policy = RsaPublicKeyPolicy(
                minimum,
                maximum,
                exponents,
              );
              return expected == null &&
                  policy.minimumModulusBits == minimum &&
                  policy.maximumModulusBits == maximum &&
                  policy.allowedPublicExponents.length == exponents.length;
            } on RsaPublicKeyPolicyDefinitionError catch (e) {
              return e.kind == expected;
            }
          },
        ),
      );
    });

    test('well-formed keys validate with exact evidence', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(8), _b(24)),
        Gen.integer(_b(0), _b(2)),
      );
      _check(
        'evidence model',
        checkProperty<(BigInt, BigInt)>(
          _b(14502),
          PbtOptions(numTests: 200, seed: _b(14502)),
          (rng) => gen.sample(rng),
          (t) {
            final bits = t.$1.toInt();
            // Exponents stay below the modulus floor.
            final choices = bits < 10
                ? [BigInt.from(3), BigInt.from(17), BigInt.from(127)]
                : [BigInt.from(3), BigInt.from(17), BigInt.from(257)];
            final exponent = choices[t.$2.toInt()];
            // Canonical odd modulus with the exact top bit.
            final byteLength = (bits + 7) ~/ 8;
            final magnitude = List.filled(byteLength, 0x42);
            magnitude[0] = 1 << ((bits - 1) % 8);
            magnitude[byteLength - 1] |= 1;
            var exponentBytes = <int>[];
            var remaining = exponent;
            while (remaining > BigInt.zero) {
              exponentBytes.insert(
                0,
                (remaining & BigInt.from(0xff)).toInt(),
              );
              remaining >>= 8;
            }
            final key = _sequence([
              _positiveInteger(magnitude),
              _positiveInteger(exponentBytes),
            ]);
            final encoded = _spkiWith(key);
            final outer = Asn1Decoder();
            final value = validateRsaPublicKey(
              decodeX509SubjectPublicKeyInfo(
                outer,
                outer.decodeExact(encoded),
              ),
              RsaPublicKeyPolicy(1, 8192, [exponent]),
              Asn1Limits(),
            );
            if (value.modulusBits != bits || value.publicExponent != exponent) {
              return false;
            }
            if (value.modulus.length != magnitude.length) {
              return false;
            }
            for (var i = 0; i < magnitude.length; i++) {
              if (value.modulus[i] != magnitude[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('error renderings keep the category grammar', () {
      final gen = Gen.bytes(0, 64);
      final grammar = RegExp(
        r'^RSA public-key error '
        r'[A-Za-z]+(\([A-Za-z]+(\([A-Za-z]+\))?\))? at payload byte \d+$',
      );
      _check(
        'redaction',
        checkProperty<Uint8List>(
          _b(14503),
          PbtOptions(numTests: 400, seed: _b(14503)),
          (rng) => gen.sample(rng),
          (input) {
            try {
              final outer = Asn1Decoder();
              validateRsaPublicKey(
                decodeX509SubjectPublicKeyInfo(
                  outer,
                  outer.decodeExact(input),
                ),
                RsaPublicKeyPolicy(1, 8192, [BigInt.from(3)]),
                Asn1Limits(),
              );
              return true;
            } on RsaPublicKeyError catch (e) {
              return grammar.hasMatch('$e');
            } on X509SubjectPublicKeyInfoError {
              return true;
            } on Asn1Exception {
              return true;
            }
          },
        ),
      );
    });
  });
}
