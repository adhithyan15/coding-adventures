/// Edge tests for
/// `coding_adventures_x509_subject_public_key_info`: exact
/// renderings, equality, borrow aliasing, and offset
/// arithmetic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

final List<int> _rsaEncryptionOid = [
  0x2a,
  0x86,
  0x48,
  0x86,
  0xf7,
  0x0d,
  0x01,
  0x01,
  0x01,
];

Uint8List oid(List<int> contents) =>
    Uint8List.fromList([0x06, contents.length, ...contents]);

Uint8List sequence(List<Uint8List> fields) {
  final valueLength = fields.fold(0, (n, f) => n + f.length);
  assert(valueLength < 128);
  return Uint8List.fromList([
    0x30,
    valueLength,
    for (final field in fields) ...field,
  ]);
}

Uint8List algorithm([Uint8List? parameters]) {
  final fields = [oid(_rsaEncryptionOid)];
  if (parameters != null) {
    fields.add(parameters);
  }
  return sequence(fields);
}

Uint8List bitString(int unusedBits, List<int> bytes) =>
    Uint8List.fromList([0x03, bytes.length + 1, unusedBits, ...bytes]);

X509SubjectPublicKeyInfo decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final element = decoder.decodeExact(encoded);
  return decodeX509SubjectPublicKeyInfo(decoder, element);
}

