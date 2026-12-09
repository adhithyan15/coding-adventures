/// Edge tests: exact diagnostics, value semantics, OID
/// mismatch shapes, path-length forms, and cursor edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_basic_constraints/x509_basic_constraints.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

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

BasicConstraints _decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeBasicConstraints(decoder, decodeX509Extension(decoder, root));
}

BasicConstraintsError _decodeError(List<int> encoded) {
  try {
    _decode(encoded);
  } on BasicConstraintsError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const BasicConstraintsError(WrongExtensionId(), 0).toString(),
        'X.509 basic constraints error WrongExtensionId at byte 0');
    expect(const BasicConstraintsError(EncodedDefaultCa(), 2).toString(),
        'X.509 basic constraints error EncodedDefaultCa at byte 2');
    expect(const BasicConstraintsError(NegativePathLen(), 7).toString(),
        'X.509 basic constraints error NegativePathLen at byte 7');
    expect(const BasicConstraintsError(PathLenWithoutCa(), 2).toString(),
        'X.509 basic constraints error PathLenWithoutCa at byte 2');
    expect(const BasicConstraintsError(TrailingElement(), 8).toString(),
        'X.509 basic constraints error TrailingElement at byte 8');
    expect(
        const BasicConstraintsError(
                Structure(Asn1ErrorKind.elementLimitExceeded), 0)
            .toString(),
        'X.509 basic constraints error Structure(ElementLimitExceeded) '
        'at byte 0');
    expect(
        const BasicConstraintsError(
                InvalidCa(Asn1ErrorKind.invalidBooleanValue), 2)
            .toString(),
        'X.509 basic constraints error InvalidCa(InvalidBooleanValue) '
        'at byte 2');
    expect(
        const BasicConstraintsError(
                InvalidPathLen(Asn1ErrorKind.emptyInteger), 5)
            .toString(),
        'X.509 basic constraints error InvalidPathLen(EmptyInteger) '
        'at byte 5');
    expect(
        const BasicConstraintsError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                7)
            .toString(),
        'X.509 basic constraints error Structure(Framing(TruncatedValue)) '
        'at byte 7');
    expect(
        const BasicConstraintsError(Structure(Asn1ErrorKind.framing), 1)
            .toString(),
        'X.509 basic constraints error Structure(Framing) at byte 1');
    expect(
        const BasicConstraintsError(
                InvalidCa(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                2)
            .toString(),
        'X.509 basic constraints error InvalidCa(Framing(TruncatedValue)) '
        'at byte 2');
    expect(
        const BasicConstraintsError(InvalidCa(Asn1ErrorKind.framing), 2)
            .toString(),
        'X.509 basic constraints error InvalidCa(Framing) at byte 2');
    expect(
        const BasicConstraintsError(
                InvalidPathLen(
                    Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                5)
            .toString(),
        'X.509 basic constraints error '
        'InvalidPathLen(Framing(TruncatedValue)) at byte 5');
    expect(
        const BasicConstraintsError(InvalidPathLen(Asn1ErrorKind.framing), 5)
            .toString(),
        'X.509 basic constraints error InvalidPathLen(Framing) at byte 5');
  });

  test('kind_and_error_value_semantics', () {
    expect(const WrongExtensionId(), const WrongExtensionId());
    expect(const EncodedDefaultCa(), const EncodedDefaultCa());
    expect(const NegativePathLen(), const NegativePathLen());
    expect(const PathLenWithoutCa(), const PathLenWithoutCa());
    expect(const TrailingElement(), const TrailingElement());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidCa(Asn1ErrorKind.unexpectedTag),
        const InvalidCa(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidPathLen(Asn1ErrorKind.unexpectedTag),
        const InvalidPathLen(Asn1ErrorKind.unexpectedTag));
    expect(const EncodedDefaultCa(), isNot(const NegativePathLen()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidCa(Asn1ErrorKind.unexpectedTag)));
    expect(const InvalidCa(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidPathLen(Asn1ErrorKind.unexpectedTag)));
    expect(
        const WrongExtensionId().hashCode, const WrongExtensionId().hashCode);
    expect(
        const EncodedDefaultCa().hashCode, const EncodedDefaultCa().hashCode);
    expect(const NegativePathLen().hashCode, const NegativePathLen().hashCode);
    expect(
        const PathLenWithoutCa().hashCode, const PathLenWithoutCa().hashCode);
    expect(const TrailingElement().hashCode, const TrailingElement().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidCa(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidCa(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidPathLen(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidPathLen(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const BasicConstraintsError(EncodedDefaultCa(), 2),
        const BasicConstraintsError(EncodedDefaultCa(), 2));
    expect(const BasicConstraintsError(EncodedDefaultCa(), 2).hashCode,
        const BasicConstraintsError(EncodedDefaultCa(), 2).hashCode);
    expect(const BasicConstraintsError(EncodedDefaultCa(), 2),
        isNot(const BasicConstraintsError(EncodedDefaultCa(), 3)));
    expect(const BasicConstraintsError(EncodedDefaultCa(), 2),
        isNot(const BasicConstraintsError(NegativePathLen(), 2)));
  });

  test('basic_constraints_value_semantics', () {
    final defaultValue =
        _decode(_extension(_basicConstraintsOidDer, _sequence([])));
    final defaultAgain =
        _decode(_extension(_basicConstraintsOidDer, _sequence([])));
    final caOnly = _decode(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff]
        ])));
    final caPath = _decode(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff],
          [0x02, 0x01, 0x03],
        ])));
    final caPathOther = _decode(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff],
          [0x02, 0x01, 0x04],
        ])));
    final caPathAgain = _decode(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff],
          [0x02, 0x01, 0x03],
        ])));
    final caPathLonger = _decode(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff],
          [0x02, 0x02, 0x01, 0x00],
        ])));
    expect(defaultValue, defaultAgain);
    expect(defaultValue.hashCode, defaultAgain.hashCode);
    expect(defaultValue, isNot(caOnly));
    expect(caOnly, isNot(defaultValue));
    expect(caOnly, isNot(caPath));
    expect(caPath, isNot(caOnly));
    expect(caPath, isNot(caPathOther));
    expect(caPath, caPathAgain);
    expect(caPath, isNot(caPathLonger));
    expect(caPath.hashCode, caPath.hashCode);
    expect(defaultValue == 'constraints', isFalse);
    expect(defaultValue.isCa, isFalse);
    expect(caPath.isCa, isTrue);
    expect(caPath.pathLenConstraint!.signedBytes, orderedEquals([0x03]));
  });

  test('oid_mismatch_shapes_all_report_wrong_extension_id', () {
    final payload = _sequence([]);
    for (final oid in [
      [0x55, 0x1d, 0x11], // same length, last arc differs
      [0x55, 0x1d], // shorter
      [0x55, 0x1d, 0x13, 0x01], // longer
      [0x2a, 0x1d, 0x13], // same length, first arc differs
    ]) {
      final error = _decodeError(_extension(oid, payload));
      expect(error.kind, const WrongExtensionId());
      expect(error.offset, 0);
    }
  });

  test('path_len_first_child_is_validated_before_the_ca_complaint', () {
    // A malformed first INTEGER reports InvalidPathLen, not
    // PathLenWithoutCa: validation runs before the complaint.
    final malformed = _decodeError(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x05, 0]
        ])));
    expect(malformed.kind, isA<InvalidPathLen>());
    expect(malformed.offset, 2);
    // A negative first INTEGER reports NegativePathLen.
    final negative = _decodeError(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x02, 0x01, 0xff]
        ])));
    expect(negative.kind, const NegativePathLen());
    expect(negative.offset, 4);
  });

  test('constructed_and_multi_byte_ca_forms', () {
    // A two-byte BOOLEAN value can never be valid.
    final long = _decodeError(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x02, 0xff, 0xff]
        ])));
    expect(long.kind, isA<InvalidCa>());
    // A second BOOLEAN where the path length goes is validated as
    // an INTEGER first.
    final second = _decodeError(_extension(
        _basicConstraintsOidDer,
        _sequence([
          [0x01, 0x01, 0xff],
          [0x01, 0x01, 0xff],
        ])));
    expect(second.kind, isA<InvalidPathLen>());
    expect(second.offset, 5);
  });
}
