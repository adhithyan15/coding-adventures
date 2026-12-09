/// RFC 5280 certificate versions.
///
/// The Dart lane of the Rust `x509-certificate-version` crate.
/// Decodes only the optional explicit certificate-version
/// wrapper; owns neither the surrounding certificate schema nor
/// version-dependent field policy.
library;

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;

/// One RFC 5280 certificate version.
enum X509CertificateVersion {
  /// The default when the version field is absent.
  v1,
  v2,
  v3;

  /// The default when the version field is absent (the
  /// reference's `Default` impl).
  static const X509CertificateVersion defaultVersion =
      X509CertificateVersion.v1;

  /// The ASN.1 integer assigned by RFC 5280.
  int get asU8 => switch (this) {
        X509CertificateVersion.v1 => 0,
        X509CertificateVersion.v2 => 1,
        X509CertificateVersion.v3 => 2,
      };
}

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` name is the Rust `{:?}` variant with a lowercase
/// initial (`unexpectedTag` vs `UnexpectedTag`), verified against
/// both enums.
String _rustVariant(String dartName) =>
    dartName[0].toUpperCase() + dartName.substring(1);

/// The Rust `{:?}` of an ASN.1 kind (with the framing payload).
String _asn1Debug(Asn1ErrorKind kind, DerErrorKind? framingKind) {
  final inner = _rustVariant(kind.name);
  if (kind != Asn1ErrorKind.framing || framingKind == null) {
    return inner;
  }
  return '$inner(${_rustVariant(framingKind.name)})';
}

/// Stable failure categories. No category retains source bytes.
sealed class X509CertificateVersionErrorKind {
  const X509CertificateVersionErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509CertificateVersionError] rendering.
  String get _debug;
}

final class Structure extends X509CertificateVersionErrorKind {
  const Structure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is Structure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class InvalidInteger extends X509CertificateVersionErrorKind {
  const InvalidInteger(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidInteger(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidInteger &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class ExplicitDefault extends X509CertificateVersionErrorKind {
  const ExplicitDefault();

  @override
  String get _debug => 'ExplicitDefault';

  @override
  bool operator ==(Object other) => other is ExplicitDefault;

  @override
  int get hashCode => 2;
}

final class UnsupportedVersion extends X509CertificateVersionErrorKind {
  const UnsupportedVersion();

  @override
  String get _debug => 'UnsupportedVersion';

  @override
  bool operator ==(Object other) => other is UnsupportedVersion;

  @override
  int get hashCode => 3;
}

/// A redacted failure at an offset local to the explicit wrapper.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, X509CertificateVersionError>`.
final class X509CertificateVersionError implements Exception {
  const X509CertificateVersionError(this.kind, this.offset);

  factory X509CertificateVersionError.wrapper(
      Asn1Exception error, int valueOffset) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : error.offset;
    return X509CertificateVersionError(
        Structure(error.kind, error.framingKind), offset);
  }

  factory X509CertificateVersionError.integer(
      Asn1Exception error, int childOffset) {
    return X509CertificateVersionError(
        InvalidInteger(error.kind, error.framingKind),
        childOffset + error.offset);
  }

  final X509CertificateVersionErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509CertificateVersionError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 certificate version error ${kind._debug} at byte $offset';
}

/// Decode one present `[0] EXPLICIT Version` field.
///
/// An absent field is not passed to this function and defaults to
/// [X509CertificateVersion.v1]. DER requires that default value to
/// be omitted, so an explicitly encoded `v1` is rejected.
X509CertificateVersion decodeExplicitX509CertificateVersion(
    Asn1Decoder decoder, Asn1Element element) {
  final valueOffset = element.header.length;
  final Asn1Element child;
  try {
    child = decoder.explicit(element, 0);
  } on Asn1Exception catch (e) {
    throw X509CertificateVersionError.wrapper(e, valueOffset);
  }
  final childOffset = valueOffset;
  final DerInteger integer;
  try {
    integer = decodeInteger(child);
  } on Asn1Exception catch (e) {
    throw X509CertificateVersionError.integer(e, childOffset);
  }
  final integerOffset = childOffset + child.header.length;
  final BigInt value;
  try {
    value = integer.toU64();
  } on Asn1Exception catch (e) {
    throw X509CertificateVersionError.integer(e, childOffset);
  }

  if (value == BigInt.zero) {
    throw X509CertificateVersionError(const ExplicitDefault(), integerOffset);
  }
  if (value == BigInt.one) {
    return X509CertificateVersion.v2;
  }
  if (value == BigInt.two) {
    return X509CertificateVersion.v3;
  }
  throw X509CertificateVersionError(const UnsupportedVersion(), integerOffset);
}
