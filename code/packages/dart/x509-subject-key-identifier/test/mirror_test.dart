/// Mirror tests for `coding_adventures_x509_subject_key_identifier`:
/// the reference
/// `x509-subject-key-identifier/tests/x509_subject_key_identifier.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_key_identifier/x509_subject_key_identifier.dart';
import 'package:test/test.dart';

const _subjectKeyIdentifierOidDer = [0x55, 0x1d, 0x0e];
const _keyUsageOidDer = [0x55, 0x1d, 0x0f];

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

SubjectKeyIdentifier _decode(List<int> encoded, int maximumIdentifierBytes) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  final generic = decodeX509Extension(decoder, root);
  return decodeSubjectKeyIdentifier(
    decoder,
    generic,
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
  test('decodes_one_exact_borrowed_identifier_under_the_caller_ceiling', () {
    expect(subjectKeyIdentifierOid, [2, 5, 29, 14]);
    final identifier = [for (var byte = 0; byte < 20; byte++) byte];
    final payload = _octetString(identifier);
    final encoded = _extension(_subjectKeyIdentifierOidDer, payload);

    final decoded = _decode(encoded, 20);

    expect(decoded.identifier, orderedEquals(identifier));
  });

  test('leaves_outer_criticality_to_certificate_policy', () {
    final payload = _octetString(List<int>.filled(20, 0xaa));
    final encoded = _sequence([
      _oid(_subjectKeyIdentifierOidDer),
      [0x01, 0x01, 0xff],
      _octetString(payload),
    ]);

    expect(_decode(encoded, 20).identifier,
        orderedEquals(List<int>.filled(20, 0xaa)));
  });

  test('rejects_wrong_oid_before_accessing_opaque_payload', () {
    final encoded = _extension(_keyUsageOidDer, [0xde, 0xad]);
    final error = _decodeError(encoded, 64);
    expect(error.kind, const WrongExtensionId());
    expect(error.offset, 0);
  });

  test('requires_one_exact_primitive_octet_string', () {
    for (final payload in [
      <int>[],
      [0x05, 0x00],
      [0x04, 0x01, 0xaa, 0x05, 0x00],
    ]) {
      final error =
          _decodeError(_extension(_subjectKeyIdentifierOidDer, payload), 64);
      expect(
        error.kind is Structure || error.kind is InvalidIdentifier,
        isTrue,
      );
    }

    final wrongTag = _decodeError(
      _extension(_subjectKeyIdentifierOidDer, [0x05, 0x00]),
      64,
    );
    expect(
      wrongTag.kind,
      const InvalidIdentifier(Asn1ErrorKind.unexpectedTag),
    );
  });

  test('rejects_empty_and_over_policy_identifiers', () {
    final empty = _decodeError(
      _extension(_subjectKeyIdentifierOidDer, _octetString([])),
      64,
    );
    expect(empty.kind, const EmptyIdentifier());
    expect(empty.offset, 2);

    final tooLong = _decodeError(
      _extension(_subjectKeyIdentifierOidDer,
          _octetString(List<int>.filled(21, 0x7d))),
      20,
    );
    expect(tooLong.kind, const IdentifierTooLong());
    expect(tooLong.offset, 2);
  });

  test('validates_policy_and_redacts_identifier_bytes_and_lengths', () {
    SubjectKeyIdentifierPolicyError invalidPolicy;
    try {
      SubjectKeyIdentifierPolicy(0);
      fail('expected an error');
    } on SubjectKeyIdentifierPolicyError catch (e) {
      invalidPolicy = e;
    }
    expect(
      invalidPolicy.kind,
      const ZeroMaximumIdentifierBytes(),
    );
    expect(
      SubjectKeyIdentifierPolicy(64).maximumIdentifierBytes,
      64,
    );

    final error = _decodeError(
      _extension(_subjectKeyIdentifierOidDer,
          _octetString(List<int>.filled(21, 0x7d))),
      20,
    );
    for (final rendered in [
      invalidPolicy.toString(),
      error.toString(),
    ]) {
      expect(rendered.contains('0x7d'), isFalse);
      expect(rendered.contains('21'), isFalse);
      expect(rendered.contains('20'), isFalse);
    }
  });
}
