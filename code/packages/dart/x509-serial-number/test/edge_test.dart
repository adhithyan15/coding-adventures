/// Edge tests: exact diagnostics, value semantics, length
/// boundaries, long-form headers, borrowed views, and the
/// framing-payload rendering.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart';
import 'package:test/test.dart';

X509SerialNumber decode(List<int> encoded) {
  final decoder = Asn1Decoder(Asn1Limits());
  final element = decoder.decodeExact(Uint8List.fromList(encoded));
  return decodeX509SerialNumber(element);
}

X509SerialNumberError decodeError(List<int> encoded) {
  try {
    decode(encoded);
  } on X509SerialNumberError catch (e) {
    return e;
  }
  throw StateError('expected an error for $encoded');
}

void main() {
  test('constant_pinned', () {
    expect(maxSerialNumberOctets, 20);
  });

  test('error_message_text', () {
    expect(const X509SerialNumberError(NotPositive(), 2).toString(),
        'X.509 serial number error NotPositive at byte 2');
    expect(const X509SerialNumberError(TooLong(), 22).toString(),
        'X.509 serial number error TooLong at byte 22');
    expect(
        const X509SerialNumberError(Structure(Asn1ErrorKind.unexpectedTag), 0)
            .toString(),
        'X.509 serial number error Structure(UnexpectedTag) at byte 0');
    expect(
        const X509SerialNumberError(
                Structure(Asn1ErrorKind.nonMinimalInteger), 2)
            .toString(),
        'X.509 serial number error Structure(NonMinimalInteger) at byte 2');
    expect(
        const X509SerialNumberError(
                Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
                5)
            .toString(),
        'X.509 serial number error Structure(Framing(TruncatedValue)) '
        'at byte 5');
    // Degenerate: a framing Structure without the inner kind.
    expect(
        const X509SerialNumberError(Structure(Asn1ErrorKind.framing), 5)
            .toString(),
        'X.509 serial number error Structure(Framing) at byte 5');
  });

  test('kind_value_semantics', () {
    expect(const NotPositive(), const NotPositive());
    expect(const TooLong(), const TooLong());
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        const Structure(Asn1ErrorKind.unexpectedTag));
    expect(const Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
        const Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue));
    expect(const NotPositive(), isNot(const TooLong()));
    expect(const Structure(Asn1ErrorKind.unexpectedTag),
        isNot(const Structure(Asn1ErrorKind.emptyInteger)));
    expect(const Structure(Asn1ErrorKind.framing, DerErrorKind.truncatedValue),
        isNot(const Structure(Asn1ErrorKind.framing)));
    expect(const NotPositive().hashCode, const NotPositive().hashCode);
    expect(const TooLong().hashCode, const TooLong().hashCode);
    expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
        const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
  });

  test('error_value_semantics', () {
    expect(const X509SerialNumberError(NotPositive(), 2),
        const X509SerialNumberError(NotPositive(), 2));
    expect(const X509SerialNumberError(NotPositive(), 2).hashCode,
        const X509SerialNumberError(NotPositive(), 2).hashCode);
    expect(const X509SerialNumberError(NotPositive(), 2),
        isNot(const X509SerialNumberError(NotPositive(), 3)));
    expect(const X509SerialNumberError(NotPositive(), 2),
        isNot(const X509SerialNumberError(TooLong(), 2)));
    expect(const X509SerialNumberError(NotPositive(), 2), isNot('an error'));
  });

  test('serial_value_semantics', () {
    final a = decode([0x02, 0x03, 0x01, 0x23, 0x45]);
    final b = decode([0x02, 0x03, 0x01, 0x23, 0x45]);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a, isNot(decode([0x02, 0x03, 0x01, 0x23, 0x46])));
    expect(a, isNot(decode([0x02, 0x02, 0x23, 0x45])));
    expect(a, isNot('a serial'));
  });

  test('nineteen_octets_accepted', () {
    final encoded = [0x02, 19, 0x01];
    encoded.addAll(List.filled(18, 0x5a));
    final serial = decode(encoded);
    expect(serial.encodedLen, 19);
    expect(serial.magnitude.length, 19);
  });

  test('long_form_header_shifts_offsets', () {
    // Long-form lengths start at 128 (shorter uses short form by
    // DER minimality), so every long-form INTEGER is over-long:
    // TooLong at valueOffset(3) + 20.
    final long = [0x02, 0x81, 128, 0x01];
    long.addAll(List.filled(127, 0x5a));
    final error = decodeError(long);
    expect(error.kind, const TooLong());
    expect(error.offset, 23);
    // NotPositive under a long-form header reports offset 3.
    final neg = [0x02, 0x81, 128, 0xff];
    neg.addAll(List.filled(127, 0x5a));
    final negError = decodeError(neg);
    expect(negError.kind, const NotPositive());
    expect(negError.offset, 3);
  });

  test('magnitude_borrows_the_element', () {
    final raw = Uint8List.fromList([0x02, 0x03, 0x00, 0x80, 0x01]);
    final decoder = Asn1Decoder(Asn1Limits());
    final serial = decodeX509SerialNumber(decoder.decodeExact(raw));
    expect(serial.encodedValue, [0x00, 0x80, 0x01]);
    expect(serial.magnitude, [0x80, 0x01]);
    // No copy: mutating the source is visible, exactly like the
    // reference's borrow.
    raw[4] = 0x02;
    expect(serial.magnitude, [0x80, 0x02]);
  });

  test('structure_errors_preserve_kind_and_offset', () {
    final tagError = decodeError([0x04, 0x01, 0x01]);
    expect(tagError.kind, const Structure(Asn1ErrorKind.unexpectedTag));
    expect(tagError.offset, 0);
    final emptyError = decodeError([0x02, 0x00]);
    expect(emptyError.kind, const Structure(Asn1ErrorKind.emptyInteger));
    expect(emptyError.offset, 2);
  });

  test('rendering_is_byte_exact', () {
    final serial = decode([0x02, 0x03, 0x01, 0xab, 0xcd]);
    expect(serial.toString(),
        'X509SerialNumber { encoded_len: 3, magnitude_len: 3 }');
    final signed = decode([0x02, 0x03, 0x00, 0x80, 0x01]);
    expect(signed.toString(),
        'X509SerialNumber { encoded_len: 3, magnitude_len: 2 }');
  });

  test('all_asn1_kinds_render_rust_spelled', () {
    // Every Dart enum name capitalizes to its Rust `{:?}`
    // spelling (verified against the Rust source).
    const expectations = {
      Asn1ErrorKind.framing: 'Framing',
      Asn1ErrorKind.unexpectedTag: 'UnexpectedTag',
      Asn1ErrorKind.decoderLimitMismatch: 'DecoderLimitMismatch',
      Asn1ErrorKind.depthLimitExceeded: 'DepthLimitExceeded',
      Asn1ErrorKind.elementLimitExceeded: 'ElementLimitExceeded',
      Asn1ErrorKind.invalidBooleanLength: 'InvalidBooleanLength',
      Asn1ErrorKind.invalidBooleanValue: 'InvalidBooleanValue',
      Asn1ErrorKind.emptyInteger: 'EmptyInteger',
      Asn1ErrorKind.nonMinimalInteger: 'NonMinimalInteger',
      Asn1ErrorKind.negativeInteger: 'NegativeInteger',
      Asn1ErrorKind.integerOverflow: 'IntegerOverflow',
      Asn1ErrorKind.missingUnusedBitCount: 'MissingUnusedBitCount',
      Asn1ErrorKind.invalidUnusedBitCount: 'InvalidUnusedBitCount',
      Asn1ErrorKind.nonZeroBitPadding: 'NonZeroBitPadding',
      Asn1ErrorKind.bitLengthOverflow: 'BitLengthOverflow',
      Asn1ErrorKind.nonEmptyNull: 'NonEmptyNull',
      Asn1ErrorKind.nonAsciiIa5String: 'NonAsciiIa5String',
      Asn1ErrorKind.emptyObjectIdentifier: 'EmptyObjectIdentifier',
      Asn1ErrorKind.unterminatedObjectIdentifier:
          'UnterminatedObjectIdentifier',
      Asn1ErrorKind.nonMinimalObjectIdentifier: 'NonMinimalObjectIdentifier',
      Asn1ErrorKind.objectIdentifierOverflow: 'ObjectIdentifierOverflow',
      Asn1ErrorKind.oidArcLimitExceeded: 'OidArcLimitExceeded',
    };
    expect(Asn1ErrorKind.values.length, expectations.length);
    for (final entry in expectations.entries) {
      expect(X509SerialNumberError(Structure(entry.key), 0).toString(),
          'X.509 serial number error Structure(${entry.value}) at byte 0');
    }
  });

  test('all_der_kinds_render_rust_spelled', () {
    const expectations = {
      DerErrorKind.emptyInput: 'EmptyInput',
      DerErrorKind.truncatedHighTag: 'TruncatedHighTag',
      DerErrorKind.truncatedLength: 'TruncatedLength',
      DerErrorKind.truncatedValue: 'TruncatedValue',
      DerErrorKind.endOfContents: 'EndOfContents',
      DerErrorKind.nonMinimalTag: 'NonMinimalTag',
      DerErrorKind.tagOverflow: 'TagOverflow',
      DerErrorKind.indefiniteLength: 'IndefiniteLength',
      DerErrorKind.reservedLength: 'ReservedLength',
      DerErrorKind.nonMinimalLength: 'NonMinimalLength',
      DerErrorKind.lengthTooWide: 'LengthTooWide',
      DerErrorKind.lengthHostOverflow: 'LengthHostOverflow',
      DerErrorKind.inputLimitExceeded: 'InputLimitExceeded',
      DerErrorKind.valueLimitExceeded: 'ValueLimitExceeded',
      DerErrorKind.elementLimitExceeded: 'ElementLimitExceeded',
      DerErrorKind.tagLimitExceeded: 'TagLimitExceeded',
      DerErrorKind.trailingData: 'TrailingData',
    };
    expect(DerErrorKind.values.length, expectations.length);
    for (final entry in expectations.entries) {
      expect(
          X509SerialNumberError(Structure(Asn1ErrorKind.framing, entry.key), 0)
              .toString(),
          'X.509 serial number error Structure(Framing(${entry.value})) '
          'at byte 0');
    }
  });
}
