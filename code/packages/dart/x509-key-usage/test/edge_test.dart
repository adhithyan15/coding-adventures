/// Edge tests: exact diagnostics, value semantics, OID
/// mismatch shapes, long-form headers, and realistic masks.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_key_usage/x509_key_usage.dart';
import 'package:test/test.dart';

const _keyUsageOidDer = [0x55, 0x1d, 0x0f];

List<int> _oid(List<int> contents) => [0x06, contents.length, ...contents];

List<int> _octetString(List<int> contents) {
  final header = contents.length < 128
      ? [0x04, contents.length]
      : [0x04, 0x81, contents.length];
  assert(contents.length < 256);
  return [...header, ...contents];
}

List<int> _sequence(List<List<int>> fields) {
  final valueLength = fields.fold(0, (sum, field) => sum + field.length);
  final header =
      valueLength < 128 ? [0x30, valueLength] : [0x30, 0x81, valueLength];
  assert(valueLength < 256);
  return [...header, for (final field in fields) ...field];
}

List<int> _extension(List<int> oidContents, List<int> payload) =>
    _sequence([_oid(oidContents), _octetString(payload)]);

KeyUsage _decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeKeyUsage(decoder, decodeX509Extension(decoder, root));
}

KeyUsageError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on KeyUsageError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const KeyUsageError(WrongExtensionId(), 0).toString(),
        'X.509 key usage error WrongExtensionId at byte 0');
    expect(const KeyUsageError(Empty(), 2).toString(),
        'X.509 key usage error Empty at byte 2');
    expect(const KeyUsageError(UndefinedBit(), 4).toString(),
        'X.509 key usage error UndefinedBit at byte 4');
    expect(const KeyUsageError(NonMinimalNamedBitString(), 3).toString(),
        'X.509 key usage error NonMinimalNamedBitString at byte 3');
    expect(
        const KeyUsageError(Structure(Asn1ErrorKind.elementLimitExceeded), 0)
            .toString(),
        'X.509 key usage error Structure(ElementLimitExceeded) at byte 0');
    expect(
        const KeyUsageError(
                InvalidBitString(Asn1ErrorKind.nonZeroBitPadding), 3)
            .toString(),
        'X.509 key usage error InvalidBitString(NonZeroBitPadding) '
        'at byte 3');
    expect(
        const KeyUsageError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                1)
            .toString(),
        'X.509 key usage error Structure(Framing(TruncatedValue)) '
        'at byte 1');
    expect(const KeyUsageError(Structure(Asn1ErrorKind.framing), 1).toString(),
        'X.509 key usage error Structure(Framing) at byte 1');
  });

  test('kind_and_error_value_semantics', () {
    expect(const WrongExtensionId(), const WrongExtensionId());
    expect(const Empty(), const Empty());
    expect(const UndefinedBit(), const UndefinedBit());
    expect(const NonMinimalNamedBitString(), const NonMinimalNamedBitString());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidBitString(Asn1ErrorKind.nonZeroBitPadding),
        const InvalidBitString(Asn1ErrorKind.nonZeroBitPadding));
    expect(const Empty(), isNot(const UndefinedBit()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidBitString(Asn1ErrorKind.unexpectedTag)));
    expect(const Empty().hashCode, const Empty().hashCode);
    expect(
        const WrongExtensionId().hashCode, const WrongExtensionId().hashCode);
    expect(const UndefinedBit().hashCode, const UndefinedBit().hashCode);
    expect(const NonMinimalNamedBitString().hashCode,
        const NonMinimalNamedBitString().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidBitString(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidBitString(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const KeyUsageError(Empty(), 2), const KeyUsageError(Empty(), 2));
    expect(const KeyUsageError(Empty(), 2).hashCode,
        const KeyUsageError(Empty(), 2).hashCode);
    expect(const KeyUsageError(Empty(), 2),
        isNot(const KeyUsageError(Empty(), 3)));
    expect(const KeyUsageError(Empty(), 2),
        isNot(const KeyUsageError(UndefinedBit(), 2)));
  });

  test('key_usage_value_semantics', () {
    final first =
        _decode(_extension(_keyUsageOidDer, [0x03, 0x02, 0x07, 0x80]));
    final second =
        _decode(_extension(_keyUsageOidDer, [0x03, 0x02, 0x07, 0x80]));
    final other =
        _decode(_extension(_keyUsageOidDer, [0x03, 0x02, 0x06, 0x40]));
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(other));
    expect(first.toString(), 'KeyUsage { bits: 1 }');
    expect(other.toString(), 'KeyUsage { bits: 2 }');
    expect(first.contains(KeyUsageBit.digitalSignature), isTrue);
    expect(first.contains(KeyUsageBit.contentCommitment), isFalse);
    expect(first.contains(KeyUsageBit.decipherOnly), isFalse);
  });

  test('key_usage_bit_values_are_single_mask_bits', () {
    expect(KeyUsageBit.values.map((bit) => bit.value).toList(),
        [1, 2, 4, 8, 16, 32, 64, 128, 256]);
  });

  test('oid_mismatch_shapes_all_report_wrong_extension_id', () {
    const payload = [0x03, 0x02, 0x07, 0x80];
    // Same length, last arc differs (2.5.29.16).
    var error = _decodeError(_extension([0x55, 0x1d, 0x10], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Same length, first arc differs (1.5.29.15): 0x2a, 0x1d, 0x0f.
    error = _decodeError(_extension([0x2a, 0x1d, 0x0f], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Shorter (2.5.29).
    error = _decodeError(_extension([0x55, 0x1d], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Longer (2.5.29.15.1).
    error = _decodeError(_extension([0x55, 0x1d, 0x0f, 0x01], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('typical_ca_mask_decodes', () {
    // keyCertSign + crlSign: bits 5 and 6, one unused bit.
    final decoded =
        _decode(_extension(_keyUsageOidDer, [0x03, 0x02, 0x01, 0x06]));
    expect(decoded.bits, 0x60);
    expect(decoded.contains(KeyUsageBit.keyCertSign), isTrue);
    expect(decoded.contains(KeyUsageBit.crlSign), isTrue);
    expect(decoded.contains(KeyUsageBit.digitalSignature), isFalse);
  });

  test('long_form_inner_length_shifts_value_offsets', () {
    // A 127-octet BIT STRING body needs long-form framing; the last
    // of its 1016 bits is undefined and set.
    final body = List<int>.filled(127, 0)..[126] = 0x01;
    final payload = [0x03, 0x81, 0x80, 0x00, ...body];
    final undefined = _decodeError(_extension(_keyUsageOidDer, payload));
    expect(undefined.kind, const UndefinedBit());
    expect(undefined.offset, 130);
  });

  test('two_byte_forms_cover_second_byte_offsets', () {
    // Sixteen bits, only bit 0 set: last bit unset.
    final nonMinimal = _decodeError(
        _extension(_keyUsageOidDer, [0x03, 0x03, 0x00, 0x80, 0x00]));
    expect(nonMinimal.kind, const NonMinimalNamedBitString());
    expect(nonMinimal.offset, 4);
    // Sixteen bits, only bit 15 set: undefined.
    final undefined = _decodeError(
        _extension(_keyUsageOidDer, [0x03, 0x03, 0x00, 0x00, 0x01]));
    expect(undefined.kind, const UndefinedBit());
    expect(undefined.offset, 4);
    // Nine bits, bits 0..7 set and bit 8 clear: non-minimal.
    final trailing = _decodeError(
        _extension(_keyUsageOidDer, [0x03, 0x03, 0x07, 0xff, 0x00]));
    expect(trailing.kind, const NonMinimalNamedBitString());
    expect(trailing.offset, 4);
    // Ten bits, bits 0 and 9 set: undefined wins over the fold.
    final wins = _decodeError(
        _extension(_keyUsageOidDer, [0x03, 0x03, 0x06, 0x80, 0x40]));
    expect(wins.kind, const UndefinedBit());
    expect(wins.offset, 4);
  });
}
