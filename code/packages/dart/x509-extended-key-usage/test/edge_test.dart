/// Edge tests: exact diagnostics, value semantics, OID
/// mismatch shapes, accessor boundaries, and capacity edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_extended_key_usage/x509_extended_key_usage.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

const _extendedKeyUsageOidDer = [0x55, 0x1d, 0x25];
const _serverAuthOidDer = [0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];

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

List<int> _extension(List<int> oidContents, List<int> payload) => _element(
    0x30, [..._element(0x06, oidContents), ..._element(0x04, payload)]);

ExtendedKeyUsage _decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeExtendedKeyUsage(decoder, decodeX509Extension(decoder, root));
}

ExtendedKeyUsageError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on ExtendedKeyUsageError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const ExtendedKeyUsageError(WrongExtensionId(), 0).toString(),
        'X.509 extended key usage error WrongExtensionId at byte 0');
    expect(const ExtendedKeyUsageError(Empty(), 2).toString(),
        'X.509 extended key usage error Empty at byte 2');
    expect(const ExtendedKeyUsageError(TooManyPurposes(), 324).toString(),
        'X.509 extended key usage error TooManyPurposes at byte 324');
    expect(
        const ExtendedKeyUsageError(
                Structure(Asn1ErrorKind.elementLimitExceeded), 2)
            .toString(),
        'X.509 extended key usage error Structure(ElementLimitExceeded) '
        'at byte 2');
    expect(
        const ExtendedKeyUsageError(
                InvalidPurpose(Asn1ErrorKind.unexpectedTag), 2)
            .toString(),
        'X.509 extended key usage error InvalidPurpose(UnexpectedTag) '
        'at byte 2');
    expect(
        const ExtendedKeyUsageError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                15)
            .toString(),
        'X.509 extended key usage error Structure(Framing(TruncatedValue)) '
        'at byte 15');
    expect(
        const ExtendedKeyUsageError(Structure(Asn1ErrorKind.framing), 1)
            .toString(),
        'X.509 extended key usage error Structure(Framing) at byte 1');
    expect(
        const ExtendedKeyUsageError(
                InvalidPurpose(
                    Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                4)
            .toString(),
        'X.509 extended key usage error '
        'InvalidPurpose(Framing(TruncatedValue)) at byte 4');
    expect(
        const ExtendedKeyUsageError(InvalidPurpose(Asn1ErrorKind.framing), 4)
            .toString(),
        'X.509 extended key usage error InvalidPurpose(Framing) at byte 4');
  });

  test('kind_and_error_value_semantics', () {
    expect(const WrongExtensionId(), const WrongExtensionId());
    expect(const Empty(), const Empty());
    expect(const TooManyPurposes(), const TooManyPurposes());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidPurpose(Asn1ErrorKind.unexpectedTag),
        const InvalidPurpose(Asn1ErrorKind.unexpectedTag));
    expect(const Empty(), isNot(const TooManyPurposes()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const InvalidPurpose(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidPurpose(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidPurpose(Asn1ErrorKind.unexpectedTag)));
    expect(
        const WrongExtensionId().hashCode, const WrongExtensionId().hashCode);
    expect(const Empty().hashCode, const Empty().hashCode);
    expect(const TooManyPurposes().hashCode, const TooManyPurposes().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidPurpose(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidPurpose(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const ExtendedKeyUsageError(Empty(), 2),
        const ExtendedKeyUsageError(Empty(), 2));
    expect(const ExtendedKeyUsageError(Empty(), 2).hashCode,
        const ExtendedKeyUsageError(Empty(), 2).hashCode);
    expect(const ExtendedKeyUsageError(Empty(), 2),
        isNot(const ExtendedKeyUsageError(Empty(), 3)));
    expect(const ExtendedKeyUsageError(Empty(), 2),
        isNot(const ExtendedKeyUsageError(TooManyPurposes(), 2)));
  });

  test('extended_key_usage_value_semantics', () {
    final payload = _sequence([_element(0x06, _serverAuthOidDer)]);
    final first = _decode(_extension(_extendedKeyUsageOidDer, payload));
    final second = _decode(_extension(_extendedKeyUsageOidDer, payload));
    final otherPayload = _sequence([
      _element(0x06, _serverAuthOidDer),
      _element(0x06, [0x2a, 0x03, 0x04]),
    ]);
    final longer = _decode(_extension(_extendedKeyUsageOidDer, otherPayload));
    final reorderedPayload = _sequence([
      _element(0x06, [0x2a, 0x03, 0x04]),
      _element(0x06, _serverAuthOidDer),
    ]);
    final reordered =
        _decode(_extension(_extendedKeyUsageOidDer, reorderedPayload));
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(longer));
    expect(longer, isNot(reordered));
    expect(first == 'not-a-usage', isFalse);
    expect(first.length, 1);
    expect(first.isEmpty, isFalse);
    expect(first.get(0)!.encoded, _serverAuthOidDer);
    expect(first.get(1), isNull);
    expect(first.get(-1), isNull);
    expect(first.purposes.map((oid) => oid.arcCount).toList(), [9]);
    expect(first.contains([1, 3, 6, 1, 5, 5, 7, 3, 1]), isTrue);
    expect(first.contains([1, 3, 6, 1, 5, 5, 7, 3, 2]), isFalse);
    expect(first.contains([-1]), isFalse);
    expect(first.contains([]), isFalse);
  });

  test('oid_mismatch_shapes_all_report_wrong_extension_id', () {
    final payload = _sequence([_element(0x06, _serverAuthOidDer)]);
    // Same length, last arc differs (2.5.29.15).
    var error = _decodeError(_extension([0x55, 0x1d, 0x0f], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Shorter (2.5.29).
    error = _decodeError(_extension([0x55, 0x1d], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Longer (2.5.29.37.1).
    error = _decodeError(_extension([0x55, 0x1d, 0x25, 0x01], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
    // Same length, first arc differs (1.5.29.37).
    error = _decodeError(_extension([0x2a, 0x1d, 0x25], payload));
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('capacity_boundary_reports_the_65th_child_offset', () {
    final purposes = [
      for (var index = 0; index <= maxExtendedKeyPurposes; index++)
        _element(0x06, [0x2a, 0x03, index])
    ];
    final payload = _sequence(purposes);
    final error = _decodeError(_extension(_extendedKeyUsageOidDer, payload));
    expect(error.kind, const TooManyPurposes());
    // 64 five-byte purposes under a 4-byte SEQUENCE header (the
    // 325-byte body needs two length octets).
    expect(error.offset, 4 + 64 * 5);
    expect(maxExtendedKeyPurposes, 64);
  });

  test('element_limit_below_the_outer_framing_reports_zero', () {
    final payload = _sequence([_element(0x06, _serverAuthOidDer)]);
    final encoded = _extension(_extendedKeyUsageOidDer, payload);
    final decoder = Asn1Decoder(Asn1Limits(maxTotalElements: 3));
    final root = decoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeExtendedKeyUsage(decoder, decodeX509Extension(decoder, root));
      fail('expected an error');
    } on ExtendedKeyUsageError catch (error) {
      expect(
        error.kind,
        const Structure(Asn1ErrorKind.elementLimitExceeded),
      );
      expect(error.offset, 0);
    }
  });
}
