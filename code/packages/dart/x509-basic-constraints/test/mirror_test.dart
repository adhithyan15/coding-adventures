/// Mirror tests for `coding_adventures_x509_basic_constraints`:
/// the reference
/// `x509-basic-constraints/tests/x509_basic_constraints.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_basic_constraints/x509_basic_constraints.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

const _basicConstraintsOidDer = [0x55, 0x1d, 0x13];
const _subjectAltNameOidDer = [0x55, 0x1d, 0x11];

List<int> _oid(List<int> contents) => [0x06, contents.length, ...contents];

List<int> _octetString(List<int> contents) =>
    [0x04, contents.length, ...contents];

List<int> _sequence(List<List<int>> fields) {
  final valueLength = fields.fold(0, (sum, field) => sum + field.length);
  assert(valueLength < 128);
  return [0x30, valueLength, for (final field in fields) ...field];
}

List<int> _extension(List<int> oidContents, List<int> payload) =>
    _sequence([_oid(oidContents), _octetString(payload)]);

BasicConstraints _decodeWithLimits(List<int> encoded, Asn1Limits limits) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  final generic = decodeX509Extension(decoder, root);
  return decodeBasicConstraints(decoder, generic);
}

BasicConstraints _decode(List<int> encoded) =>
    _decodeWithLimits(encoded, Asn1Limits());

