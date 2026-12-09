/// Mirror tests for `coding_adventures_x509_extended_key_usage`:
/// the reference
/// `x509-extended-key-usage/tests/x509_extended_key_usage.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_extended_key_usage/x509_extended_key_usage.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

const _extendedKeyUsageOidDer = [0x55, 0x1d, 0x25];
const _keyUsageOidDer = [0x55, 0x1d, 0x0f];
const _serverAuthOidDer = [0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];
const _clientAuthOidDer = [0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02];

List<int> _derLength(int length) {
  if (length < 128) {
    return [length];
  }
  final bytes = <int>[];
  var remaining = length;
  while (remaining > 0) {
    bytes.add(remaining & 0xff);
    remaining >>= 8;
  }
  return [0x80 | bytes.length, ...bytes.reversed];
}

List<int> _element(int tag, List<int> value) =>
    [tag, ..._derLength(value.length), ...value];

List<int> _sequence(List<List<int>> fields) =>
    _element(0x30, [for (final field in fields) ...field]);

List<int> _extension(List<int> oidContents, bool critical, List<int> payload) {
  final fields = _element(0x06, oidContents);
  if (critical) {
    fields.addAll([0x01, 0x01, 0xff]);
  }
  fields.addAll(_element(0x04, payload));
  return _element(0x30, fields);
}

List<int> _purposeList(List<List<int>> purposes) => _sequence(purposes);

ExtendedKeyUsage _decodeWithLimits(List<int> encoded, Asn1Limits limits) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  final generic = decodeX509Extension(decoder, root);
  return decodeExtendedKeyUsage(decoder, generic);
}

ExtendedKeyUsage _decode(List<int> encoded) =>
    _decodeWithLimits(encoded, Asn1Limits());