void main() {
  group('edges', () {
    test('error renderings carry kind and offset exactly', () {
      final cases = {
        const X509SubjectPublicKeyInfoError(SpkiMissingAlgorithm(), 2):
            'X.509 subject public key info error MissingAlgorithm at byte 2',
        const X509SubjectPublicKeyInfoError(SpkiTrailingElement(), 9):
            'X.509 subject public key info error TrailingElement at byte 9',
        X509SubjectPublicKeyInfoError(
          SpkiStructure(Asn1ErrorKind.unexpectedTag),
          0,
        ): 'X.509 subject public key info error Structure(UnexpectedTag)'
            ' at byte 0',
        X509SubjectPublicKeyInfoError(
          SpkiStructure(
            Asn1ErrorKind.framing,
            DerErrorKind.truncatedValue,
          ),
          8,
        ): 'X.509 subject public key info error '
            'Structure(Framing(TruncatedValue)) at byte 8',
        X509SubjectPublicKeyInfoError(
          SpkiInvalidAlgorithm(
            InvalidAlgorithm(Asn1ErrorKind.nonMinimalObjectIdentifier),
          ),
          6,
        ): 'X.509 subject public key info error '
            'InvalidAlgorithm(InvalidAlgorithm(NonMinimalObjectIdentifier))'
            ' at byte 6',
        X509SubjectPublicKeyInfoError(
          SpkiInvalidSubjectPublicKey(Asn1ErrorKind.nonZeroBitPadding),
          15,
        ): 'X.509 subject public key info error '
            'InvalidSubjectPublicKey(NonZeroBitPadding) at byte 15',
        const X509SubjectPublicKeyInfoError(
          SpkiMissingSubjectPublicKey(),
          9,
        ): 'X.509 subject public key info error MissingSubjectPublicKey'
            ' at byte 9',
        const X509SubjectPublicKeyInfoError(
          SpkiInvalidAlgorithm(MissingAlgorithm()),
          2,
        ): 'X.509 subject public key info error '
            'InvalidAlgorithm(MissingAlgorithm) at byte 2',
        const X509SubjectPublicKeyInfoError(
          SpkiInvalidAlgorithm(TrailingElement()),
          2,
        ): 'X.509 subject public key info error '
            'InvalidAlgorithm(TrailingElement) at byte 2',
      };
      cases.forEach((error, message) => expect('$error', message));
    });

    test('kinds and errors compare by value', () {
      final kinds = [
        const SpkiStructure(Asn1ErrorKind.unexpectedTag),
        const SpkiMissingAlgorithm(),
        SpkiInvalidAlgorithm(
          const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag),
        ),
        const SpkiMissingSubjectPublicKey(),
        SpkiInvalidSubjectPublicKey(Asn1ErrorKind.nonZeroBitPadding),
        const SpkiTrailingElement(),
      ];
      for (var i = 0; i < kinds.length; i++) {
        expect(kinds[i], kinds[i]);
        expect(kinds[i].hashCode, kinds[i].hashCode);
        for (var j = 0; j < kinds.length; j++) {
          if (i != j) {
            expect(kinds[i] == kinds[j], isFalse);
          }
        }
      }
      expect(const SpkiMissingAlgorithm() == 'not a kind', isFalse);
      // Payload sensitivity in both directions.
      expect(
        SpkiStructure(Asn1ErrorKind.unexpectedTag) ==
            SpkiStructure(Asn1ErrorKind.unexpectedTag),
        isTrue,
      );
      expect(
        SpkiStructure(Asn1ErrorKind.unexpectedTag) ==
            SpkiStructure(
              Asn1ErrorKind.framing,
              DerErrorKind.truncatedValue,
            ),
        isFalse,
      );
      expect(
        SpkiStructure(Asn1ErrorKind.unexpectedTag) ==
            SpkiStructure(Asn1ErrorKind.bitLengthOverflow),
        isFalse,
      );
      expect(
        SpkiInvalidSubjectPublicKey(Asn1ErrorKind.nonZeroBitPadding) ==
            SpkiInvalidSubjectPublicKey(
              Asn1ErrorKind.invalidUnusedBitCount,
            ),
        isFalse,
      );
      expect(
        SpkiInvalidAlgorithm(
              const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag),
            ) ==
            SpkiInvalidAlgorithm(const MissingAlgorithm()),
        isFalse,
      );

      const error = X509SubjectPublicKeyInfoError(
        SpkiMissingAlgorithm(),
        2,
      );
      expect(
        error,
        const X509SubjectPublicKeyInfoError(SpkiMissingAlgorithm(), 2),
      );
      expect(
        error.hashCode,
        const X509SubjectPublicKeyInfoError(SpkiMissingAlgorithm(), 2).hashCode,
      );
      expect(
        error == const X509SubjectPublicKeyInfoError(SpkiMissingAlgorithm(), 3),
        isFalse,
      );
      expect(
        error == const X509SubjectPublicKeyInfoError(SpkiTrailingElement(), 2),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('values compare contents algorithm and key bytes', () {
      X509SubjectPublicKeyInfo parse(List<int> keyBytes) => decode(
            sequence([
              algorithm(Uint8List.fromList([0x05, 0x00])),
              bitString(0, keyBytes),
            ]),
          );
      final a = parse([0x30, 0x01, 0x00]);
      final b = parse([0x30, 0x01, 0x00]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'not a value', isFalse);
      // Different contents.
      expect(a == parse([0x30, 0x01, 0x01]), isFalse);
      // Same contents cannot differ in decoded parts, so mutate
      // through the constructor-free API is impossible; instead
      // compare across key shapes.
      final short = parse([0x30]);
      expect(a == short, isFalse);
      // Unused-bits sensitivity with equal byte length.
      final padded = decode(
        sequence([
          algorithm(Uint8List.fromList([0x05, 0x00])),
          bitString(3, [0xa8]),
        ]),
      );
      final unpadded = decode(
        sequence([
          algorithm(Uint8List.fromList([0x05, 0x00])),
          bitString(0, [0xa8]),
        ]),
      );
      expect(padded == unpadded, isFalse);
    });

    test('borrows alias the input', () {
      final input = sequence([
        algorithm(),
        bitString(0, [0xaa, 0xbb]),
      ]);
      final value = decode(input);
      // Contents is the decoder's value view into the input.
      value.contents[0] = 0x5a;
      expect(input[2], 0x5a);
    });

    test('offsets point into the whole encoding', () {
      // Missing key: one past the algorithm element.
      final noKey = sequence([algorithm()]);
      try {
        decode(noKey);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(error.kind, const SpkiMissingSubjectPublicKey());
        expect(error.offset, 2 + algorithm().length);
      }
      // Trailing element offset: start of the third child.
      final alg = algorithm();
      final key = bitString(0, [0xaa]);
      final trailed = sequence([
        alg,
        key,
        Uint8List.fromList([0x05, 0x00])
      ]);
      try {
        decode(trailed);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(error.kind, const SpkiTrailingElement());
        expect(error.offset, 2 + alg.length + key.length);
      }
    });

    test('outer framing lies fail before decoding starts', () {
      // Declared longer than present: the root element itself
      // cannot frame, so decodeExact throws first.
      final truncated = Uint8List.fromList([
        0x30,
        20,
        ...algorithm(),
        ...bitString(0, [0xaa]),
      ]);
      expect(
        () => decode(truncated),
        throwsA(isA<Asn1Exception>()),
      );
      // Trailing bytes after the sequence.
      final trailed = Uint8List.fromList([
        ...sequence([
          algorithm(),
          bitString(0, [0xaa])
        ]),
        0x00,
      ]);
      expect(
        () => decode(trailed),
        throwsA(isA<Asn1Exception>()),
      );
    });
  });
}
