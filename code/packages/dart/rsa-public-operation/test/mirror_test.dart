/// Mirror tests for `coding_adventures_rsa_public_operation`:
/// every reference test transcribed.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_rsa_public_operation/rsa_public_operation.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

const List<int> _rsaOidDer = [
  0x2a,
  0x86,
  0x48,
  0x86,
  0xf7,
  0x0d,
  0x01,
  0x01,
  0x01
];

Uint8List _length(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final bytes = <int>[];
  var remaining = length;
  while (remaining > 0) {
    bytes.insert(0, remaining & 0xff);
    remaining >>= 8;
  }
  return Uint8List.fromList([0x80 | bytes.length, ...bytes]);
}

Uint8List _tlv(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._length(value.length), ...value]);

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

ValidatedRsaPublicKey _validatedKey(
  List<int> encoded,
  List<BigInt> allowedExponents,
) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  final policy = RsaPublicKeyPolicy(
    2,
    encoded.length * 8,
    allowedExponents,
  );
  return validateRsaPublicKey(spki, policy, Asn1Limits());
}

Uint8List _spki(List<int> modulus, BigInt publicExponent) {
  final key = _sequence([
    _positiveInteger(modulus),
    _exponent(publicExponent),
  ]);
  final algorithm = _sequence([
    _tlv(0x06, _rsaOidDer),
    Uint8List.fromList([0x05, 0x00]),
  ]);
  final bitString = [0, ...key];
  return _sequence([algorithm, _tlv(0x03, bitString)]);
}

Uint8List _unhex(String hex, int n) {
  assert(hex.length == n * 2);
  return Uint8List.fromList([
    for (var i = 0; i < hex.length; i += 2)
      int.parse(hex.substring(i, i + 2), radix: 16)
  ]);
}