ExtendedKeyUsageError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on ExtendedKeyUsageError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('preserves_standard_and_unknown_purposes_in_wire_order', () {
    expect(extendedKeyUsageOid, [2, 5, 29, 37]);
    const unknown = [0x2a, 0x03, 0x04];
    final payload = _purposeList([
      _element(0x06, _serverAuthOidDer),
      _element(0x06, unknown),
      _element(0x06, _clientAuthOidDer),
    ]);
    final encoded = _extension(_extendedKeyUsageOidDer, false, payload);
    final decoded = _decode(encoded);

    expect(decoded.length, 3);
    expect(decoded.isEmpty, isFalse);
    final values = decoded.purposes.toList();
    expect(
        values[0].equals([
          BigInt.from(1),
          BigInt.from(3),
          BigInt.from(6),
          BigInt.from(1),
          BigInt.from(5),
          BigInt.from(5),
          BigInt.from(7),
          BigInt.from(3),
          BigInt.from(1)
        ]),
        isTrue);
    expect(
        values[1]
            .equals([BigInt.one, BigInt.two, BigInt.from(3), BigInt.from(4)]),
        isTrue);
    expect(
        values[2].equals([
          BigInt.from(1),
          BigInt.from(3),
          BigInt.from(6),
          BigInt.from(1),
          BigInt.from(5),
          BigInt.from(5),
          BigInt.from(7),
          BigInt.from(3),
          BigInt.from(2)
        ]),
        isTrue);
    expect(decoded.contains([1, 2, 3, 4]), isTrue);
    expect(decoded.contains([1, 2, 3, 5]), isFalse);
    expect(decoded.get(3), isNull);
  });

  test('preserves_duplicates_and_leaves_criticality_to_policy', () {
    final purpose = _element(0x06, _serverAuthOidDer);
    final payload = _purposeList([purpose, purpose]);
    final encoded = _extension(_extendedKeyUsageOidDer, true, payload);
    final decoded = _decode(encoded);
    expect(decoded.length, 2);
    expect(
        decoded.purposes.every((oid) => oid.equals([
              BigInt.from(1),
              BigInt.from(3),
              BigInt.from(6),
              BigInt.from(1),
              BigInt.from(5),
              BigInt.from(5),
              BigInt.from(7),
              BigInt.from(3),
              BigInt.from(1)
            ])),
        isTrue);
  });

  test('accepts_exact_capacity', () {
    final purposes = [
      for (var index = 0; index < maxExtendedKeyPurposes; index++)
        _element(0x06, [0x2a, 0x03, index])
    ];
    final payload = _purposeList(purposes);
    final encoded = _extension(_extendedKeyUsageOidDer, false, payload);
    final decoded = _decode(encoded);
    expect(decoded.length, maxExtendedKeyPurposes);
    expect(
        decoded.get(maxExtendedKeyPurposes - 1)!.equals([
          BigInt.one,
          BigInt.two,
          BigInt.from(3),
          BigInt.from(maxExtendedKeyPurposes - 1)
        ]),
        isTrue);
  });

  test('rejects_more_than_the_fixed_capacity', () {
    final purposes = [
      for (var index = 0; index <= maxExtendedKeyPurposes; index++)
        _element(0x06, [0x2a, 0x03, index])
    ];
    final payload = _purposeList(purposes);
    final lastOffset = payload.length - purposes.last.length;
    final encoded = _extension(_extendedKeyUsageOidDer, false, payload);
    final error = _decodeError(encoded);
    expect(error.kind, const TooManyPurposes());
    expect(error.offset, lastOffset);
  });

  test('rejects_wrong_extension_before_payload_access', () {
    final encoded = _extension(_keyUsageOidDer, false, [0xde, 0xad]);
    final error = _decodeError(encoded);
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('requires_one_exact_sequence', () {
    final empty = _purposeList([]);
    final error =
        _decodeError(_extension(_extendedKeyUsageOidDer, false, empty));
    expect(error.kind, const Empty());
    expect(error.offset, 2);

    for (final payload in [
      <int>[],
      [0x31, 0],
      [0x30, 0, 0x05, 0],
    ]) {
      final structureError =
          _decodeError(_extension(_extendedKeyUsageOidDer, false, payload));
      expect(structureError.kind, isA<Structure>());
    }
  });

  test('rejects_invalid_purpose_identifiers', () {
    final cases = [
      (_element(0x05, []), Asn1ErrorKind.unexpectedTag, 2),
      (_element(0x06, []), Asn1ErrorKind.emptyObjectIdentifier, 4),
      (_element(0x06, [0x80]), Asn1ErrorKind.nonMinimalObjectIdentifier, 4),
    ];
    for (final (purpose, expected, expectedOffset) in cases) {
      final payload = _purposeList([purpose]);
      final error =
          _decodeError(_extension(_extendedKeyUsageOidDer, false, payload));
      expect(error.kind, InvalidPurpose(expected));
      expect(error.offset, expectedOffset);
    }
  });

  test('malformed_child_reports_payload_local_offset', () {
    final contents = _element(0x06, _serverAuthOidDer)
      ..addAll([0x06, 0x02, 0x2a]);
    final payload = _element(0x30, contents);
    final error =
        _decodeError(_extension(_extendedKeyUsageOidDer, false, payload));
    final kind = error.kind;
    expect(kind, isA<Structure>());
    expect((kind as Structure).kind, Asn1ErrorKind.framing);
    expect(error.offset, payload.length);
  });

  test('shared_depth_element_and_oid_limits_are_enforced', () {
    final payload = _purposeList([_element(0x06, _serverAuthOidDer)]);
    final encoded = _extension(_extendedKeyUsageOidDer, false, payload);

    final outerDecoder = Asn1Decoder(Asn1Limits());
    final outer = outerDecoder.decodeExact(Uint8List.fromList(encoded));
    final generic = decodeX509Extension(outerDecoder, outer);
    final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 1));
    try {
      decodeExtendedKeyUsage(depthDecoder, generic);
      fail('expected an error');
    } on ExtendedKeyUsageError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.depthLimitExceeded),
      );
      expect(error.offset, 0);
    }

    final elementLimits = Asn1Limits(maxTotalElements: 4);
    try {
      _decodeWithLimits(encoded, elementLimits);
      fail('expected an error');
    } on ExtendedKeyUsageError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 2);
    }

    final oidLimits = Asn1Limits(maxOidArcs: 4);
    try {
      _decodeWithLimits(encoded, oidLimits);
      fail('expected an error');
    } on ExtendedKeyUsageError catch (error) {
      expect(
        error.kind,
        const InvalidPurpose(Asn1ErrorKind.oidArcLimitExceeded),
      );
      expect(error.offset, 7);
    }
  });

  test('inner_value_limit_is_enforced', () {
    final payload = _purposeList([_element(0x06, _serverAuthOidDer)]);
    final encoded = _extension(_extendedKeyUsageOidDer, false, payload);

    final outerDecoder = Asn1Decoder(Asn1Limits());
    final outer = outerDecoder.decodeExact(Uint8List.fromList(encoded));
    final generic = decodeX509Extension(outerDecoder, outer);

    final limits = Asn1Limits(der: DerLimits(maxValueLen: BigInt.from(1)));
    final innerDecoder = Asn1Decoder(limits);
    try {
      decodeExtendedKeyUsage(innerDecoder, generic);
      fail('expected an error');
    } on ExtendedKeyUsageError catch (error) {
      final kind = error.kind;
      expect(kind, isA<Structure>());
      expect((kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, 1);
    }
  });

  test('errors_are_redacted', () {
    final payload = _purposeList([
      _element(0x06, [0x80])
    ]);
    final error =
        _decodeError(_extension(_extendedKeyUsageOidDer, false, payload));
    expect(error.toString().contains('80'), isFalse);
    expect(error.toString().contains('551d25'), isFalse);
    expect(error.toString().contains('byte 4'), isTrue);
  });
}
