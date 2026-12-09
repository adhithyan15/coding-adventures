/// Bounded RFC 5280 Extended Key Usage values.
///
/// The Dart lane of the Rust `x509-extended-key-usage` crate.
/// Recognizes and decodes only the Extended Key Usage
/// extension; assigns no certificate purpose, certificate role,
/// certificate-path, trust-root, or cryptographic authority.
library;

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

/// RFC 5280 `id-ce-extKeyUsage` (`2.5.29.37`).
const extendedKeyUsageOid = <int>[2, 5, 29, 37];

/// Maximum number of purpose identifiers retained from one extension.
const maxExtendedKeyPurposes = 64;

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
sealed class ExtendedKeyUsageErrorKind {
  const ExtendedKeyUsageErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [ExtendedKeyUsageError] rendering.
  String get _debug;
}

final class WrongExtensionId extends ExtendedKeyUsageErrorKind {
  const WrongExtensionId();

  @override
  String get _debug => 'WrongExtensionId';

  @override
  bool operator ==(Object other) => other is WrongExtensionId;

  @override
  int get hashCode => 0;
}

final class Structure extends ExtendedKeyUsageErrorKind {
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

final class Empty extends ExtendedKeyUsageErrorKind {
  const Empty();

  @override
  String get _debug => 'Empty';

  @override
  bool operator ==(Object other) => other is Empty;

  @override
  int get hashCode => 2;
}

final class TooManyPurposes extends ExtendedKeyUsageErrorKind {
  const TooManyPurposes();

  @override
  String get _debug => 'TooManyPurposes';

  @override
  bool operator ==(Object other) => other is TooManyPurposes;

  @override
  int get hashCode => 3;
}

final class InvalidPurpose extends ExtendedKeyUsageErrorKind {
  const InvalidPurpose(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidPurpose(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidPurpose &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

/// A redacted failure at an offset local to the encapsulated value.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, ExtendedKeyUsageError>`.
final class ExtendedKeyUsageError implements Exception {
  const ExtendedKeyUsageError(this.kind, this.offset);

  factory ExtendedKeyUsageError.structure(Asn1Exception error) =>
      ExtendedKeyUsageError(
          Structure(error.kind, error.framingKind), error.offset);

  factory ExtendedKeyUsageError.childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return ExtendedKeyUsageError(
        Structure(error.kind, error.framingKind), offset);
  }

  factory ExtendedKeyUsageError.purpose(
    Asn1Exception error,
    int childOffset,
  ) =>
      ExtendedKeyUsageError(InvalidPurpose(error.kind, error.framingKind),
          childOffset + error.offset);

  final ExtendedKeyUsageErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is ExtendedKeyUsageError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 extended key usage error ${kind._debug} at byte $offset';
}

/// One bounded, ordered collection of key-purpose identifiers.
final class ExtendedKeyUsage {
  ExtendedKeyUsage._(List<ObjectIdentifier> purposes)
      : _purposes = List<ObjectIdentifier>.unmodifiable(purposes);

  final List<ObjectIdentifier> _purposes;

  int get length => _purposes.length;

  bool get isEmpty => _purposes.isEmpty;

  ObjectIdentifier? get(int index) =>
      index < 0 || index >= _purposes.length ? null : _purposes[index];

  Iterable<ObjectIdentifier> get purposes => _purposes;

  bool contains(List<int> purpose) =>
      _purposes.any((candidate) => candidate.equals(purpose.map(BigInt.from)));

  @override
  bool operator ==(Object other) {
    if (other is! ExtendedKeyUsage) {
      return false;
    }
    if (other._purposes.length != _purposes.length) {
      return false;
    }
    for (var index = 0; index < _purposes.length; index++) {
      if (!_purposes[index].equals(other._purposes[index].arcs)) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode =>
      Object.hashAll(_purposes.map((purpose) => Object.hashAll(purpose.arcs)));
}

/// Decode one generic extension as exact RFC 5280 Extended Key Usage.
ExtendedKeyUsage decodeExtendedKeyUsage(
  Asn1Decoder decoder,
  X509ExtensionValue extension,
) {
  final arcs = extension.extensionId.arcs;
  var matchesOid = arcs.length == extendedKeyUsageOid.length;
  if (matchesOid) {
    for (var index = 0; index < extendedKeyUsageOid.length; index++) {
      if (arcs[index] != BigInt.from(extendedKeyUsageOid[index])) {
        matchesOid = false;
        break;
      }
    }
  }
  if (!matchesOid) {
    throw const ExtendedKeyUsageError(WrongExtensionId(), 0);
  }

  late final Asn1Element root;
  try {
    root = decoder.decodeExact(extension.extensionValue);
  } on Asn1Exception catch (error) {
    throw ExtendedKeyUsageError.structure(error);
  }
  final valueOffset = root.header.length;
  final valueLength = root.value.length;
  late final Asn1Cursor children;
  try {
    children = decoder.sequence(root);
  } on Asn1Exception catch (error) {
    throw ExtendedKeyUsageError.structure(error);
  }
  final purposes = <ObjectIdentifier>[];

  while (children.remaining.isNotEmpty) {
    final childOffset = valueOffset + valueLength - children.remaining.length;
    late final Asn1Element child;
    try {
      // A non-empty DER cursor always yields one element (the
      // reference `expect`s here); a null would throw, like the
      // reference panic.
      child = children.read(decoder)!;
    } on Asn1Exception catch (error) {
      throw ExtendedKeyUsageError.childStructure(
          error, valueOffset, childOffset);
    }

    if (purposes.length == maxExtendedKeyPurposes) {
      throw ExtendedKeyUsageError(const TooManyPurposes(), childOffset);
    }

    try {
      purposes.add(decodeObjectIdentifier(child, decoder.limits));
    } on Asn1Exception catch (error) {
      throw ExtendedKeyUsageError.purpose(error, childOffset);
    }
  }

  if (purposes.isEmpty) {
    throw ExtendedKeyUsageError(const Empty(), valueOffset);
  }

  return ExtendedKeyUsage._(purposes);
}
