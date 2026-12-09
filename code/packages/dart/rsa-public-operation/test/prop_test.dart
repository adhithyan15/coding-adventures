/// Property tests for `coding_adventures_rsa_public_operation`,
/// using the in-lane `pbt` package: a BigInt model over small
/// keys, width preservation, and check order — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _tlv(int tag, List<int> value) =>
    Uint8List.fromList([tag, value.length, ...value]);

Uint8List _sequence(List<Uint8List> fields) {
  final value = [for (final field in fields) ...field];
  return _tlv(0x30, value);
}

Uint8List _positiveInteger(List<int> magnitude) {
  final contents = <int>[];
  if (magnitude.isNotEmpty && magnitude.first & 0x80 != 0) {
    contents.add(0);
  }
  contents.addAll(magnitude);
  return _tlv(0x02, contents);
}

Uint8List _exponent(BigInt value) {
  var bytes = <int>[];
  var remaining = value;
  while (remaining > BigInt.zero) {
    bytes.insert(0, (remaining & BigInt.from(0xff)).toInt());
    remaining >>= 8;
  }
  if (bytes.isEmpty) {
    bytes = [0];
  }
  return _positiveInteger(bytes);
}

// Independent model: Dart's own BigInt.modPow over the same inputs.
Uint8List _modelRecover(
  Uint8List modulusBytes,
  BigInt exponent,
  Uint8List signature,
) {
  BigInt fromBytes(Uint8List bytes) {
    var value = BigInt.zero;
    for (final byte in bytes) {
      value = (value << 8) | BigInt.from(byte);
    }
    return value;
  }

  final modulus = fromBytes(modulusBytes);
  final base = fromBytes(signature);
  final recovered = base.modPow(exponent, modulus);
  final hex = recovered.toRadixString(16).padLeft(modulusBytes.length * 2, '0');
  return Uint8List.fromList([
    for (var i = 0; i < hex.length; i += 2)
      int.parse(hex.substring(i, i + 2), radix: 16)
  ]);
}

void main() {
  group('properties', () {
    test('recovery matches BigInt modPow over small keys', () {
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(65535)),
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(65535)),
      );
      _check(
        'modpow model',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(14601),
          PbtOptions(numTests: 300, seed: _b(14601)),
          (rng) => gen.sample(rng),
          (t) {
            // Small odd moduli with a valid exponent below them.
            final modulusValue = (t.$1.toInt() | 1) % 65536;
            if (modulusValue < 3) {
              return true;
            }
            final exponent = [
              BigInt.from(3),
              BigInt.from(17),
              BigInt.from(257)
            ][t.$2.toInt()];
            if (exponent >= BigInt.from(modulusValue)) {
              return true;
            }
            final modulusBytes = Uint8List.fromList([
              (modulusValue >> 8) & 0xff,
              modulusValue & 0xff,
            ]);
            // Normalize away leading zeros for the byte model.
            var start = 0;
            while (
                start < modulusBytes.length - 1 && modulusBytes[start] == 0) {
              start++;
            }
            final normalized = Uint8List.sublistView(modulusBytes, start);
            final signatureValue = t.$3.toInt() % modulusValue;
            final signature = Uint8List.fromList([
              for (var i = normalized.length - 1; i >= 0; i--)
                (signatureValue >> (8 * i)) & 0xff,
            ]);

            final key = _sequence([
              _positiveInteger(normalized),
              _exponent(exponent),
            ]);
            final algorithm = _sequence([
              _tlv(
                  0x06, [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01]),
              Uint8List.fromList([0x05, 0x00]),
            ]);
            final encoded = _sequence([
              algorithm,
              _tlv(0x03, [0, ...key]),
            ]);
            final outer = Asn1Decoder();
            final validated = validateRsaPublicKey(
              decodeX509SubjectPublicKeyInfo(
                outer,
                outer.decodeExact(encoded),
              ),
              RsaPublicKeyPolicy(1, 8192, [exponent]),
              Asn1Limits(),
            );
            final actual = recoverEncodedMessage(
              validated,
              signature,
              RsaPublicOperationLimits(normalized.length),
            );
            final expected = _modelRecover(
              Uint8List.fromList(normalized),
              exponent,
              signature,
            );
            if (actual.length != expected.length) {
              return false;
            }
            for (var i = 0; i < actual.length; i++) {
              if (actual[i] != expected[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('check order gates limits length then range', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(4)),
        Gen.integer(_b(0), _b(4)),
      );
      _check(
        'check order',
        checkProperty<(BigInt, BigInt)>(
          _b(14602),
          PbtOptions(numTests: 200, seed: _b(14602)),
          (rng) => gen.sample(rng),
          (t) {
            // Fixed 2-byte key; hostile ceiling and signature length.
            final key = _sequence([
              _positiveInteger([0x0c, 0xa1]),
              _exponent(BigInt.from(17)),
            ]);
            final algorithm = _sequence([
              _tlv(
                  0x06, [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01]),
              Uint8List.fromList([0x05, 0x00]),
            ]);
            final encoded = _sequence([
              algorithm,
              _tlv(0x03, [0, ...key]),
            ]);
            final outer = Asn1Decoder();
            final validated = validateRsaPublicKey(
              decodeX509SubjectPublicKeyInfo(
                outer,
                outer.decodeExact(encoded),
              ),
              RsaPublicKeyPolicy(1, 8192, [BigInt.from(17)]),
              Asn1Limits(),
            );
            final ceiling = t.$1.toInt();
            final sigLength = t.$2.toInt();
            final signature = Uint8List(sigLength);
            try {
              recoverEncodedMessage(
                validated,
                signature,
                RsaPublicOperationLimits(ceiling),
              );
              return ceiling >= 2 && sigLength == 2;
            } on RsaPublicOperationLimitsError {
              return ceiling <= 0;
            } on RsaPublicOperationError catch (e) {
              if (ceiling <= 0) {
                return false;
              }
              if (ceiling < 2) {
                return e.kind == RsaPublicOperationErrorKind.modulusTooLong;
              }
              if (sigLength != 2) {
                return e.kind ==
                    RsaPublicOperationErrorKind.signatureLengthMismatch;
              }
              // Zero representative: valid length, in range.
              return false;
            }
          },
        ),
      );
    });
  });
}
