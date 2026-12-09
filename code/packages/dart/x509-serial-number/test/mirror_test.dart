/// Mirror tests for `coding_adventures_x509_serial_number`: the
/// reference `x509-serial-number/tests/x509_serial_number.rs`
/// suite, ported 1:1.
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

void main() {
  test('decodes_positive_values_and_borrows_the_magnitude', () {
    final serial = decode([0x02, 0x03, 0x01, 0x23, 0x45]);
    expect(serial.encodedValue, [0x01, 0x23, 0x45]);
    expect(serial.magnitude, [0x01, 0x23, 0x45]);
    expect(serial.encodedLen, 3);
  });

  test('strips_only_the_required_positive_sign_octet_from_the_magnitude', () {
    final serial = decode([0x02, 0x03, 0x00, 0x80, 0x01]);
    expect(serial.encodedValue, [0x00, 0x80, 0x01]);
    expect(serial.magnitude, [0x80, 0x01]);
  });

  test('accepts_the_exact_twenty_octet_bound_without_integer_conversion', () {
    final encoded = [0x02, maxSerialNumberOctets, 0x01];
    encoded.addAll(List.filled(maxSerialNumberOctets - 1, 0xff));
    final serial = decode(encoded);
    expect(serial.encodedLen, maxSerialNumberOctets);
    expect(serial.magnitude.length, maxSerialNumberOctets);
  });

  test('accepts_a_twenty_octet_value_with_a_required_sign_octet', () {
    final encoded = [0x02, maxSerialNumberOctets, 0x00, 0x80];
    encoded.addAll(List.filled(maxSerialNumberOctets - 2, 0x5a));
    final serial = decode(encoded);
    expect(serial.encodedLen, maxSerialNumberOctets);
    expect(serial.magnitude.length, maxSerialNumberOctets - 1);
  });

  test('rejects_zero_and_negative_values', () {
    for (final encoded in [
      [0x02, 0x01, 0x00],
      [0x02, 0x01, 0xff]
    ]) {
      try {
        decode(encoded);
        fail('expected NotPositive');
      } on X509SerialNumberError catch (e) {
        expect(e.kind, const NotPositive());
        expect(e.offset, 2);
      }
    }
  });

  test('rejects_a_twenty_first_content_octet', () {
    final encoded = [0x02, 21, 0x01];
    encoded.addAll(List.filled(20, 0x5a));
    try {
      decode(encoded);
      fail('expected TooLong');
    } on X509SerialNumberError catch (e) {
      expect(e.kind, const TooLong());
      expect(e.offset, 22);
    }
  });

  test('rejects_non_integer_and_constructed_integer_tags', () {
    for (final encoded in [
      [0x04, 0x01, 0x01],
      [0x22, 0x01, 0x01]
    ]) {
      try {
        decode(encoded);
        fail('expected Structure');
      } on X509SerialNumberError catch (e) {
        expect(e.kind, const Structure(Asn1ErrorKind.unexpectedTag));
        expect(e.offset, 0);
      }
    }
  });

  test('rejects_empty_and_non_minimal_integer_encodings', () {
    final cases = [
      ([0x02, 0x00], Asn1ErrorKind.emptyInteger),
      ([0x02, 0x02, 0x00, 0x7f], Asn1ErrorKind.nonMinimalInteger),
      ([0x02, 0x02, 0xff, 0x80], Asn1ErrorKind.nonMinimalInteger),
    ];
    for (final (encoded, expected) in cases) {
      try {
        decode(encoded);
        fail('expected Structure');
      } on X509SerialNumberError catch (e) {
        expect(e.kind, Structure(expected));
        expect(e.offset, 2);
      }
    }
  });

  test('caller_der_value_limit_applies_before_semantic_decoding', () {
    final limits = Asn1Limits(der: DerLimits(maxValueLen: BigInt.from(2)));
    final decoder = Asn1Decoder(limits);
    try {
      decoder.decodeExact(Uint8List.fromList([0x02, 0x03, 0x01, 0x02, 0x03]));
      fail('expected a framing failure');
    } on Asn1Exception catch (e) {
      expect(e.kind, Asn1ErrorKind.framing);
    }
  });

  test('serial_debug_and_errors_do_not_disclose_value_bytes', () {
    final serial = decode([0x02, 0x03, 0x01, 0xab, 0xcd]);
    final rendered = serial.toString();
    expect(rendered, isNot(contains('ab')));
    expect(rendered, isNot(contains('cd')));
    expect(rendered, contains('magnitude_len: 3'));

    try {
      decode([0x02, 0x01, 0xde]);
      fail('expected NotPositive');
    } on X509SerialNumberError catch (e) {
      expect(e.toString(), isNot(contains('de')));
      expect(e.toString(), contains('byte 2'));
    }
  });
}