void main() {
  group('mirrors', () {
    test('validates nonzero operational limit without retaining values', () {
      try {
        RsaPublicOperationLimits(0);
        fail('expected an error');
      } on RsaPublicOperationLimitsError catch (error) {
        expect(
          error.kind,
          RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        );
        expect('$error'.contains('0'), isFalse);
      }

      final limits = RsaPublicOperationLimits(512);
      expect(limits.maximumModulusBytes, 512);
    });

    test('applies textbook rsa public operation', () {
      // Textbook RSA: n = 61 * 53 = 3233, e = 17, and
      // 2790^17 mod n = 1452.
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final recovered = recoverEncodedMessage(
        key,
        Uint8List.fromList([0x0a, 0xe6]),
        RsaPublicOperationLimits(2),
      );
      expect(recovered, [0x05, 0xac]);
    });

    test('preserves exact modulus width for zero one and leading zero results',
        () {
      final modulus = _unhex(
        'd5bbb96d30086ec484eba3d7f9caeb07a55e650837da1e731b1b4d8f6f4e9a13',
        32,
      );
      final encoded = _spki(modulus, BigInt.from(65537));
      final key = _validatedKey(encoded, [BigInt.from(65537)]);
      final limits = RsaPublicOperationLimits(32);

      final zero = recoverEncodedMessage(key, Uint8List(32), limits);
      expect(zero, Uint8List(32));

      final oneSignature = Uint8List(32);
      oneSignature[31] = 1;
      final one = recoverEncodedMessage(key, oneSignature, limits);
      expect(one, oneSignature);

      final signature = _unhex(
        '0000000000000000000000000000000000000000000000000000000000000029',
        32,
      );
      final recovered = recoverEncodedMessage(key, signature, limits);
      expect(
        recovered,
        _unhex(
          '0000f6f6bde5ced079f64828818daf047a34c94b04ac8204e6005d3f55ed1a35',
          32,
        ),
      );
    });

    test('matches independent vectors for sparse and dense public exponents',
        () {
      final modulus = _unhex(
        'd5bbb96d30086ec484eba3d7f9caeb07a55e650837da1e731b1b4d8f6f4e9a13',
        32,
      );
      final signature = _unhex(
        '23456789abcdef00112233445566778899aabbccddeeff00123456789abcdef0',
        32,
      );
      for (final (publicExponent, expected) in [
        (
          BigInt.from(3),
          '2ba356cb0ee64bd5fdcd324a62d3d00b60547ec2aaa744f5149862a80e7a7f4c',
        ),
        (
          BigInt.from(17),
          'c1a9959d58b7d2c00657b858076128526d3632d3d674f5c8cced7810a39f2665',
        ),
        (
          BigInt.from(65537),
          '3fc7f1c646def9bd1a2089f2f68e2c21ac734cae56814fa5ffa5ed0defbd0ed1',
        ),
      ]) {
        final encoded = _spki(modulus, publicExponent);
        final key = _validatedKey(encoded, [publicExponent]);
        final recovered = recoverEncodedMessage(
          key,
          signature,
          RsaPublicOperationLimits(32),
        );
        expect(recovered, _unhex(expected, 32));
      }
    });

    test('matches independent 2048 bit vector', () {
      // Python's exact built-in `pow(signature, 65537, modulus)`
      // produced this fixed cross-implementation vector.
      final modulus = _unhex(
        'a972bb044d96df2871ba034c95de2770b9024b94dd266fb8014a93dc256eb700'
        '4992db246db6ff4891da236cb5fe4790d9226bb4fd468fd8216ab3fc458ed720'
        '69b2fb448dd61f68b1fa438cd51e67b0f9428bd41d66aff8418ad31c65aef740'
        '89d21b64adf63f88d11a63acf53e87d01962abf43d86cf1861aaf33c85ce176'
        '0a9f23b84cd165fa8f13a83cc155ea7f03982cb145da6ef3881ca135ca5ee378'
        '0c9125ba4ed367fc8115aa3ec357ec71059a2eb347dc60f58a1ea337cc50e57a'
        '0e9327bc40d569fe8317ac30c559ee73079c20b549de62f78c10a539ce52e77c'
        '009529be42d76bf08519ae32c75be075099e22b74bd064f98e12a73bc054e97e1',
        256,
      );
      final signature = _unhex(
        '0724415e7b98b5d2ef0c294663809dbad7f4112e4b6885a2bfdcf91633506d8a'
        'a7c4e1fe1b3855728facc9e603203d5a7794b1ceeb0825425f7c99b6d3f00d2a'
        '4764819ebbd8f5122f4c6986a3c0ddfa1734516e8ba8c5e2ff1c39567390adca'
        'e704213e5b7895b2cfec092643607d9ab7d4f10e2b4865829fbcd9f613304d6a'
        '87a4c1defb1835526f8ca9c6e3001d3a577491aecbe805223f5c7996b3d0ed0a'
        '2744617e9bb8d5f20f2c496683a0bddaf714314e6b88a5c2dffc193653708daa'
        'c7e4011e3b587592afcce90623405d7a97b4d1ee0b2845627f9cb9d6f3102d4'
        'a6784a1bedbf815324f6c89a6c3e0fd1a3754718eabc8e5021f3c597693b0cdea',
        256,
      );
      final expected = _unhex(
        '846f8e85cbec947a8684ed523b10877c9b1efd1d61c96eee79276afdde6de657'
        '3b22e7003a2126ba5086171c11b24290bf18e321f3b03c04be161ee4d543fd0c'
        '8ae5610890ef9b1c77af58f4ea478e089ae7e3a8a5cd49c1f5cf2b90e9e9853'
        '4875a02aac5c443a4aae63c63d413ee9c44fed6b9005ded056abe60c4f88c413'
        'a70d34e21802310be06d1141b3c973f565239790ecf7e8d816d291b2dcce0a43'
        'ea4373f7c5cde5abc29725f6a428b87acf9a42fa7ce9df1240c733ed0cf5502e'
        '09de03e0ead764fad5a2d87c8ccc4e4b70c60c19b01ce9443eecf19c8c95b59'
        '1c55a24d1844f1b64b5f4f66de48007a186cbfc85739bc5809bf2c361bc5e9ff6d',
        256,
      );
      final encoded = _spki(modulus, BigInt.from(65537));
      final key = _validatedKey(encoded, [BigInt.from(65537)]);
      final recovered = recoverEncodedMessage(
        key,
        signature,
        RsaPublicOperationLimits(256),
      );
      expect(recovered, expected);
    });

    test('rejects modulus above operational limit before signature checks', () {
      final modulus = _unhex(
        'd5bbb96d30086ec484eba3d7f9caeb07a55e650837da1e731b1b4d8f6f4e9a13',
        32,
      );
      final encoded = _spki(modulus, BigInt.from(65537));
      final key = _validatedKey(encoded, [BigInt.from(65537)]);
      try {
        recoverEncodedMessage(
          key,
          Uint8List(0),
          RsaPublicOperationLimits(31),
        );
        fail('expected an error');
      } on RsaPublicOperationError catch (error) {
        expect(
          error.kind,
          RsaPublicOperationErrorKind.modulusTooLong,
        );
      }
    });

    test('rejects short and long signatures without retaining lengths or bytes',
        () {
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final limits = RsaPublicOperationLimits(2);

      for (final signature in [
        Uint8List.fromList([0xa1]),
        Uint8List.fromList([0, 0x0a, 0xe6]),
      ]) {
        try {
          recoverEncodedMessage(key, signature, limits);
          fail('expected an error');
        } on RsaPublicOperationError catch (error) {
          expect(
            error.kind,
            RsaPublicOperationErrorKind.signatureLengthMismatch,
          );
          final rendered = '$error';
          expect(rendered.contains('3233'), isFalse);
          expect(rendered.contains('2790'), isFalse);
        }
      }
    });

    test('rejects signature representatives equal to or greater than modulus',
        () {
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final limits = RsaPublicOperationLimits(2);

      for (final signature in [
        [0x0c, 0xa1],
        [0x0c, 0xa2],
        [0xff, 0xff],
      ]) {
        try {
          recoverEncodedMessage(
            key,
            Uint8List.fromList(signature),
            limits,
          );
          fail('expected an error');
        } on RsaPublicOperationError catch (error) {
          expect(
            error.kind,
            RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange,
          );
        }
      }
    });

    test('source denies private rsa operation', () {
      // The reference pins `#![deny(unsafe_code)]` plus the
      // absence of private-RSA entry points; the Dart port
      // pins the documented prohibition plus the same absence.
      final source =
          File('lib/src/rsa_public_operation.dart').readAsStringSync();
      expect(
        source.contains('must never be used for private RSA'),
        isTrue,
      );
      for (final forbidden in [
        'privateExponent',
        'decrypt(',
        'RSAPrivate',
        ' sign(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'found forbidden API: $forbidden',
        );
      }
    });
  });
}
