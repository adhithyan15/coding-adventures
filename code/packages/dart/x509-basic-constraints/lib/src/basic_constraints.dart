/// Bounded RFC 5280 Basic Constraints values.
///
/// The Dart lane of the Rust `x509-basic-constraints` crate.
/// Recognizes and decodes only the Basic Constraints
/// extension; grants no CA, certificate-path, trust-root, or
/// cryptographic authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

const _booleanTag = 1;

/// RFC 5280 `id-ce-basicConstraints` (`2.5.29.19`).
const basicConstraintsOid = <int>[2, 5, 29, 19];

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
sealed class BasicConstraintsErrorKind {
  const BasicConstraintsErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [BasicConstraintsError] rendering.
  String get _debug;
}

final class WrongExtensionId extends BasicConstraintsErrorKind {
  const WrongExtensionId();

  @override
  String get _debug => 'WrongExtensionId';

  @override
  bool operator ==(Object other) => other is WrongExtensionId;

  @override
  int get hashCode => 0;
}

final class Structure extends BasicConstraintsErrorKind {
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

final class InvalidCa extends BasicConstraintsErrorKind {
  const InvalidCa(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidCa(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidCa &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class EncodedDefaultCa extends BasicConstraintsErrorKind {
  const EncodedDefaultCa();

  @override
  String get _debug => 'EncodedDefaultCa';

  @override
  bool operator ==(Object other) => other is EncodedDefaultCa;

  @override
  int get hashCode => 3;
}

final class InvalidPathLen extends BasicConstraintsErrorKind {
  const InvalidPathLen(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidPathLen(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidPathLen &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class NegativePathLen extends BasicConstraintsErrorKind {
  const NegativePathLen();

  @override
  String get _debug => 'NegativePathLen';

  @override
  bool operator ==(Object other) => other is NegativePathLen;

  @override
  int get hashCode => 5;
}

final class PathLenWithoutCa extends BasicConstraintsErrorKind {
  const PathLenWithoutCa();

  @override
  String get _debug => 'PathLenWithoutCa';

  @override
  bool operator ==(Object other) => other is PathLenWithoutCa;

  @override
  int get hashCode => 6;
}

final class TrailingElement extends BasicConstraintsErrorKind {
  const TrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is TrailingElement;

  @override
  int get hashCode => 7;
}

/// A redacted failure at an offset local to the encapsulated value.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, BasicConstraintsError>`.
final class BasicConstraintsError implements Exception {
  const BasicConstraintsError(this.kind, this.offset);

  factory BasicConstraintsError.structure(Asn1Exception error) =>
      BasicConstraintsError(
          Structure(error.kind, error.framingKind), error.offset);

  factory BasicConstraintsError.childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return BasicConstraintsError(
        Structure(error.kind, error.framingKind), offset);
  }

  factory BasicConstraintsError.ca(
    Asn1Exception error,
    int childOffset,
  ) =>
      BasicConstraintsError(
          InvalidCa(error.kind, error.framingKind), childOffset + error.offset);

  factory BasicConstraintsError.pathLen(
    Asn1Exception error,
    int childOffset,
  ) =>
      BasicConstraintsError(InvalidPathLen(error.kind, error.framingKind),
          childOffset + error.offset);

  final BasicConstraintsErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is BasicConstraintsError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 basic constraints error ${kind._debug} at byte $offset';
}

/// One borrowed, validated RFC 5280 Basic Constraints value.
final class BasicConstraints {
  const BasicConstraints._({
    required this.isCa,
    required this.pathLenConstraint,
  });

  final bool isCa;
  final DerInteger? pathLenConstraint;

  @override
  bool operator ==(Object other) {
    if (other is! BasicConstraints) {
      return false;
    }
    if (other.isCa != isCa) {
      return false;
    }
    final ours = pathLenConstraint;
    final theirs = other.pathLenConstraint;
    if (ours == null || theirs == null) {
      return ours == null && theirs == null;
    }
    return _bytesEqual(ours.signedBytes, theirs.signedBytes);
  }

  @override
  int get hashCode => Object.hash(
      isCa,
      pathLenConstraint == null
          ? null
          : Object.hashAll(pathLenConstraint!.signedBytes));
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

/// Decode one generic extension as exact RFC 5280 Basic Constraints.
BasicConstraints decodeBasicConstraints(
  Asn1Decoder decoder,
  X509ExtensionValue extension,
) {
  final arcs = extension.extensionId.arcs;
  var matchesOid = arcs.length == basicConstraintsOid.length;
  if (matchesOid) {
    for (var index = 0; index < basicConstraintsOid.length; index++) {
      if (arcs[index] != BigInt.from(basicConstraintsOid[index])) {
        matchesOid = false;
        break;
      }
    }
  }
  if (!matchesOid) {
    throw const BasicConstraintsError(WrongExtensionId(), 0);
  }

  late final Asn1Element root;
  try {
    root = decoder.decodeExact(extension.extensionValue);
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.structure(error);
  }
  return _decodeValue(decoder, root);
}

BasicConstraints _decodeValue(Asn1Decoder decoder, Asn1Element root) {
  final valueOffset = root.header.length;
  final valueLength = root.value.length;
  late final Asn1Cursor fields;
  try {
    fields = decoder.sequence(root);
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.structure(error);
  }

  final firstOffset = valueOffset + valueLength - fields.remaining.length;
  if (fields.remaining.isEmpty) {
    return const BasicConstraints._(isCa: false, pathLenConstraint: null);
  }
  late final Asn1Element first;
  try {
    // A non-empty DER cursor always yields one element (the
    // reference `expect`s here); a null would throw, like the
    // reference panic.
    first = fields.read(decoder)!;
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.childStructure(error, valueOffset, firstOffset);
  }

  if (first.tag.number != _booleanTag) {
    _validatePathLen(first, firstOffset);
    throw BasicConstraintsError(const PathLenWithoutCa(), firstOffset);
  }

  late final bool isCa;
  try {
    isCa = decodeBoolean(first);
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.ca(error, firstOffset);
  }
  if (!isCa) {
    throw BasicConstraintsError(const EncodedDefaultCa(), firstOffset);
  }

  final pathOffset = valueOffset + valueLength - fields.remaining.length;
  late final DerInteger? pathLenConstraint;
  try {
    final element = fields.read(decoder);
    pathLenConstraint =
        element == null ? null : _validatePathLen(element, pathOffset);
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.childStructure(error, valueOffset, pathOffset);
  }

  final trailingOffset = valueOffset + valueLength - fields.remaining.length;
  late final bool hasTrailing;
  try {
    hasTrailing = fields.read(decoder) != null;
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.childStructure(
        error, valueOffset, trailingOffset);
  }
  if (hasTrailing) {
    throw BasicConstraintsError(const TrailingElement(), trailingOffset);
  }

  return BasicConstraints._(
    isCa: isCa,
    pathLenConstraint: pathLenConstraint,
  );
}

DerInteger _validatePathLen(Asn1Element element, int offset) {
  late final DerInteger integer;
  try {
    integer = decodeInteger(element);
  } on Asn1Exception catch (error) {
    throw BasicConstraintsError.pathLen(error, offset);
  }
  if (integer.isNegative) {
    throw BasicConstraintsError(
      const NegativePathLen(),
      offset + element.header.length,
    );
  }
  return integer;
}
