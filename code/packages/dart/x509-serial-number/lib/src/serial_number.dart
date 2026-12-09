/// RFC 5280 certificate serial numbers.
///
/// The Dart lane of the Rust `x509-serial-number` crate. Decodes
/// only one certificate serial-number INTEGER; owns no issuer
/// state, certificate schema, path policy, or cryptographic
/// authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;

/// RFC 5280's maximum certificate serial-number content length.
const int maxSerialNumberOctets = 20;

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` name is the Rust `{:?}` variant with a lowercase
/// initial (`unexpectedTag` vs `UnexpectedTag`), verified against
/// both enums.
String _rustVariant(String dartName) =>
    dartName[0].toUpperCase() + dartName.substring(1);

/// Stable failure categories. No category retains source bytes.
sealed class X509SerialNumberErrorKind {
  const X509SerialNumberErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact [X509SerialNumberError]
  /// rendering.
  String get _debug;
}

/// A structural ASN.1 failure, re-exported with its offset.
///
/// [framingKind] carries the inner `DerErrorKind` when [kind] is
/// [Asn1ErrorKind.framing] (always set on that path, mirroring the
/// reference's `Framing(DerErrorKind)` payload).
final class Structure extends X509SerialNumberErrorKind {
  const Structure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug {
    final inner = _rustVariant(kind.name);
    if (kind != Asn1ErrorKind.framing || framingKind == null) {
      return 'Structure($inner)';
    }
    return 'Structure($inner(${_rustVariant(framingKind!.name)}))';
  }

  @override
  bool operator ==(Object other) =>
      other is Structure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class NotPositive extends X509SerialNumberErrorKind {
  const NotPositive();

  @override
  String get _debug => 'NotPositive';

  @override
  bool operator ==(Object other) => other is NotPositive;

  @override
  int get hashCode => 1;
}

final class TooLong extends X509SerialNumberErrorKind {
  const TooLong();

  @override
  String get _debug => 'TooLong';

  @override
  bool operator ==(Object other) => other is TooLong;

  @override
  int get hashCode => 2;
}

/// A redacted failure at an offset local to the serial-number element.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, X509SerialNumberError>`.
final class X509SerialNumberError implements Exception {
  const X509SerialNumberError(this.kind, this.offset);

  factory X509SerialNumberError.structure(Asn1Exception error) =>
      X509SerialNumberError(
          Structure(error.kind, error.framingKind), error.offset);

  final X509SerialNumberErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509SerialNumberError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 serial number error ${kind._debug} at byte $offset';
}

/// One canonical positive nonzero RFC 5280 certificate serial number.
///
/// Both views borrow the decoded element (never copied), like the
/// reference's borrows.
final class X509SerialNumber {
  const X509SerialNumber._(
      {required this.encodedValue, required this.magnitude});

  /// The canonical DER INTEGER contents, including a required sign
  /// octet when the magnitude's high bit is set.
  final Uint8List encodedValue;

  /// The unsigned magnitude without a DER sign-protection octet.
  final Uint8List magnitude;

  /// The number of content octets counted by the RFC 5280 limit.
  int get encodedLen => encodedValue.length;

  @override
  bool operator ==(Object other) =>
      other is X509SerialNumber &&
      _bytesEqual(other.encodedValue, encodedValue) &&
      _bytesEqual(other.magnitude, magnitude);

  @override
  int get hashCode =>
      Object.hash(Object.hashAll(encodedValue), Object.hashAll(magnitude));

  @override
  String toString() =>
      'X509SerialNumber { encoded_len: ${encodedValue.length}, '
      'magnitude_len: ${magnitude.length} }';
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Decode one exact RFC 5280 certificate serial-number value.
X509SerialNumber decodeX509SerialNumber(Asn1Element element) {
  final valueOffset = element.header.length;
  final DerInteger integer;
  try {
    integer = decodeInteger(element);
  } on Asn1Exception catch (e) {
    throw X509SerialNumberError.structure(e);
  }
  final encodedValue = integer.signedBytes;

  if (integer.isNegative ||
      (encodedValue.length == 1 && encodedValue[0] == 0)) {
    throw X509SerialNumberError(const NotPositive(), valueOffset);
  }
  if (encodedValue.length > maxSerialNumberOctets) {
    throw X509SerialNumberError(
        const TooLong(), valueOffset + maxSerialNumberOctets);
  }

  // `decodeInteger` rejects empty contents (`emptyInteger`), so
  // `encodedValue` is non-empty here; no guard needed.
  final magnitude = encodedValue[0] == 0
      ? Uint8List.view(encodedValue.buffer, encodedValue.offsetInBytes + 1,
          encodedValue.length - 1)
      : encodedValue;
  return X509SerialNumber._(encodedValue: encodedValue, magnitude: magnitude);
}
