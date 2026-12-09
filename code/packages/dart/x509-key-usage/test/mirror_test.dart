/// Mirror tests for `coding_adventures_x509_key_usage`:
/// the reference
/// `x509-key-usage/tests/x509_key_usage.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_key_usage/x509_key_usage.dart';
import 'package:test/test.dart';

const _keyUsageOidDer = [0x55, 0x1d, 0x0f];
const _basicConstraintsOidDer = [0x55, 0x1d, 0x13];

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

KeyUsage _decodeWithLimits(List<int> encoded, Asn1Limits limits) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  final generic = decodeX509Extension(decoder, root);
  return decodeKeyUsage(decoder, generic);
}

KeyUsage _decode(List<int> encoded) => _decodeWithLimits(encoded, Asn1Limits());

KeyUsageError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on KeyUsageError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('decodes_each_defined_usage_bit', () {
    expect(keyUsageOid, [2, 5, 29, 15]);

    final cases = [
      (KeyUsageBit.digitalSignature, [0x03, 0x02, 0x07, 0x80]),
      (KeyUsageBit.contentCommitment, [0x03, 0x02, 0x06, 0x40]),
      (KeyUsageBit.keyEncipherment, [0x03, 0x02, 0x05, 0x20]),
      (KeyUsageBit.dataEncipherment, [0x03, 0x02, 0x04, 0x10]),
      (KeyUsageBit.keyAgreement, [0x03, 0x02, 0x03, 0x08]),
      (KeyUsageBit.keyCertSign, [0x03, 0x02, 0x02, 0x04]),
      (KeyUsageBit.crlSign, [0x03, 0x02, 0x01, 0x02]),
      (KeyUsageBit.encipherOnly, [0x03, 0x02, 0x00, 0x01]),
      (KeyUsageBit.decipherOnly, [0x03, 0x03, 0x07, 0x00, 0x80]),
    ];

    for (final (usage, payload) in cases) {
      final encoded = _extension(_keyUsageOidDer, payload);
      final decoded = _decode(encoded);
      expect(decoded.contains(usage), isTrue);
      expect(decoded.bits, usage.value);
    }
  });

  test('decodes_combinations_into_an_exact_normalized_mask', () {
    const payload = [0x03, 0x03, 0x07, 0xff, 0x80];
    final decoded = _decode(_extension(_keyUsageOidDer, payload));
    expect(decoded.bits, 0x01ff);
    for (final usage in KeyUsageBit.values) {
      expect(decoded.contains(usage), isTrue);
    }
  });

  test('leaves_outer_criticality_to_certificate_policy', () {
    const payload = [0x03, 0x02, 0x07, 0x80];
    final encoded = _sequence([
      _oid(_keyUsageOidDer),
      [0x01, 0x01, 0xff],
      _octetString(payload),
    ]);
    expect(
      _decode(encoded).contains(KeyUsageBit.digitalSignature),
      isTrue,
    );
  });

  test('rejects_the_wrong_extension_identifier_before_payload_access', () {
    final encoded = _extension(_basicConstraintsOidDer, [0xde, 0xad]);
    final error = _decodeError(encoded);
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('payload_must_be_one_exact_bit_string', () {
    for (final payload in [
      <int>[],
      [0x04, 0x02, 0x07, 0x80],
      [0x03, 0x02, 0x07, 0x80, 0x05, 0x00],
    ]) {
      final error = _decodeError(_extension(_keyUsageOidDer, payload));
      expect(
        error.kind is Structure || error.kind is InvalidBitString,
        isTrue,
      );
    }
  });

  test('rejects_empty_undefined_and_non_minimal_named_bits', () {
    const empty = [0x03, 0x01, 0x00];
    final emptyError = _decodeError(_extension(_keyUsageOidDer, empty));
    expect(emptyError.kind, const Empty());
    expect(emptyError.offset, 2);

    const undefinedBitNine = [0x03, 0x03, 0x06, 0x00, 0x40];
    final undefinedError =
        _decodeError(_extension(_keyUsageOidDer, undefinedBitNine));
    expect(undefinedError.kind, const UndefinedBit());
    expect(undefinedError.offset, 4);

    const trailingNamedZeroes = [0x03, 0x02, 0x00, 0x80];
    final trailingError =
        _decodeError(_extension(_keyUsageOidDer, trailingNamedZeroes));
    expect(trailingError.kind, const NonMinimalNamedBitString());
    expect(trailingError.offset, 3);
  });

  test('rejects_malformed_unused_counts_and_padding', () {
    final cases = [
      ([0x03, 0x00], Asn1ErrorKind.missingUnusedBitCount),
      ([0x03, 0x02, 0x08, 0x00], Asn1ErrorKind.invalidUnusedBitCount),
      ([0x03, 0x02, 0x07, 0x81], Asn1ErrorKind.nonZeroBitPadding),
    ];
    for (final (payload, expected) in cases) {
      final error = _decodeError(_extension(_keyUsageOidDer, payload));
      expect(error.kind, InvalidBitString(expected));
    }
  });

  test('shared_element_limit_is_enforced', () {
    const payload = [0x03, 0x02, 0x07, 0x80];
    final encoded = _extension(_keyUsageOidDer, payload);
    final limits = Asn1Limits(maxTotalElements: 3);
    try {
      _decodeWithLimits(encoded, limits);
      fail('expected an error');
    } on KeyUsageError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 0);
    }
  });

  test('inner_value_limit_is_enforced', () {
    const payload = [0x03, 0x02, 0x07, 0x80];
    final encoded = _extension(_keyUsageOidDer, payload);

    final outerDecoder = Asn1Decoder(Asn1Limits());
    final outer = outerDecoder.decodeExact(Uint8List.fromList(encoded));
    final generic = decodeX509Extension(outerDecoder, outer);

    final limits = Asn1Limits(der: DerLimits(maxValueLen: BigInt.from(1)));
    final innerDecoder = Asn1Decoder(limits);
    try {
      decodeKeyUsage(innerDecoder, generic);
      fail('expected an error');
    } on KeyUsageError catch (error) {
      final kind = error.kind;
      expect(kind, isA<Structure>());
      expect((kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, 1);
    }
  });

  test('errors_are_redacted', () {
    const payload = [0x03, 0x03, 0x06, 0x00, 0x40];
    final error = _decodeError(_extension(_keyUsageOidDer, payload));
    expect(error.toString().contains('40'), isFalse);
    expect(error.toString().contains('byte 4'), isTrue);
  });
}
