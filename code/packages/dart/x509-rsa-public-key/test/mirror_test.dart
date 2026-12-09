/// Mirror tests for `coding_adventures_x509_rsa_public_key`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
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
const List<int> _sha256RsaOidDer = [
  0x2a,
  0x86,
  0x48,
  0x86,
  0xf7,
  0x0d,
  0x01,
  0x01,
  0x0b,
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

Uint8List _integerSigned(List<int> contents) => _tlv(0x02, contents);

Uint8List _positiveInteger(List<int> magnitude) {
  final contents = <int>[];
  if (magnitude.isNotEmpty && magnitude.first & 0x80 != 0) {
    contents.add(0);
  }
  contents.addAll(magnitude);
  return _integerSigned(contents);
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
  assert(bits > 1);
  final magnitude = List.filled((bits + 7) ~/ 8, 0);
  magnitude[0] = 1 << ((bits - 1) % 8);
  magnitude[magnitude.length - 1] |= 1;
  return Uint8List.fromList(magnitude);
}

Uint8List _rsaKey(Uint8List modulusInteger, Uint8List exponentInteger) =>
    _sequence([modulusInteger, exponentInteger]);

Uint8List _algorithm(List<int> oidContents, [Uint8List? parameters]) {
  final fields = [_tlv(0x06, oidContents)];
  if (parameters != null) {
    fields.add(parameters);
  }
  return _sequence(fields);
}

Uint8List _spkiWith(
  List<int> oidContents,
  Uint8List? parameters,
  List<int> key,
  int unusedBits,
) =>
    _sequence([
      _algorithm(oidContents, parameters),
      _tlv(0x03, [unusedBits, ...key]),
    ]);

Uint8List _validSpki(int bits, BigInt publicExponent) {
  final key = _rsaKey(
    _positiveInteger(_modulus(bits)),
    _exponent(publicExponent),
  );
  return _spkiWith(
    _rsaOidDer,
    Uint8List.fromList([0x05, 0x00]),
    key,
    0,
  );
}

ValidatedRsaPublicKey validateWith(
  List<int> encoded,
  RsaPublicKeyPolicy policy,
  Asn1Limits innerLimits,
) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  return validateRsaPublicKey(spki, policy, innerLimits);
}

RsaPublicKeyPolicy policy(
  int minimum,
  int maximum,
  List<BigInt> exponents,
) =>
    RsaPublicKeyPolicy(minimum, maximum, exponents);

