/// Edge tests: exact diagnostics, value semantics, policy
/// boundaries, long-form headers, and defensive copies.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_key_identifier/x509_subject_key_identifier.dart';
import 'package:test/test.dart';

const _subjectKeyIdentifierOidDer = [0x55, 0x1d, 0x0e];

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

List<int> _extension(List<int> oidContents, List<int> payload) => _element(
    0x30, [..._element(0x06, oidContents), ..._element(0x04, payload)]);

SubjectKeyIdentifier _decode(List<int> encoded, int maximumIdentifierBytes) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeSubjectKeyIdentifier(
    decoder,
    decodeX509Extension(decoder, root),
    SubjectKeyIdentifierPolicy(maximumIdentifierBytes),
  );
}

SubjectKeyIdentifierError _decodeError(
    List<int> encoded, int maximumIdentifierBytes) {
  try {
    _decode(encoded, maximumIdentifierBytes);
  } on SubjectKeyIdentifierError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const SubjectKeyIdentifierError(WrongExtensionId(), 0).toString(),
        'X.509 Subject Key Identifier error WrongExtensionId at byte 0');
    expect(const SubjectKeyIdentifierError(EmptyIdentifier(), 2).toString(),
        'X.509 Subject Key Identifier error EmptyIdentifier at byte 2');
    expect(const SubjectKeyIdentifierError(IdentifierTooLong(), 3).toString(),
        'X.509 Subject Key Identifier error IdentifierTooLong at byte 3');
    expect(
        const SubjectKeyIdentifierError(
                Structure(Asn1ErrorKind.unexpectedTag), 0)
            .toString(),
        'X.509 Subject Key Identifier error Structure(UnexpectedTag) '
        'at byte 0');
    expect(
        const SubjectKeyIdentifierError(
                InvalidIdentifier(Asn1ErrorKind.unexpectedTag), 0)
            .toString(),
        'X.509 Subject Key Identifier error '
        'InvalidIdentifier(UnexpectedTag) at byte 0');
    expect(
        const SubjectKeyIdentifierError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                1)
            .toString(),
        'X.509 Subject Key Identifier error '
        'Structure(Framing(TruncatedValue)) at byte 1');
    expect(
        const SubjectKeyIdentifierError(Structure(Asn1ErrorKind.framing), 1)
            .toString(),
        'X.509 Subject Key Identifier error Structure(Framing) at byte 1');
    expect(
        const SubjectKeyIdentifierError(
                InvalidIdentifier(
                    Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                0)
            .toString(),
        'X.509 Subject Key Identifier error '
        'InvalidIdentifier(Framing(TruncatedValue)) at byte 0');
    expect(
        const SubjectKeyIdentifierError(
                InvalidIdentifier(Asn1ErrorKind.framing), 0)
            .toString(),
        'X.509 Subject Key Identifier error InvalidIdentifier(Framing) '
        'at byte 0');
    expect(
        const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes())
            .toString(),
        'X.509 Subject Key Identifier policy error '
        'ZeroMaximumIdentifierBytes');
  });

  test('kind_error_and_policy_value_semantics', () {
    expect(const WrongExtensionId(), const WrongExtensionId());
    expect(const EmptyIdentifier(), const EmptyIdentifier());
    expect(const IdentifierTooLong(), const IdentifierTooLong());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidIdentifier(Asn1ErrorKind.unexpectedTag),
        const InvalidIdentifier(Asn1ErrorKind.unexpectedTag));
    expect(const EmptyIdentifier(), isNot(const IdentifierTooLong()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const InvalidIdentifier(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidIdentifier(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidIdentifier(Asn1ErrorKind.unexpectedTag)));
    expect(
        const WrongExtensionId().hashCode, const WrongExtensionId().hashCode);
    expect(const EmptyIdentifier().hashCode, const EmptyIdentifier().hashCode);
    expect(
        const IdentifierTooLong().hashCode, const IdentifierTooLong().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidIdentifier(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidIdentifier(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(
        const ZeroMaximumIdentifierBytes(), const ZeroMaximumIdentifierBytes());
    expect(const ZeroMaximumIdentifierBytes().hashCode,
        const ZeroMaximumIdentifierBytes().hashCode);
    expect(const SubjectKeyIdentifierError(EmptyIdentifier(), 2),
        const SubjectKeyIdentifierError(EmptyIdentifier(), 2));
    expect(const SubjectKeyIdentifierError(EmptyIdentifier(), 2).hashCode,
        const SubjectKeyIdentifierError(EmptyIdentifier(), 2).hashCode);
    expect(const SubjectKeyIdentifierError(EmptyIdentifier(), 2),
        isNot(const SubjectKeyIdentifierError(EmptyIdentifier(), 3)));
    expect(const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes()),
        const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes()));
    expect(
        const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes())
            .hashCode,
        const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes())
            .hashCode);
    expect(SubjectKeyIdentifierPolicy(64), SubjectKeyIdentifierPolicy(64));
    expect(SubjectKeyIdentifierPolicy(64).hashCode,
        SubjectKeyIdentifierPolicy(64).hashCode);
    expect(
        SubjectKeyIdentifierPolicy(64), isNot(SubjectKeyIdentifierPolicy(63)));
    expect(SubjectKeyIdentifierPolicy(64) == 'policy', isFalse);
  });

  test('identifier_value_semantics_and_defensive_copies', () {
    final payload = _element(0x04, [0x01, 0x02, 0x03]);
    final first = _decode(_extension(_subjectKeyIdentifierOidDer, payload), 64);
    final second =
        _decode(_extension(_subjectKeyIdentifierOidDer, payload), 64);
    final longer = _decode(
        _extension(_subjectKeyIdentifierOidDer, _element(0x04, [0x01, 0x02])),
        64);
    final different = _decode(
        _extension(
            _subjectKeyIdentifierOidDer, _element(0x04, [0x01, 0x02, 0x04])),
        64);
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(longer));
    expect(first, isNot(different));
    expect(first == 'not-an-identifier', isFalse);
    // The getter hands out a copy: mutating it leaves the value alone.
    final view = first.identifier;
    view[0] = 0xff;
    expect(first.identifier, orderedEquals([0x01, 0x02, 0x03]));
    expect(first.identifier, isNot(same(view)));
  });

  test('policy_boundaries', () {
    expect(() => SubjectKeyIdentifierPolicy(0),
        throwsA(isA<SubjectKeyIdentifierPolicyError>()));
    expect(() => SubjectKeyIdentifierPolicy(-1),
        throwsA(isA<SubjectKeyIdentifierPolicyError>()));
    expect(SubjectKeyIdentifierPolicy(1).maximumIdentifierBytes, 1);
    // A one-byte identifier fits a ceiling of one exactly.
    final decoded = _decode(
        _extension(_subjectKeyIdentifierOidDer, _element(0x04, [0x7d])), 1);
    expect(decoded.identifier, orderedEquals([0x7d]));
    // ... but not a ceiling it exceeds by one.
    final error = _decodeError(
        _extension(_subjectKeyIdentifierOidDer, _element(0x04, [0x7d, 0x7e])),
        1);
    expect(error.kind, const IdentifierTooLong());
    expect(error.offset, 2);
  });

  test('oid_mismatch_shapes_all_report_wrong_extension_id', () {
    final payload = _element(0x04, [0x01]);
    for (final oid in [
      [0x55, 0x1d, 0x0f], // same length, last arc differs
      [0x55, 0x1d], // shorter
      [0x55, 0x1d, 0x0e, 0x01], // longer
      [0x2a, 0x1d, 0x0e], // same length, first arc differs
    ]) {
      final error = _decodeError(_extension(oid, payload), 64);
      expect(error.kind, const WrongExtensionId());
      expect(error.offset, 0);
    }
  });

  test('long_form_inner_length_shifts_value_offsets', () {
    final identifier = List<int>.generate(128, (index) => index & 0xff);
    final decoded = _decode(
        _extension(_subjectKeyIdentifierOidDer, _element(0x04, identifier)),
        128);
    expect(decoded.identifier, orderedEquals(identifier));
    final tooLong = _decodeError(
        _extension(
            _subjectKeyIdentifierOidDer, _element(0x04, [...identifier, 0x00])),
        128);
    expect(tooLong.kind, const IdentifierTooLong());
    expect(tooLong.offset, 3);
  });

  test('constructed_octet_string_is_an_invalid_identifier', () {
    // Constructed OCTET STRING wrapping one primitive chunk.
    final payload = _element(0x24, _element(0x04, [0x01, 0x02]));
    final error =
        _decodeError(_extension(_subjectKeyIdentifierOidDer, payload), 64);
    expect(
      error.kind,
      const InvalidIdentifier(Asn1ErrorKind.unexpectedTag),
    );
  });
}
