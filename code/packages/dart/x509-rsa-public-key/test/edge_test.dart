/// Edge tests for `coding_adventures_x509_rsa_public_key`:
/// exact renderings, equality, policy pinning, unrepresentable
/// exponents, and offsets.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

final BigInt _u64max = BigInt.parse('18446744073709551615');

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

Uint8List _modulus(int bits) {
  final magnitude = List.filled((bits + 7) ~/ 8, 0);
  magnitude[0] = 1 << ((bits - 1) % 8);
  magnitude[magnitude.length - 1] |= 1;
  return Uint8List.fromList(magnitude);
}

Uint8List _algorithm([Uint8List? parameters]) {
  final oid = Uint8List.fromList(
    [0x06, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01],
  );
  return _sequence([if (parameters != null) oid, parameters ?? oid]);
}

Uint8List _spkiWith(List<int> key, int unusedBits) => _sequence([
      _algorithm(Uint8List.fromList([0x05, 0x00])),
      Uint8List.fromList([0x03, key.length + 1, unusedBits, ...key]),
    ]);

ValidatedRsaPublicKey validateWith(
  List<int> encoded,
  RsaPublicKeyPolicy policy, [
  Asn1Limits? innerLimits,
]) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  return validateRsaPublicKey(spki, policy, innerLimits ?? Asn1Limits());
}

