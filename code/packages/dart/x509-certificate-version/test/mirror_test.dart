/// Mirror tests for `coding_adventures_x509_certificate_version`:
/// the reference
/// `x509-certificate-version/tests/x509_certificate_version.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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
  test('omitted_field_has_the_v1_default', () {
    const version = X509CertificateVersion.defaultVersion;
    expect(version, X509CertificateVersion.v1);
    expect(version.asU8, 0);
  });

  test('decodes_explicit_v2_and_v3', () {
    expect(decode([0xa0, 0x03, 0x02, 0x01, 0x01]), X509CertificateVersion.v2);
    expect(decode([0xa0, 0x03, 0x02, 0x01, 0x02]), X509CertificateVersion.v3);
    expect(X509CertificateVersion.v2.asU8, 1);
    expect(X509CertificateVersion.v3.asU8, 2);
  });

  test('rejects_an_explicitly_encoded_default', () {
    final error = decodeError([0xa0, 0x03, 0x02, 0x01, 0x00]);
    expect(error.kind, const ExplicitDefault());
    expect(error.offset, 4);
  });

  test('rejects_unsupported_positive_versions', () {
    for (final value in [3, 127]) {
      final error = decodeError([0xa0, 0x03, 0x02, 0x01, value]);
      expect(error.kind, const UnsupportedVersion());
      expect(error.offset, 4);
    }
  });

  test('rejects_negative_and_oversized_version_integers', () {
    final negative = decodeError([0xa0, 0x03, 0x02, 0x01, 0xff]);
    expect(negative.kind, const InvalidInteger(Asn1ErrorKind.negativeInteger));
    expect(negative.offset, 4);

    final oversized = [0xa0, 0x0b, 0x02, 0x09, 0x01];
    oversized.addAll(List.filled(8, 0));
    final error = decodeError(oversized);
    expect(error.kind, const InvalidInteger(Asn1ErrorKind.integerOverflow));
    expect(error.offset, 4);
  });

  test('requires_constructed_context_specific_tag_zero', () {
    for (final encoded in [
      [0x80, 0x03, 0x02, 0x01, 0x02],
      [0xa1, 0x03, 0x02, 0x01, 0x02],
      [0x30, 0x03, 0x02, 0x01, 0x02],
    ]) {
      final error = decodeError(encoded);
      expect(error.kind, const Structure(Asn1ErrorKind.unexpectedTag));
      expect(error.offset, 0);
    }
  });

  test('explicit_wrapper_must_hold_exactly_one_child', () {
    for (final encoded in [
      [0xa0, 0x00],
      [0xa0, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02],
      [0xa0, 0x02, 0x02, 0x01],
    ]) {
      final error = decodeError(encoded);
      expect(error.kind, isA<Structure>());
      expect((error.kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, greaterThanOrEqualTo(2));
    }
  });

  test('child_must_be_a_canonical_integer', () {
    final wrongTag = decodeError([0xa0, 0x03, 0x04, 0x01, 0x02]);
    expect(wrongTag.kind, const InvalidInteger(Asn1ErrorKind.unexpectedTag));
    expect(wrongTag.offset, 2);

    final nonMinimal = decodeError([0xa0, 0x04, 0x02, 0x02, 0x00, 0x02]);
    expect(
        nonMinimal.kind, const InvalidInteger(Asn1ErrorKind.nonMinimalInteger));
    expect(nonMinimal.offset, 4);
  });

  test('shared_depth_and_element_limits_are_enforced', () {
    final encoded = [0xa0, 0x03, 0x02, 0x01, 0x02];

    final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 1));
    final depthRoot = depthDecoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeExplicitX509CertificateVersion(depthDecoder, depthRoot);
      fail('expected Structure');
    } on X509CertificateVersionError catch (e) {
      expect(e.kind, const Structure(Asn1ErrorKind.depthLimitExceeded));
    }

    final elementDecoder = Asn1Decoder(Asn1Limits(maxTotalElements: 1));
    final elementRoot = elementDecoder.decodeExact(Uint8List.fromList(encoded));
    try {
      decodeExplicitX509CertificateVersion(elementDecoder, elementRoot);
      fail('expected Structure');
    } on X509CertificateVersionError catch (e) {
      expect(e.kind, const Structure(Asn1ErrorKind.elementLimitExceeded));
      expect(e.offset, 2);
    }
  });

  test('errors_are_redacted', () {
    final error = decodeError([0xa0, 0x03, 0x02, 0x01, 0x7f]);
    final rendered = error.toString();
    expect(rendered, isNot(contains('127')));
    expect(rendered, isNot(contains('7f')));
    expect(rendered, contains('byte 4'));
  });
}
