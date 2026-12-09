/// Edge tests: exact diagnostics, value semantics, offset
/// arithmetic, framing payloads, and parameter shapes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart';
import 'package:test/test.dart';

const sha256WithRsaOid = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];

List<int> oid(List<int> contents) => [0x06, contents.length, ...contents];

List<int> sequence(List<List<int>> fields) {
  final valueLength = fields.fold(0, (sum, f) => sum + f.length);
  assert(valueLength < 128);
  return [0x30, valueLength, for (final f in fields) ...f];
}

X509AlgorithmIdentifier decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final element = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeX509AlgorithmIdentifier(decoder, element);
}

X509AlgorithmIdentifierError decodeError(List<int> encoded) {
  try {
    decode(encoded);
  } on X509AlgorithmIdentifierError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2).toString(),
        'X.509 algorithm identifier error MissingAlgorithm at byte 2');
    expect(const X509AlgorithmIdentifierError(TrailingElement(), 15).toString(),
        'X.509 algorithm identifier error TrailingElement at byte 15');
    expect(
        const X509AlgorithmIdentifierError(
                Structure(Asn1ErrorKind.unexpectedTag), 0)
            .toString(),
        'X.509 algorithm identifier error Structure(UnexpectedTag) '
        'at byte 0');
    expect(
        const X509AlgorithmIdentifierError(
                InvalidAlgorithm(Asn1ErrorKind.negativeInteger), 4)
            .toString(),
        'X.509 algorithm identifier error '
        'InvalidAlgorithm(NegativeInteger) at byte 4');
    expect(
        const X509AlgorithmIdentifierError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                2)
            .toString(),
        'X.509 algorithm identifier error '
        'Structure(Framing(TruncatedValue)) at byte 2');
  });

  test('kind_value_semantics', () {
    expect(const MissingAlgorithm(), const MissingAlgorithm());
    expect(const TrailingElement(), const TrailingElement());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag),
        const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag));
    expect(const MissingAlgorithm(), isNot(const TrailingElement()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidAlgorithm(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag)));
    expect(
        const MissingAlgorithm().hashCode, const MissingAlgorithm().hashCode);
    expect(const TrailingElement().hashCode, const TrailingElement().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag).hashCode);
  });

  test('error_value_semantics', () {
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2),
        const X509AlgorithmIdentifierError(MissingAlgorithm(), 2));
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2).hashCode,
        const X509AlgorithmIdentifierError(MissingAlgorithm(), 2).hashCode);
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2),
        isNot(const X509AlgorithmIdentifierError(MissingAlgorithm(), 3)));
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2),
        isNot(const X509AlgorithmIdentifierError(TrailingElement(), 2)));
    expect(const X509AlgorithmIdentifierError(MissingAlgorithm(), 2),
        isNot('an error'));
  });

  test('value_value_semantics', () {
    final a = decode(sequence([oid(sha256WithRsaOid)]));
    final b = decode(sequence([oid(sha256WithRsaOid)]));
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(
        a,
        isNot(decode(sequence([
          oid(sha256WithRsaOid),
          [0x05, 0]
        ]))));
    expect(
        a,
        isNot(decode(sequence([
          oid([0x2a, 0x03])
        ]))));
    // Same arc count, differing arc.
    expect(
        decode(sequence([
          oid([0x2a, 0x03])
        ])),
        isNot(decode(sequence([
          oid([0x2b, 0x03])
        ]))));
    // Same OID, differently-encoded parameters (length + bytes).
    expect(
        decode(sequence([
          oid(sha256WithRsaOid),
          [0x05, 0]
        ])),
        isNot(decode(sequence([
          oid(sha256WithRsaOid),
          [0x04, 0x02, 0xaa, 0xbb]
        ]))));
    expect(
        decode(sequence([
          oid(sha256WithRsaOid),
          [0x05, 0x01, 0x00]
        ])),
        isNot(decode(sequence([
          oid(sha256WithRsaOid),
          [0x05, 0x01, 0x01]
        ]))));
    expect(a, isNot('a value'));
  });

  test('missing_algorithm_offset_is_the_value_start', () {
    final error = decodeError(sequence([]));
    expect(error.kind, const MissingAlgorithm());
    expect(error.offset, 2);
  });

  test('trailing_element_offset_points_past_the_parameters', () {
    final encoded = sequence([
      oid(sha256WithRsaOid),
      [0x05, 0],
      [0x05, 0]
    ]);
    final error = decodeError(encoded);
    expect(error.kind, const TrailingElement());
    // 2 (header) + 11 (oid) + 2 (params).
    expect(error.offset, 15);
  });

  test('one_byte_oid_accepts', () {
    final value = decode(sequence([
      oid([0x2a])
    ]));
    expect(value.algorithm.equals([BigInt.from(1), BigInt.from(2)]), isTrue);
    expect(value.parameters, isNull);
  });

  test('nested_sequence_parameters_borrow', () {
    final params = [0x30, 0x03, 0x02, 0x01, 0x2a];
    final value = decode(sequence([oid(sha256WithRsaOid), params]));
    expect(value.parameters!.encoded, params);
  });

  test('explicit_wrapper_child_is_not_a_sequence_here', () {
    // The root must be a universal SEQUENCE; a context wrapper
    // is a tag failure at offset 0.
    final error = decodeError([0xa0, 0x03, 0x02, 0x01, 0x02]);
    expect(error.kind, const Structure(Asn1ErrorKind.unexpectedTag));
    expect(error.offset, 0);
  });
}