void main() {
  group('mirrors', () {
    test('validates exact rsa spki and borrows normalized key', () {
      expect(rsaEncryptionOid, [1, 2, 840, 113549, 1, 1, 1]);
      final encoded = _validSpki(2048, BigInt.from(65537));
      final validated = validateWith(
        encoded,
        policy(2048, 4096, [BigInt.from(3), BigInt.from(65537)]),
        Asn1Limits(),
      );

      expect(validated.modulusBits, 2048);
      expect(validated.modulus.length, 256);
      expect(validated.modulus[0], 0x80);
      expect(validated.modulus.last, 1);
      expect(validated.publicExponent, BigInt.from(65537));
    });

    test('accepts inclusive modulus boundaries and multiple allowed exponents',
        () {
      final acceptedPolicy = policy(
        2048,
        4096,
        [BigInt.from(3), BigInt.from(65537)],
      );
      expect(acceptedPolicy.minimumModulusBits, 2048);
      expect(acceptedPolicy.maximumModulusBits, 4096);
      expect(
        acceptedPolicy.allowedPublicExponents,
        [BigInt.from(3), BigInt.from(65537)],
      );

      for (final (bits, publicExponent) in [
        (2048, BigInt.from(3)),
        (4096, BigInt.from(65537)),
      ]) {
        final encoded = _validSpki(bits, publicExponent);
        final validated = validateWith(
          encoded,
          acceptedPolicy,
          Asn1Limits(),
        );
        expect(validated.modulusBits, bits);
        expect(validated.publicExponent, publicExponent);
      }
    });

    test('rejects invalid policy definitions without retaining values', () {
      final cases = [
        (
          () => RsaPublicKeyPolicy(0, 2048, [BigInt.from(65537)]),
          RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits,
        ),
        (
          () => RsaPublicKeyPolicy(4096, 2048, [BigInt.from(65537)]),
          RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange,
        ),
        (
          () => RsaPublicKeyPolicy(2048, 4096, []),
          RsaPublicKeyPolicyDefinitionErrorKind.emptyAllowedPublicExponents,
        ),
        (
          () => RsaPublicKeyPolicy(2048, 4096, [BigInt.one]),
          RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent,
        ),
        (
          () => RsaPublicKeyPolicy(2048, 4096, [BigInt.from(4)]),
          RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent,
        ),
        (
          () => RsaPublicKeyPolicy(
                2048,
                4096,
                [BigInt.from(65537), BigInt.from(65537)],
              ),
          RsaPublicKeyPolicyDefinitionErrorKind.duplicateAllowedPublicExponent,
        ),
      ];
      for (final (make, kind) in cases) {
        try {
          make();
          fail('expected a policy definition error');
        } on RsaPublicKeyPolicyDefinitionError catch (error) {
          expect(error.kind, kind);
          final rendered = '$error';
          expect(rendered.contains('65537'), isFalse);
          expect(rendered.contains('4096'), isFalse);
        }
      }
    });

    test('requires exact rsa algorithm and present null parameters', () {
      final key = _rsaKey(
        _positiveInteger(_modulus(2048)),
        _exponent(BigInt.from(65537)),
      );
      final wrongOid = _spkiWith(
        _sha256RsaOidDer,
        Uint8List.fromList([0x05, 0x00]),
        key,
        0,
      );
      try {
        validateWith(
          wrongOid,
          policy(2048, 4096, [BigInt.from(65537)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const WrongAlgorithm());
      }

      final absent = _spkiWith(_rsaOidDer, null, key, 0);
      try {
        validateWith(
          absent,
          policy(2048, 4096, [BigInt.from(65537)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const MissingAlgorithmParameters());
      }

      for (final parameters in [
        [0x04, 0],
        [0x05, 1, 0],
      ]) {
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList(parameters),
          key,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(2048, 4096, [BigInt.from(65537)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(
            error.kind,
            isA<InvalidAlgorithmParameters>(),
          );
        }
      }
    });

    test('rejects empty non aligned and non sequence key payloads', () {
      final empty = _spkiWith(
        _rsaOidDer,
        Uint8List.fromList([0x05, 0x00]),
        [],
        0,
      );
      try {
        validateWith(empty, policy(8, 4096, [BigInt.from(3)]), Asn1Limits());
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const EmptySubjectPublicKey());
      }

      final nonAligned = _spkiWith(
        _rsaOidDer,
        Uint8List.fromList([0x05, 0x00]),
        [0],
        1,
      );
      try {
        validateWith(
          nonAligned,
          policy(8, 4096, [BigInt.from(3)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const NonByteAlignedSubjectPublicKey());
      }

      for (final payload in [
        [0x31, 0],
        [0x30, 0, 0x05, 0],
      ]) {
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(8, 4096, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(error.kind, isA<RsaStructure>());
        }
      }
    });

    test('rejects missing malformed and trailing fields', () {
      for (final (payload, kind) in [
        (
          _sequence([]),
          const MissingModulus(),
        ),
        (
          _sequence([_positiveInteger(_modulus(16))]),
          const MissingPublicExponent(),
        ),
        (
          _sequence([
            _positiveInteger(_modulus(16)),
            _exponent(BigInt.from(3)),
            Uint8List.fromList([0x05, 0]),
          ]),
          const RsaTrailingElement(),
        ),
      ]) {
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(8, 4096, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(error.kind, kind);
        }
      }

      for (final payload in [
        _sequence([
          Uint8List.fromList([0x02, 2, 1])
        ]),
        _sequence([
          _positiveInteger(_modulus(16)),
          Uint8List.fromList([0x02, 2, 1]),
        ]),
        _sequence([
          _positiveInteger(_modulus(16)),
          _exponent(BigInt.from(3)),
          Uint8List.fromList([0x02, 2, 1]),
        ]),
      ]) {
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(8, 4096, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(
            error.kind,
            isA<RsaStructure>().having(
              (k) => k.kind,
              'kind',
              Asn1ErrorKind.framing,
            ),
          );
        }
      }

      for (final (payload, kind) in [
        (
          _sequence([
            Uint8List.fromList([0x05, 0]),
            _exponent(BigInt.from(3)),
          ]),
          InvalidModulus(Asn1ErrorKind.unexpectedTag),
        ),
        (
          _sequence([
            _positiveInteger(_modulus(16)),
            Uint8List.fromList([0x05, 0]),
          ]),
          InvalidPublicExponent(Asn1ErrorKind.unexpectedTag),
        ),
      ]) {
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(8, 4096, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(error.kind, kind);
        }
      }
    });

    test('rejects non positive even and out of range moduli', () {
      final cases = [
        (
          _integerSigned([0]),
          const NonPositiveModulus(),
        ),
        (
          _integerSigned([0x80]),
          const NonPositiveModulus(),
        ),
        (
          _positiveInteger([0x01, 0x00]),
          const EvenModulus(),
        ),
        (
          _positiveInteger(_modulus(2047)),
          const ModulusBitLengthOutOfRange(),
        ),
        (
          _positiveInteger(_modulus(4097)),
          const ModulusBitLengthOutOfRange(),
        ),
      ];
      for (final (modulusInteger, kind) in cases) {
        final payload = _rsaKey(modulusInteger, _exponent(BigInt.from(3)));
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(2048, 4096, [BigInt.from(3)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(error.kind, kind);
        }
      }
    });

    test('rejects invalid unlisted and modulus sized exponents', () {
      final hugeExponent = _positiveInteger([1, 0, 0, 0, 0, 0, 0, 0, 0]);
      final cases = [
        (
          _integerSigned([0xff]),
          InvalidPublicExponent(Asn1ErrorKind.negativeInteger),
        ),
        (
          _exponent(BigInt.zero),
          const PublicExponentTooSmall(),
        ),
        (
          _exponent(BigInt.from(2)),
          const PublicExponentTooSmall(),
        ),
        (
          _exponent(BigInt.from(4)),
          const EvenPublicExponent(),
        ),
        (
          hugeExponent,
          InvalidPublicExponent(Asn1ErrorKind.integerOverflow),
        ),
        (
          _exponent(BigInt.from(17)),
          const PublicExponentNotAllowed(),
        ),
      ];
      for (final (exponentInteger, kind) in cases) {
        final payload = _rsaKey(
          _positiveInteger(_modulus(2048)),
          exponentInteger,
        );
        final encoded = _spkiWith(
          _rsaOidDer,
          Uint8List.fromList([0x05, 0x00]),
          payload,
          0,
        );
        try {
          validateWith(
            encoded,
            policy(2048, 4096, [BigInt.from(3), BigInt.from(65537)]),
            Asn1Limits(),
          );
          fail('expected an error');
        } on RsaPublicKeyError catch (error) {
          expect(error.kind, kind);
        }
      }

      final smallModulus = _rsaKey(
        _positiveInteger([5]),
        _exponent(BigInt.from(5)),
      );
      final encoded = _spkiWith(
        _rsaOidDer,
        Uint8List.fromList([0x05, 0x00]),
        smallModulus,
        0,
      );
      try {
        validateWith(
          encoded,
          policy(1, 8, [BigInt.from(5)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const PublicExponentNotLessThanModulus());
      }
    });

    test('enforces nested depth element tag and value limits', () {
      final encoded = _validSpki(2048, BigInt.from(65537));
      final depth = Asn1Limits(maxDepth: 1);
      try {
        validateWith(
          encoded,
          policy(2048, 4096, [BigInt.from(65537)]),
          depth,
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(
          error.kind,
          RsaStructure(Asn1ErrorKind.depthLimitExceeded),
        );
      }

      final elements = Asn1Limits(maxTotalElements: 1);
      try {
        validateWith(
          encoded,
          policy(2048, 4096, [BigInt.from(65537)]),
          elements,
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(
          error.kind,
          RsaStructure(Asn1ErrorKind.elementLimitExceeded),
        );
      }

      final tag = Asn1Limits(
        der: DerLimits(maxTagNumber: 1),
      );
      try {
        validateWith(
          encoded,
          policy(2048, 4096, [BigInt.from(65537)]),
          tag,
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(
          error.kind,
          isA<RsaStructure>().having(
            (k) => k.kind,
            'kind',
            Asn1ErrorKind.framing,
          ),
        );
      }

      final value = Asn1Limits(
        der: DerLimits(maxValueLen: BigInt.from(64)),
      );
      try {
        validateWith(
          encoded,
          policy(2048, 4096, [BigInt.from(65537)]),
          value,
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(
          error.kind,
          isA<RsaStructure>().having(
            (k) => k.kind,
            'kind',
            Asn1ErrorKind.framing,
          ),
        );
      }
    });

    test('errors are payload local and redacted', () {
      final payload = _sequence([
        _positiveInteger(_modulus(2048)),
        _exponent(BigInt.from(17)),
        Uint8List.fromList([0x05, 0]),
      ]);
      final encoded = _spkiWith(
        _rsaOidDer,
        Uint8List.fromList([0x05, 0x00]),
        payload,
        0,
      );
      try {
        validateWith(
          encoded,
          policy(2048, 4096, [BigInt.from(65537)]),
          Asn1Limits(),
        );
        fail('expected an error');
      } on RsaPublicKeyError catch (error) {
        expect(error.kind, const PublicExponentNotAllowed());
        expect(error.offset > 0, isTrue);
        final rendered = '$error';
        expect(rendered.contains('65537'), isFalse);
        expect(rendered.contains('17'), isFalse);
        expect(rendered.contains('2a8648'), isFalse);
      }
    });
  });
}