BasicConstraintsError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on BasicConstraintsError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('decodes_default_and_true_ca_forms', () {
    expect(basicConstraintsOid, [2, 5, 29, 19]);

    final defaultPayload = _sequence([]);
    final defaultExtension =
        _extension(_basicConstraintsOidDer, defaultPayload);
    final defaultValue = _decode(defaultExtension);
    expect(defaultValue.isCa, isFalse);
    expect(defaultValue.pathLenConstraint, isNull);

    final caPayload = _sequence([
      [0x01, 0x01, 0xff]
    ]);
    final caExtension = _extension(_basicConstraintsOidDer, caPayload);
    final ca = _decode(caExtension);
    expect(ca.isCa, isTrue);
    expect(ca.pathLenConstraint, isNull);
  });

  test('leaves_outer_criticality_to_certificate_policy', () {
    final payload = _sequence([]);
    final encoded = _sequence([
      _oid(_basicConstraintsOidDer),
      [0x01, 0x01, 0xff],
      _octetString(payload),
    ]);
    final constraints = _decode(encoded);
    expect(constraints.isCa, isFalse);
  });

  test('decodes_zero_and_multi_octet_path_lengths', () {
    final cases = [
      ([0x02, 0x01, 0x00], [0x00]),
      ([0x02, 0x02, 0x01, 0x00], [0x01, 0x00]),
    ];
    for (final (integer, expected) in cases) {
      final payload = _sequence([
        [0x01, 0x01, 0xff],
        integer
      ]);
      final encoded = _extension(_basicConstraintsOidDer, payload);
      final constraints = _decode(encoded);
      expect(constraints.isCa, isTrue);
      expect(
          constraints.pathLenConstraint!.signedBytes, orderedEquals(expected));
    }
  });

  test('preserves_canonical_positive_path_lengths_larger_than_u64', () {
    final integer = [0x02, 0x09, 0x01, 0, 0, 0, 0, 0, 0, 0, 0];
    final payload = _sequence([
      [0x01, 0x01, 0xff],
      integer
    ]);
    final encoded = _extension(_basicConstraintsOidDer, payload);
    final constraints = _decode(encoded);
    final pathLen = constraints.pathLenConstraint!;
    expect(pathLen.signedBytes, orderedEquals([1, 0, 0, 0, 0, 0, 0, 0, 0]));
    try {
      pathLen.toU64();
      fail('expected an error');
    } on Asn1Exception catch (e) {
      expect(e.kind, Asn1ErrorKind.integerOverflow);
    }
  });

  test('rejects_the_wrong_extension_identifier_before_payload_access', () {
    final encoded = _extension(_subjectAltNameOidDer, [0xde, 0xad]);
    final error = _decodeError(encoded);
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('payload_must_be_one_exact_sequence', () {
    for (final payload in [
      <int>[],
      [0x31, 0],
      [0x30, 0, 0x05, 0],
    ]) {
      final error = _decodeError(_extension(_basicConstraintsOidDer, payload));
      expect(error.kind, isA<Structure>());
    }

    final empty = _decodeError(_extension(_basicConstraintsOidDer, []));
    final kind = empty.kind;
    expect(kind, isA<Structure>());
    expect((kind as Structure).kind, Asn1ErrorKind.framing);
  });

  test('rejects_encoded_default_and_path_length_without_ca', () {
    final encodedDefault = _sequence([
      [0x01, 0x01, 0x00]
    ]);
    expect(
        _decodeError(_extension(_basicConstraintsOidDer, encodedDefault)).kind,
        const EncodedDefaultCa());

    final pathWithoutCa = _sequence([
      [0x02, 0x01, 0x03]
    ]);
    expect(
        _decodeError(_extension(_basicConstraintsOidDer, pathWithoutCa)).kind,
        const PathLenWithoutCa());
  });

  test('rejects_negative_and_malformed_path_lengths', () {
    final negative = _sequence([
      [0x01, 0x01, 0xff],
      [0x02, 0x01, 0xff]
    ]);
    final error = _decodeError(_extension(_basicConstraintsOidDer, negative));
    expect(error.kind, const NegativePathLen());
    expect(error.offset, 7);

    for (final integer in [
      [0x02, 0],
      [0x02, 0x02, 0x00, 0x01],
      [0x05, 0],
    ]) {
      final payload = _sequence([
        [0x01, 0x01, 0xff],
        integer
      ]);
      final malformed =
          _decodeError(_extension(_basicConstraintsOidDer, payload));
      expect(malformed.kind, isA<InvalidPathLen>());
    }
  });

  test('rejects_invalid_ca_and_trailing_fields', () {
    for (final boolean in [
      [0x01, 0],
      [0x01, 0x01, 0x01],
      [0x21, 1, 0xff],
    ]) {
      final payload = _sequence([boolean]);
      final invalid =
          _decodeError(_extension(_basicConstraintsOidDer, payload));
      expect(invalid.kind, isA<InvalidCa>());
    }

    final trailing = _sequence([
      [0x01, 0x01, 0xff],
      [0x02, 0x01, 0x01],
      [0x05, 0],
    ]);
    final error = _decodeError(_extension(_basicConstraintsOidDer, trailing));
    expect(error.kind, const TrailingElement());
    expect(error.offset, 8);
  });

  test('malformed_children_report_payload_local_offsets', () {
    for (final payload in [
      _sequence([
        [0x01, 2, 0xff]
      ]),
      _sequence([
        [0x01, 0x01, 0xff],
        [0x02, 2, 1]
      ]),
    ]) {
      final error = _decodeError(_extension(_basicConstraintsOidDer, payload));
      final kind = error.kind;
      expect(kind, isA<Structure>());
      expect((kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, payload.length);
    }
  });

  test('shared_element_and_inner_depth_limits_are_enforced', () {
    final payload = _sequence([
      [0x01, 0x01, 0xff]
    ]);
    final encoded = _extension(_basicConstraintsOidDer, payload);

    final elementLimits = Asn1Limits(maxTotalElements: 3);
    try {
      _decodeWithLimits(encoded, elementLimits);
      fail('expected an error');
    } on BasicConstraintsError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 0);
    }

    final firstChildLimits = Asn1Limits(maxTotalElements: 4);
    try {
      _decodeWithLimits(encoded, firstChildLimits);
      fail('expected an error');
    } on BasicConstraintsError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 2);
    }

    final trailingPayload = _sequence([
      [0x01, 0x01, 0xff],
      [0x02, 0x01, 0x01],
      [0x05, 0],
    ]);
    final trailingEncoded =
        _extension(_basicConstraintsOidDer, trailingPayload);
    final trailingLimits = Asn1Limits(maxTotalElements: 6);
    try {
      _decodeWithLimits(trailingEncoded, trailingLimits);
      fail('expected an error');
    } on BasicConstraintsError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 8);
    }

    final outerDecoder = Asn1Decoder(Asn1Limits());
    final outer = outerDecoder.decodeExact(Uint8List.fromList(encoded));
    final generic = decodeX509Extension(outerDecoder, outer);
    final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 1));
    try {
      decodeBasicConstraints(depthDecoder, generic);
      fail('expected an error');
    } on BasicConstraintsError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.depthLimitExceeded),
      );
    }
  });

  test('errors_are_redacted', () {
    final payload = _sequence([
      [0x01, 0x01, 0xff],
      [0x02, 0x01, 0xff]
    ]);
    final error = _decodeError(_extension(_basicConstraintsOidDer, payload));
    expect(error.toString().contains('ff'), isFalse);
    expect(error.toString().contains('byte 7'), isTrue);
  });
}