void main() {
  group('edges', () {
    test('policy definition renderings carry kind exactly', () {
      final cases = {
        RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits:
            'ZeroMinimumModulusBits',
        RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange:
            'InvertedModulusBitRange',
        RsaPublicKeyPolicyDefinitionErrorKind.emptyAllowedPublicExponents:
            'EmptyAllowedPublicExponents',
        RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent:
            'InvalidAllowedPublicExponent',
        RsaPublicKeyPolicyDefinitionErrorKind.duplicateAllowedPublicExponent:
            'DuplicateAllowedPublicExponent',
      };
      cases.forEach((kind, debug) {
        expect(
          '${RsaPublicKeyPolicyDefinitionError(kind)}',
          'RSA public-key policy definition error $debug',
        );
      });
    });

    test('policy definition errors compare by kind', () {
      const error = RsaPublicKeyPolicyDefinitionError(
        RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits,
      );
      expect(
        error,
        const RsaPublicKeyPolicyDefinitionError(
          RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits,
        ),
      );
      expect(
        error.hashCode,
        const RsaPublicKeyPolicyDefinitionError(
          RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits,
        ).hashCode,
      );
      expect(
        error ==
            const RsaPublicKeyPolicyDefinitionError(
              RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange,
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('policies pin allowlists and compare by value', () {
      final exponents = [BigInt.from(3), BigInt.from(65537)];
      final policy = RsaPublicKeyPolicy(2048, 4096, exponents);
      // Later caller mutation cannot change the policy.
      exponents.add(BigInt.from(17));
      expect(policy.allowedPublicExponents, [
        BigInt.from(3),
        BigInt.from(65537),
      ]);
      expect(
        () => policy.allowedPublicExponents.add(BigInt.one),
        throwsUnsupportedError,
      );
      expect(
        '$policy',
        'RsaPublicKeyPolicy { minimum_modulus_bits: 2048, '
            'maximum_modulus_bits: 4096, allowed_public_exponents: [3, 65537] }',
      );
      expect(
        policy,
        RsaPublicKeyPolicy(2048, 4096, [BigInt.from(3), BigInt.from(65537)]),
      );
      expect(
        policy.hashCode,
        RsaPublicKeyPolicy(
          2048,
          4096,
          [BigInt.from(3), BigInt.from(65537)],
        ).hashCode,
      );
      expect(
        policy == RsaPublicKeyPolicy(2049, 4096, [BigInt.from(3)]),
        isFalse,
      );
      expect(
        policy == RsaPublicKeyPolicy(2048, 4097, [BigInt.from(3)]),
        isFalse,
      );
      expect(
        policy ==
            RsaPublicKeyPolicy(
              2048,
              4096,
              [BigInt.from(3), BigInt.from(17)],
            ),
        isFalse,
      );
      expect(
        policy == RsaPublicKeyPolicy(2048, 4096, [BigInt.from(3)]),
        isFalse,
      );
      expect(policy == 'not a policy', isFalse);
    });

    test('exponents outside u64 join the invalid channel', () {
      for (final bad in [
        BigInt.parse('-3'),
        BigInt.parse('-1'),
        _u64max + BigInt.one,
        BigInt.parse('340282366920938463463374607431768211456'),
      ]) {
        try {
          RsaPublicKeyPolicy(2048, 4096, [bad]);
          fail('expected invalid exponent');
        } on RsaPublicKeyPolicyDefinitionError catch (error) {
          expect(
            error.kind,
            RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent,
          );
        }
      }
      // The u64 maximum itself (odd) is a valid entry.
      final policy = RsaPublicKeyPolicy(2048, 4096, [_u64max]);
      expect(policy.allowedPublicExponents, [_u64max]);
    });

    test('key error renderings carry kind and offset exactly', () {
      final cases = {
        const RsaPublicKeyError(WrongAlgorithm(), 0):
            'RSA public-key error WrongAlgorithm at payload byte 0',
        const RsaPublicKeyError(MissingAlgorithmParameters(), 0):
            'RSA public-key error MissingAlgorithmParameters at payload byte 0',
        RsaPublicKeyError(
          InvalidAlgorithmParameters(Asn1ErrorKind.unexpectedTag),
          0,
        ): 'RSA public-key error InvalidAlgorithmParameters(UnexpectedTag)'
            ' at payload byte 0',
        const RsaPublicKeyError(EmptySubjectPublicKey(), 0):
            'RSA public-key error EmptySubjectPublicKey at payload byte 0',
        const RsaPublicKeyError(NonByteAlignedSubjectPublicKey(), 0):
            'RSA public-key error NonByteAlignedSubjectPublicKey'
                ' at payload byte 0',
        RsaPublicKeyError(
          RsaStructure(Asn1ErrorKind.unexpectedTag),
          0,
        ): 'RSA public-key error Structure(UnexpectedTag) at payload byte 0',
        RsaPublicKeyError(
          RsaStructure(
            Asn1ErrorKind.framing,
            DerErrorKind.truncatedValue,
          ),
          8,
        ): 'RSA public-key error Structure(Framing(TruncatedValue))'
            ' at payload byte 8',
        const RsaPublicKeyError(MissingModulus(), 2):
            'RSA public-key error MissingModulus at payload byte 2',
        RsaPublicKeyError(
          InvalidModulus(Asn1ErrorKind.unexpectedTag),
          2,
        ): 'RSA public-key error InvalidModulus(UnexpectedTag)'
            ' at payload byte 2',
        const RsaPublicKeyError(NonPositiveModulus(), 4):
            'RSA public-key error NonPositiveModulus at payload byte 4',
        const RsaPublicKeyError(EvenModulus(), 10):
            'RSA public-key error EvenModulus at payload byte 10',
        const RsaPublicKeyError(ModulusBitLengthOverflow(), 2):
            'RSA public-key error ModulusBitLengthOverflow at payload byte 2',
        const RsaPublicKeyError(ModulusBitLengthOutOfRange(), 2):
            'RSA public-key error ModulusBitLengthOutOfRange'
                ' at payload byte 2',
        const RsaPublicKeyError(MissingPublicExponent(), 5):
            'RSA public-key error MissingPublicExponent at payload byte 5',
        RsaPublicKeyError(
          InvalidPublicExponent(Asn1ErrorKind.negativeInteger),
          5,
        ): 'RSA public-key error InvalidPublicExponent(NegativeInteger)'
            ' at payload byte 5',
        const RsaPublicKeyError(PublicExponentTooSmall(), 5):
            'RSA public-key error PublicExponentTooSmall at payload byte 5',
        const RsaPublicKeyError(EvenPublicExponent(), 5):
            'RSA public-key error EvenPublicExponent at payload byte 5',
        const RsaPublicKeyError(PublicExponentNotLessThanModulus(), 5):
            'RSA public-key error PublicExponentNotLessThanModulus'
                ' at payload byte 5',
        const RsaPublicKeyError(PublicExponentNotAllowed(), 5):
            'RSA public-key error PublicExponentNotAllowed at payload byte 5',
        const RsaPublicKeyError(RsaTrailingElement(), 12):
            'RSA public-key error TrailingElement at payload byte 12',
      };
      cases.forEach((error, message) => expect('$error', message));
    });

    test('key kinds compare by category and payload', () {
      final members = [
        const WrongAlgorithm(),
        const MissingAlgorithmParameters(),
        InvalidAlgorithmParameters(Asn1ErrorKind.unexpectedTag),
        const EmptySubjectPublicKey(),
        const NonByteAlignedSubjectPublicKey(),
        RsaStructure(Asn1ErrorKind.unexpectedTag),
        const MissingModulus(),
        InvalidModulus(Asn1ErrorKind.unexpectedTag),
        const NonPositiveModulus(),
        const EvenModulus(),
        const ModulusBitLengthOverflow(),
        const ModulusBitLengthOutOfRange(),
        const MissingPublicExponent(),
        InvalidPublicExponent(Asn1ErrorKind.negativeInteger),
        const PublicExponentTooSmall(),
        const EvenPublicExponent(),
        const PublicExponentNotLessThanModulus(),
        const PublicExponentNotAllowed(),
        const RsaTrailingElement(),
      ];
      expect(members.length, 19);
      for (var i = 0; i < members.length; i++) {
        expect(members[i], members[i]);
        expect(members[i].hashCode, members[i].hashCode);
        for (var j = 0; j < members.length; j++) {
          if (i != j) {
            expect(members[i] == members[j], isFalse);
          }
        }
      }
      expect(const WrongAlgorithm() == 'not a kind', isFalse);
      // Payload sensitivity.
      expect(
        InvalidAlgorithmParameters(Asn1ErrorKind.unexpectedTag) ==
            InvalidAlgorithmParameters(Asn1ErrorKind.nonEmptyNull),
        isFalse,
      );
      expect(
        RsaStructure(Asn1ErrorKind.unexpectedTag) ==
            RsaStructure(
              Asn1ErrorKind.framing,
              DerErrorKind.truncatedValue,
            ),
        isFalse,
      );
      expect(
        RsaStructure(Asn1ErrorKind.unexpectedTag) ==
            RsaStructure(Asn1ErrorKind.bitLengthOverflow),
        isFalse,
      );
      expect(
        InvalidModulus(Asn1ErrorKind.unexpectedTag) ==
            InvalidModulus(Asn1ErrorKind.unexpectedTag),
        isTrue,
      );
      expect(
        InvalidPublicExponent(Asn1ErrorKind.negativeInteger) ==
            InvalidPublicExponent(Asn1ErrorKind.integerOverflow),
        isFalse,
      );

      const error = RsaPublicKeyError(WrongAlgorithm(), 0);
      expect(error, const RsaPublicKeyError(WrongAlgorithm(), 0));
      expect(
        error.hashCode,
        const RsaPublicKeyError(WrongAlgorithm(), 0).hashCode,
      );
      expect(
        error == const RsaPublicKeyError(WrongAlgorithm(), 1),
        isFalse,
      );
      expect(
        error == const RsaPublicKeyError(MissingAlgorithmParameters(), 0),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('validated values compare modulus and exponent', () {
      ValidatedRsaPublicKey parse(int bits, BigInt exponent) {
        final key = _sequence([
          _positiveInteger(_modulus(bits)),
          _exponent(exponent),
        ]);
        final encoded = _spkiWith(key, 0);
        final allowed = <BigInt>{BigInt.from(3), exponent}.toList();
        return validateWith(
          encoded,
          RsaPublicKeyPolicy(1, 8192, allowed),
          Asn1Limits(),
        );
      }

      final a = parse(24, BigInt.from(3));
      final b = parse(24, BigInt.from(3));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not a key', isFalse);
      // Different modulus, same exponent.
      expect(a == parse(16, BigInt.from(3)), isFalse);
      // Same modulus, different exponent.
      expect(a == parse(24, BigInt.from(65537)), isFalse);
      // Same length, differing byte.
      ValidatedRsaPublicKey parseBytes(List<int> magnitude) {
        final key = _sequence([
          _positiveInteger(magnitude),
          _exponent(BigInt.from(3)),
        ]);
        final encoded = _spkiWith(key, 0);
        return validateWith(
          encoded,
          RsaPublicKeyPolicy(1, 8192, [BigInt.from(3)]),
          Asn1Limits(),
        );
      }

      expect(
        parseBytes([0x80, 0x01]) == parseBytes([0x80, 0x03]),
        isFalse,
      );
    });

    test('even modulus offset points at the final byte', () {
      final modulusInteger = _positiveInteger([0x01, 0x00]);
      final key = _sequence([modulusInteger, _exponent(BigInt.from(3))]);
      final encoded = _spkiWith(key, 0);
      try {
        validateWith(
          encoded,
          RsaPublicKeyPolicy(1, 8192, [BigInt.from(3)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const EvenModulus());
        // Modulus element starts at 2; encoded length 4; last byte at 5.
        expect(error.offset, 5);
      }
    });

    test('redundant leading zero fails integer minimality', () {
      // INTEGER 00 00: non-minimal, rejected by the decoder.
      final key = _sequence([
        Uint8List.fromList([0x02, 2, 0x00, 0x00]),
        _exponent(BigInt.from(3)),
      ]);
      final encoded = _spkiWith(key, 0);
      try {
        validateWith(
          encoded,
          RsaPublicKeyPolicy(1, 8192, [BigInt.from(3)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(
          error.kind,
          InvalidModulus(Asn1ErrorKind.nonMinimalInteger),
        );
      }
    });

    test('exponent order is small even sized then allowed', () {
      RsaPublicKeyErrorKind attempt(
        Uint8List modulusInteger,
        Uint8List exponentInteger,
      ) {
        final key = _sequence([modulusInteger, exponentInteger]);
        final encoded = _spkiWith(key, 0);
        try {
          validateWith(
            encoded,
            RsaPublicKeyPolicy(1, 8192, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          return error.kind;
        }
      }

      final modulus16 = _positiveInteger(_modulus(16));
      // Unlisted 2 is small (beats evenness and allowlisting).
      expect(
        attempt(modulus16, _exponent(BigInt.from(2))),
        const PublicExponentTooSmall(),
      );
      // Unlisted 4 is even (beats allowlisting).
      expect(
        attempt(modulus16, _exponent(BigInt.from(4))),
        const EvenPublicExponent(),
      );
      // Oversized unlisted fails sizing before allowlisting.
      expect(
        attempt(
          _positiveInteger([5]),
          _exponent(BigInt.from(65537)),
        ),
        const PublicExponentNotLessThanModulus(),
      );
      // Well-sized unlisted fails allowlisting last.
      expect(
        attempt(modulus16, _exponent(BigInt.from(17))),
        const PublicExponentNotAllowed(),
      );
    });
  });
}
