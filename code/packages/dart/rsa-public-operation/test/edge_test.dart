/// Edge tests for `coding_adventures_rsa_public_operation`:
/// exact renderings, equality, negative limits, and boundary
/// arithmetic.
library;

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
  return _sequence([
    algorithm,
    _tlv(0x03, [0, ...key])
  ]);
}

void main() {
  group('edges', () {
    test('renderings carry the exact display text', () {
      expect(
        '${RsaPublicOperationLimits(512)}',
        'RsaPublicOperationLimits { maximum_modulus_bytes: 512 }',
      );
      expect(
        '${const RsaPublicOperationLimitsError(RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes)}',
        'RSA public-operation limits error ZeroMaximumModulusBytes',
      );
      final cases = {
        RsaPublicOperationErrorKind.modulusTooLong: 'ModulusTooLong',
        RsaPublicOperationErrorKind.signatureLengthMismatch:
            'SignatureLengthMismatch',
        RsaPublicOperationErrorKind.signatureRepresentativeOutOfRange:
            'SignatureRepresentativeOutOfRange',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPublicOperationError(kind)}',
          'RSA public-operation error $debug',
        );
      });
    });

    test('limits and errors compare by value', () {
      expect(
        RsaPublicOperationLimits(512),
        RsaPublicOperationLimits(512),
      );
      expect(
        RsaPublicOperationLimits(512).hashCode,
        RsaPublicOperationLimits(512).hashCode,
      );
      expect(
        RsaPublicOperationLimits(512) == RsaPublicOperationLimits(511),
        isFalse,
      );
      expect(RsaPublicOperationLimits(512) == 'not limits', isFalse);

      const limitsError = RsaPublicOperationLimitsError(
        RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
      );
      expect(limitsError, limitsError);
      expect(
        limitsError ==
            const RsaPublicOperationLimitsError(
              RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
            ),
        isTrue,
      );
      expect(
        limitsError.hashCode,
        const RsaPublicOperationLimitsError(
          RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
        ).hashCode,
      );
      expect(limitsError == 'not an error', isFalse);

      const error = RsaPublicOperationError(
        RsaPublicOperationErrorKind.modulusTooLong,
      );
      expect(
        error,
        const RsaPublicOperationError(
          RsaPublicOperationErrorKind.modulusTooLong,
        ),
      );
      expect(
        error.hashCode,
        const RsaPublicOperationError(
          RsaPublicOperationErrorKind.modulusTooLong,
        ).hashCode,
      );
      expect(
        error ==
            const RsaPublicOperationError(
              RsaPublicOperationErrorKind.signatureLengthMismatch,
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('negative ceilings join the zero channel', () {
      for (final bad in [-1, -(1 << 40)]) {
        try {
          RsaPublicOperationLimits(bad);
          fail('expected an error');
        } on RsaPublicOperationLimitsError catch (error) {
          expect(
            error.kind,
            RsaPublicOperationLimitsErrorKind.zeroMaximumModulusBytes,
          );
        }
      }
      expect(RsaPublicOperationLimits(1).maximumModulusBytes, 1);
    });

    test('exact ceiling admits the modulus', () {
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final recovered = recoverEncodedMessage(
        key,
        Uint8List.fromList([0x0a, 0xe6]),
        RsaPublicOperationLimits(2),
      );
      expect(recovered, [0x05, 0xac]);
      try {
        recoverEncodedMessage(
          key,
          Uint8List.fromList([0x0a, 0xe6]),
          RsaPublicOperationLimits(1),
        );
        fail('expected an error');
      } on RsaPublicOperationError catch (error) {
        expect(
          error.kind,
          RsaPublicOperationErrorKind.modulusTooLong,
        );
      }
    });

    test('unit and zero signatures reduce correctly', () {
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final limits = RsaPublicOperationLimits(2);
      // 1^17 mod n = 1.
      expect(
        recoverEncodedMessage(key, Uint8List.fromList([0, 1]), limits),
        [0, 1],
      );
      // 0^17 mod n = 0.
      expect(
        recoverEncodedMessage(key, Uint8List.fromList([0, 0]), limits),
        [0, 0],
      );
      // (n-1)^17 mod n with odd exponent stays n-1.
      expect(
        recoverEncodedMessage(key, Uint8List.fromList([0x0c, 0xa0]), limits),
        [0x0c, 0xa0],
      );
    });

    test('leading zero results keep modulus width', () {
      // 2^17 mod 3233 = 131072 mod 3233 = 1752 = 0x06d8.
      final encoded = _spki([0x0c, 0xa1], BigInt.from(17));
      final key = _validatedKey(encoded, [BigInt.from(17)]);
      final recovered = recoverEncodedMessage(
        key,
        Uint8List.fromList([0, 2]),
        RsaPublicOperationLimits(2),
      );
      expect(recovered, [0x06, 0xd8]);
    });
  });
}
