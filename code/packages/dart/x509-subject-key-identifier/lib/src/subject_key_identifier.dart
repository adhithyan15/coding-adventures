/// Bounded RFC 5280 Subject Key Identifier values.
///
/// The Dart lane of the Rust `x509-subject-key-identifier`
/// crate. Recognizes and decodes only the Subject Key
/// Identifier extension. It borrows one exact non-empty
/// identifier under a caller-owned byte ceiling and grants no
/// issuer, path, trust, or cryptographic authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

/// RFC 5280 `id-ce-subjectKeyIdentifier` (`2.5.29.14`).
const subjectKeyIdentifierOid = <int>[2, 5, 29, 14];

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

/// Stable policy-construction failures retaining no caller values.
sealed class SubjectKeyIdentifierPolicyErrorKind {
  const SubjectKeyIdentifierPolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [SubjectKeyIdentifierPolicyError] rendering.
  String get _debug;
}

final class ZeroMaximumIdentifierBytes
    extends SubjectKeyIdentifierPolicyErrorKind {
  const ZeroMaximumIdentifierBytes();

  @override
  String get _debug => 'ZeroMaximumIdentifierBytes';

  @override
  bool operator ==(Object other) => other is ZeroMaximumIdentifierBytes;

  @override
  int get hashCode => 0;
}

/// A redacted Subject Key Identifier policy-construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, SubjectKeyIdentifierPolicyError>`.
final class SubjectKeyIdentifierPolicyError implements Exception {
  const SubjectKeyIdentifierPolicyError(this.kind);

  /// Return the stable payload-free failure category.
  final SubjectKeyIdentifierPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is SubjectKeyIdentifierPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() =>
      'X.509 Subject Key Identifier policy error ${kind._debug}';
}

/// One validated caller-owned identifier-length ceiling.
final class SubjectKeyIdentifierPolicy {
  const SubjectKeyIdentifierPolicy._(this.maximumIdentifierBytes);

  /// Construct a nonzero maximum accepted identifier length.
  ///
  /// Non-positive ceilings (zero, like the reference, plus the
  /// negative values unrepresentable as the reference `usize`)
  /// throw [SubjectKeyIdentifierPolicyError].
  factory SubjectKeyIdentifierPolicy(int maximumIdentifierBytes) {
    if (maximumIdentifierBytes <= 0) {
      throw const SubjectKeyIdentifierPolicyError(ZeroMaximumIdentifierBytes());
    }
    return SubjectKeyIdentifierPolicy._(maximumIdentifierBytes);
  }

  /// Return the caller-selected maximum identifier length.
  final int maximumIdentifierBytes;

  @override
  bool operator ==(Object other) =>
      other is SubjectKeyIdentifierPolicy &&
      other.maximumIdentifierBytes == maximumIdentifierBytes;

  @override
  int get hashCode => maximumIdentifierBytes;
}

/// Stable decoding failures retaining no identifier bytes or lengths.
sealed class SubjectKeyIdentifierErrorKind {
  const SubjectKeyIdentifierErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [SubjectKeyIdentifierError] rendering.
  String get _debug;
}

final class WrongExtensionId extends SubjectKeyIdentifierErrorKind {
  const WrongExtensionId();

  @override
  String get _debug => 'WrongExtensionId';

  @override
  bool operator ==(Object other) => other is WrongExtensionId;

  @override
  int get hashCode => 0;
}

final class Structure extends SubjectKeyIdentifierErrorKind {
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

final class InvalidIdentifier extends SubjectKeyIdentifierErrorKind {
  const InvalidIdentifier(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidIdentifier(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidIdentifier &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class EmptyIdentifier extends SubjectKeyIdentifierErrorKind {
  const EmptyIdentifier();

  @override
  String get _debug => 'EmptyIdentifier';

  @override
  bool operator ==(Object other) => other is EmptyIdentifier;

  @override
  int get hashCode => 3;
}

final class IdentifierTooLong extends SubjectKeyIdentifierErrorKind {
  const IdentifierTooLong();

  @override
  String get _debug => 'IdentifierTooLong';

  @override
  bool operator ==(Object other) => other is IdentifierTooLong;

  @override
  int get hashCode => 4;
}

/// A redacted failure at an offset local to the encapsulated value.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, SubjectKeyIdentifierError>`.
final class SubjectKeyIdentifierError implements Exception {
  const SubjectKeyIdentifierError(this.kind, this.offset);

  factory SubjectKeyIdentifierError.structure(Asn1Exception error) =>
      SubjectKeyIdentifierError(
          Structure(error.kind, error.framingKind), error.offset);

  factory SubjectKeyIdentifierError.identifier(Asn1Exception error) =>
      SubjectKeyIdentifierError(
          InvalidIdentifier(error.kind, error.framingKind), error.offset);

  final SubjectKeyIdentifierErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is SubjectKeyIdentifierError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 Subject Key Identifier error ${kind._debug} at byte $offset';
}

/// One borrowed, validated RFC 5280 Subject Key Identifier value.
final class SubjectKeyIdentifier {
  SubjectKeyIdentifier._(Uint8List identifier)
      : _identifier = Uint8List.fromList(identifier);

  final Uint8List _identifier;

  /// Return the exact non-empty identifier octets.
  Uint8List get identifier => Uint8List.fromList(_identifier);

  @override
  bool operator ==(Object other) =>
      other is SubjectKeyIdentifier &&
      _bytesEqual(other._identifier, _identifier);

  @override
  int get hashCode => Object.hashAll(_identifier);
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// Decode one generic extension as exact RFC 5280 Subject Key Identifier.
SubjectKeyIdentifier decodeSubjectKeyIdentifier(
  Asn1Decoder decoder,
  X509ExtensionValue extension,
  SubjectKeyIdentifierPolicy policy,
) {
  final arcs = extension.extensionId.arcs;
  var matchesOid = arcs.length == subjectKeyIdentifierOid.length;
  if (matchesOid) {
    for (var index = 0; index < subjectKeyIdentifierOid.length; index++) {
      if (arcs[index] != BigInt.from(subjectKeyIdentifierOid[index])) {
        matchesOid = false;
        break;
      }
    }
  }
  if (!matchesOid) {
    throw const SubjectKeyIdentifierError(WrongExtensionId(), 0);
  }

  late final Asn1Element element;
  try {
    element = decoder.decodeExact(extension.extensionValue);
  } on Asn1Exception catch (error) {
    throw SubjectKeyIdentifierError.structure(error);
  }
  final valueOffset = element.header.length;
  late final Uint8List identifier;
  try {
    identifier = decodeOctetString(element);
  } on Asn1Exception catch (error) {
    throw SubjectKeyIdentifierError.identifier(error);
  }
  if (identifier.isEmpty) {
    throw SubjectKeyIdentifierError(const EmptyIdentifier(), valueOffset);
  }
  if (identifier.length > policy.maximumIdentifierBytes) {
    throw SubjectKeyIdentifierError(const IdentifierTooLong(), valueOffset);
  }

  return SubjectKeyIdentifier._(identifier);
}
