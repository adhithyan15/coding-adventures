/// Mirror tests for `coding_adventures_x509_algorithm_identifier`:
/// the reference
/// `x509-algorithm-identifier/tests/x509_algorithm_identifier.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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
  test('decodes_oid_with_absent_parameters', () {
    final encoded = sequence([oid(sha256WithRsaOid)]);
    final value = decode(encoded);
    expect(
        value.algorithm.equals([
          BigInt.from(1),
          BigInt.from(2),
          BigInt.from(840),
          BigInt.from(113549),
          BigInt.from(1),
          BigInt.from(1),
          BigInt.from(11),
        ]),
        isTrue);
    expect(value.parameters, isNull);
  });

  test('borrows_any_one_canonical_parameter_element', () {
    for (final parameter in [
      [0x05, 0x00],
      [0x30, 0x00],
      [0x04, 0x02, 0xaa, 0xbb],
    ]) {
      final encoded = sequence([oid(sha256WithRsaOid), parameter]);
      final value = decode(encoded);
      expect(value.parameters!.encoded, parameter);
    }
  });

  test('root_must_be_a_constructed_universal_sequence', () {
    for (final encoded in [
      [0x10, 0],
      [0x31, 0]
    ]) {
      expect(decodeError(encoded).kind,
          const Structure(Asn1ErrorKind.unexpectedTag));
    }
  });

  test('algorithm_is_required_and_must_be_a_valid_oid', () {
    expect(decodeError(sequence([])).kind, const MissingAlgorithm());
    expect(
        decodeError(sequence([
          [0x05, 0]
        ])).kind,
        const InvalidAlgorithm(Asn1ErrorKind.unexpectedTag));

    final error = decodeError(sequence([
      oid([0x80])
    ]));
    expect(error.kind,
        const InvalidAlgorithm(Asn1ErrorKind.nonMinimalObjectIdentifier));
    expect(error.offset, 4);
  });

  test('oid_arc_limit_is_inherited_from_the_decoder', () {
    final encoded = sequence([
      oid([0x2a, 0x03])
    ]);
    final limits = Asn1Limits(maxOidArcs: 2);
    final decoder = Asn1Decoder(limits);
    final root = decoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeX509AlgorithmIdentifier(decoder, root);
      fail('expected InvalidAlgorithm');
    } on X509AlgorithmIdentifierError catch (e) {
      expect(e.kind, const InvalidAlgorithm(Asn1ErrorKind.oidArcLimitExceeded));
      expect(e.offset, 5);
    }
  });

  test('malformed_children_report_whole_element_offsets', () {
    for (final encoded in [
      sequence([
        [0x06, 2, 0x2a]
      ]),
      sequence([
        oid(sha256WithRsaOid),
        [0x04, 2, 0xaa]
      ]),
      sequence([
        oid(sha256WithRsaOid),
        [0x05, 0],
        [0x04, 2, 0xaa]
      ]),
    ]) {
      final error = decodeError(encoded);
      expect(error.kind, isA<Structure>());
      expect((error.kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, encoded.length);
    }
  });

  test('a_third_child_is_rejected', () {
    final encoded = sequence([
      oid(sha256WithRsaOid),
      [0x05, 0],
      [0x05, 0]
    ]);
    expect(decodeError(encoded).kind, const TrailingElement());
  });

  test('shared_depth_and_element_limits_are_enforced', () {
    final encoded = sequence([
      oid(sha256WithRsaOid),
      [0x05, 0]
    ]);

    final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 1));
    final depthRoot = depthDecoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeX509AlgorithmIdentifier(depthDecoder, depthRoot);
      fail('expected Structure');
    } on X509AlgorithmIdentifierError catch (e) {
      expect(e.kind, const Structure(Asn1ErrorKind.depthLimitExceeded));
    }

    final elementDecoder = Asn1Decoder(Asn1Limits(maxTotalElements: 2));
    final elementRoot = elementDecoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeX509AlgorithmIdentifier(elementDecoder, elementRoot);
      fail('expected Structure');
    } on X509AlgorithmIdentifierError catch (e) {
      expect(e.kind, const Structure(Asn1ErrorKind.elementLimitExceeded));
      expect(e.offset, 13);
    }
  });

  test('errors_are_redacted', () {
    final encoded = sequence([
      oid([0x80])
    ]);
    final error = decodeError(encoded);
    expect(error.toString(), isNot(contains('80')));
    expect(error.toString(), contains('byte 4'));
  });
}
