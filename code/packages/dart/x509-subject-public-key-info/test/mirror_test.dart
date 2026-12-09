/// Mirror tests for
/// `coding_adventures_x509_subject_public_key_info`: every
/// reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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

X509SubjectPublicKeyInfoErrorKind kindOf(Uint8List encoded) {
  try {
    decode(encoded);
  } on X509SubjectPublicKeyInfoError catch (error) {
    return error.kind;
  }
  fail('expected a subject-public-key-info error');
}

void main() {
  group('mirrors', () {
    test('decodes borrowed algorithm and subject public key', () {
      final encoded = sequence([
        algorithm(Uint8List.fromList([0x05, 0x00])),
        bitString(0, [0x30, 0x01, 0x00]),
      ]);
      final value = decode(encoded);
      expect(value.contents, encoded.sublist(2));
      expect(
        value.algorithm.algorithm.equals(
          [
            BigInt.from(1),
            BigInt.from(2),
            BigInt.from(840),
            BigInt.from(113549),
            BigInt.from(1),
            BigInt.from(1),
            BigInt.from(1)
          ],
        ),
        isTrue,
      );
      expect(
        value.algorithm.parameters!.encoded,
        Uint8List.fromList([0x05, 0x00]),
      );
      expect(
        value.subjectPublicKey.bytes,
        Uint8List.fromList([0x30, 0x01, 0x00]),
      );
      expect(value.subjectPublicKey.bitLength, 24);
    });

    test('accepts absent parameters and any canonical bit shape', () {
      for (final key in [
        bitString(0, []),
        bitString(0, [0xaa]),
        bitString(3, [0xa8]),
      ]) {
        final encoded = sequence([algorithm(), key]);
        decode(encoded);
      }
    });

    test('root must be a constructed universal sequence', () {
      for (final encoded in [
        Uint8List.fromList([0x10, 0]),
        Uint8List.fromList([0x31, 0]),
      ]) {
        expect(
          kindOf(encoded),
          SpkiStructure(Asn1ErrorKind.unexpectedTag),
        );
      }
    });

    test('algorithm is required and fully validated', () {
      expect(
        kindOf(sequence([])),
        const SpkiMissingAlgorithm(),
      );
      expect(
        kindOf(sequence([
          Uint8List.fromList([0x05, 0x00]),
          bitString(0, [0xaa]),
        ])),
        SpkiInvalidAlgorithm(
          const Structure(Asn1ErrorKind.unexpectedTag),
        ),
      );

      final encoded = sequence([
        sequence([
          oid([0x80])
        ]),
        bitString(0, [0xaa]),
      ]);
      try {
        decode(encoded);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          SpkiInvalidAlgorithm(
            const InvalidAlgorithm(Asn1ErrorKind.nonMinimalObjectIdentifier),
          ),
        );
        expect(error.offset, 6);
      }

      final malformed = sequence([
        sequence([
          Uint8List.fromList([0x06, 2, 0x2a])
        ]),
        bitString(0, [0xaa]),
      ]);
      try {
        decode(malformed);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          isA<SpkiInvalidAlgorithm>().having(
            (k) => k.kind,
            'kind',
            isA<Structure>().having(
              (k) => k.kind,
              'kind',
              Asn1ErrorKind.framing,
            ),
          ),
        );
        expect(error.offset, 7);
      }
    });

    test('algorithm oid arc limit is inherited', () {
      final encoded = sequence([
        sequence([
          oid([0x2a, 0x03])
        ]),
        bitString(0, [0xaa]),
      ]);
      final decoder = Asn1Decoder(Asn1Limits(maxOidArcs: 2));
      final root = decoder.decodeExact(encoded);
      try {
        decodeX509SubjectPublicKeyInfo(decoder, root);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          SpkiInvalidAlgorithm(
            const InvalidAlgorithm(Asn1ErrorKind.oidArcLimitExceeded),
          ),
        );
      }
    });

    test('subject public key is required and fully validated', () {
      expect(
        kindOf(sequence([algorithm()])),
        const SpkiMissingSubjectPublicKey(),
      );
      expect(
        kindOf(sequence([
          algorithm(),
          Uint8List.fromList([0x05, 0x00]),
        ])),
        SpkiInvalidSubjectPublicKey(Asn1ErrorKind.unexpectedTag),
      );

      final encoded = sequence([
        algorithm(),
        bitString(3, [0xaf]),
      ]);
      try {
        decode(encoded);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          SpkiInvalidSubjectPublicKey(Asn1ErrorKind.nonZeroBitPadding),
        );
        expect(error.offset, encoded.length - 1);
      }

      expect(
        kindOf(sequence([
          algorithm(),
          bitString(8, [0x00]),
        ])),
        SpkiInvalidSubjectPublicKey(Asn1ErrorKind.invalidUnusedBitCount),
      );
    });

    test('malformed children report whole element offsets', () {
      for (final encoded in [
        sequence([
          Uint8List.fromList([0x30, 2, 0x06])
        ]),
        sequence([
          algorithm(),
          Uint8List.fromList([0x03, 2, 0x00]),
        ]),
        sequence([
          algorithm(),
          bitString(0, [0xaa]),
          Uint8List.fromList([0x05, 1]),
        ]),
      ]) {
        try {
          decode(encoded);
          fail('expected an error');
        } on X509SubjectPublicKeyInfoError catch (error) {
          expect(
            error.kind,
            isA<SpkiStructure>().having(
              (k) => k.kind,
              'kind',
              Asn1ErrorKind.framing,
            ),
          );
          expect(error.offset, encoded.length);
        }
      }
    });

    test('a third child is rejected', () {
      final encoded = sequence([
        algorithm(),
        bitString(0, [0xaa]),
        Uint8List.fromList([0x05, 0x00]),
      ]);
      expect(kindOf(encoded), const SpkiTrailingElement());
    });

    test('shared depth and element limits are enforced', () {
      final encoded = sequence([
        algorithm(),
        bitString(0, [0xaa]),
      ]);

      final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 2));
      final depthRoot = depthDecoder.decodeExact(encoded);
      try {
        decodeX509SubjectPublicKeyInfo(depthDecoder, depthRoot);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          SpkiInvalidAlgorithm(
            const Structure(Asn1ErrorKind.depthLimitExceeded),
          ),
        );
      }

      final elementDecoder = Asn1Decoder(Asn1Limits(maxTotalElements: 3));
      final elementRoot = elementDecoder.decodeExact(encoded);
      try {
        decodeX509SubjectPublicKeyInfo(elementDecoder, elementRoot);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect(
          error.kind,
          SpkiStructure(Asn1ErrorKind.elementLimitExceeded),
        );
        expect(error.offset, algorithm().length + 2);
      }
    });

    test('errors are redacted', () {
      final encoded = sequence([
        sequence([
          oid([0x80])
        ]),
        bitString(0, [0xaa]),
      ]);
      try {
        decode(encoded);
        fail('expected an error');
      } on X509SubjectPublicKeyInfoError catch (error) {
        expect('$error'.contains('80'), isFalse);
        expect('$error'.contains('byte 6'), isTrue);
      }
    });
  });
}
