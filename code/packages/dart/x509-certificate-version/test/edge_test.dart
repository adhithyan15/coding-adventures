/// Edge tests: exact diagnostics, value semantics, wrapper
/// offsets, framing payloads, and multi-byte value forms.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_certificate_version/x509_certificate_version.dart';
import 'package:test/test.dart';

X509CertificateVersion decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final root = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeExplicitX509CertificateVersion(decoder, root);
}

X509CertificateVersionError decodeError(List<int> encoded) {
  try {
    decode(encoded);
  } on X509CertificateVersionError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('error_message_text', () {
    expect(const X509CertificateVersionError(ExplicitDefault(), 4).toString(),
        'X.509 certificate version error ExplicitDefault at byte 4');
    expect(
        const X509CertificateVersionError(UnsupportedVersion(), 4).toString(),
        'X.509 certificate version error UnsupportedVersion at byte 4');
    expect(
        const X509CertificateVersionError(
                Structure(Asn1ErrorKind.unexpectedTag), 0)
            .toString(),
        'X.509 certificate version error Structure(UnexpectedTag) '
        'at byte 0');
    expect(
        const X509CertificateVersionError(
                InvalidInteger(Asn1ErrorKind.negativeInteger), 4)
            .toString(),
        'X.509 certificate version error '
        'InvalidInteger(NegativeInteger) at byte 4');
    expect(
        const X509CertificateVersionError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                2)
            .toString(),
        'X.509 certificate version error '
        'Structure(Framing(TruncatedValue)) at byte 2');
  });

  test('kind_value_semantics', () {
    expect(const ExplicitDefault(), const ExplicitDefault());
    expect(const UnsupportedVersion(), const UnsupportedVersion());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const InvalidInteger(Asn1ErrorKind.negativeInteger),
        const InvalidInteger(Asn1ErrorKind.negativeInteger));
    expect(const ExplicitDefault(), isNot(const UnsupportedVersion()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const InvalidInteger(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidInteger(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const InvalidInteger(Asn1ErrorKind.unexpectedTag)));
    expect(const ExplicitDefault().hashCode, const ExplicitDefault().hashCode);
    expect(const UnsupportedVersion().hashCode,
        const UnsupportedVersion().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
    expect(const InvalidInteger(Asn1ErrorKind.unexpectedTag).hashCode,
        const InvalidInteger(Asn1ErrorKind.unexpectedTag).hashCode);
  });

  test('error_value_semantics', () {
    expect(const X509CertificateVersionError(ExplicitDefault(), 4),
        const X509CertificateVersionError(ExplicitDefault(), 4));
    expect(const X509CertificateVersionError(ExplicitDefault(), 4).hashCode,
        const X509CertificateVersionError(ExplicitDefault(), 4).hashCode);
    expect(const X509CertificateVersionError(ExplicitDefault(), 4),
        isNot(const X509CertificateVersionError(ExplicitDefault(), 5)));
    expect(const X509CertificateVersionError(ExplicitDefault(), 4),
        isNot(const X509CertificateVersionError(UnsupportedVersion(), 4)));
    expect(const X509CertificateVersionError(ExplicitDefault(), 4),
        isNot('an error'));
  });

  test('version_enum_shape', () {
    expect(X509CertificateVersion.values.length, 3);
    expect(X509CertificateVersion.defaultVersion, X509CertificateVersion.v1);
    expect(X509CertificateVersion.v1.asU8, 0);
  });

  test('framing_offsets_shift_past_the_wrapper_header', () {
    // Truncated child: the dep reports offset 0 within the value,
    // shifted by the 2-byte wrapper header.
    final truncated = decodeError([0xa0, 0x02, 0x02, 0x01]);
    expect(truncated.kind, isA<Structure>());
    expect(truncated.offset, greaterThanOrEqualTo(2));
    // Non-framing wrapper failures keep the dep offset as-is.
    final tag = decodeError([0x30, 0x03, 0x02, 0x01, 0x02]);
    expect(tag.offset, 0);
  });

  test('integer_offsets_shift_past_the_child_header', () {
    // Empty child INTEGER: dep offset 2 (value), shifted by the
    // 2-byte wrapper header.
    final empty = decodeError([0xa0, 0x02, 0x02, 0x00]);
    expect(empty.kind, const InvalidInteger(Asn1ErrorKind.emptyInteger));
    expect(empty.offset, 4);
  });

  test('two_byte_version_values', () {
    // 256 needs two content octets: unsupported, offset past both
    // headers.
    final error = decodeError([0xa0, 0x04, 0x02, 0x02, 0x01, 0x00]);
    expect(error.kind, const UnsupportedVersion());
    expect(error.offset, 4);
    // 255 needs a sign octet to stay positive.
    final signed = decodeError([0xa0, 0x05, 0x02, 0x03, 0x00, 0xff, 0x00]);
    expect(signed.kind, const UnsupportedVersion());
    expect(signed.offset, 4);
  });

  test('long_form_wrapper_shifts_offsets', () {
    // Long-form lengths start at 128 (DER minimality), so the
    // child INTEGER is always huge: overflow at valueOffset(3)
    // plus the 2-byte child header.
    final encoded = [0xa0, 0x81, 128, 0x02, 0x7e, 0x01];
    encoded.addAll(List.filled(125, 0x5a));
    final error = decodeError(encoded);
    expect(error.kind, const InvalidInteger(Asn1ErrorKind.integerOverflow));
    expect(error.offset, 5);
  });

  test('all_structure_kinds_render_rust_spelled', () {
    const expectations = {
      Asn1ErrorKind.framing: 'Framing',
      Asn1ErrorKind.unexpectedTag: 'UnexpectedTag',
      Asn1ErrorKind.emptyInteger: 'EmptyInteger',
      Asn1ErrorKind.nonMinimalInteger: 'NonMinimalInteger',
      Asn1ErrorKind.negativeInteger: 'NegativeInteger',
      Asn1ErrorKind.integerOverflow: 'IntegerOverflow',
      Asn1ErrorKind.depthLimitExceeded: 'DepthLimitExceeded',
      Asn1ErrorKind.elementLimitExceeded: 'ElementLimitExceeded',
    };
    for (final entry in expectations.entries) {
      expect(
          X509CertificateVersionError(Structure(entry.key), 0).toString(),
          'X.509 certificate version error Structure(${entry.value}) '
          'at byte 0');
      expect(
          X509CertificateVersionError(InvalidInteger(entry.key), 0).toString(),
          'X.509 certificate version error InvalidInteger(${entry.value}) '
          'at byte 0');
    }
  });
}
