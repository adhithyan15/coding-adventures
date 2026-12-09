// SPDX-License-Identifier: Apache-2.0
//
// Bounded RFC 5280 distinguished names: the structural Name,
// RDN, and attribute layers. This library owns no
// DirectoryString normalization, semantic name comparison,
// certificate-path policy, or cryptographic authority.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;

/// Maximum number of relative distinguished names retained from one Name.
const int maxX509NameRdns = 32;

/// Maximum total number of attributes retained across all RDNs in one Name.
const int maxX509NameAttributes = 64;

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

/// Stable attribute failure categories. No category retains source bytes.
sealed class X509AttributeTypeAndValueErrorKind {
  const X509AttributeTypeAndValueErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509NameError] rendering.
  String get _debug;
}

final class AttributeStructure extends X509AttributeTypeAndValueErrorKind {
  const AttributeStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is AttributeStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class AttributeMissingType extends X509AttributeTypeAndValueErrorKind {
  const AttributeMissingType();

  @override
  String get _debug => 'MissingType';

  @override
  bool operator ==(Object other) => other is AttributeMissingType;

  @override
  int get hashCode => 0;
}

final class AttributeInvalidType extends X509AttributeTypeAndValueErrorKind {
  const AttributeInvalidType(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidType(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is AttributeInvalidType &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class AttributeMissingValue extends X509AttributeTypeAndValueErrorKind {
  const AttributeMissingValue();

  @override
  String get _debug => 'MissingValue';

  @override
  bool operator ==(Object other) => other is AttributeMissingValue;

  @override
  int get hashCode => 1;
}

final class AttributeTrailingElement
    extends X509AttributeTypeAndValueErrorKind {
  const AttributeTrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is AttributeTrailingElement;

  @override
  int get hashCode => 2;
}

/// Stable Name failure categories. No category retains source bytes.
sealed class X509NameErrorKind {
  const X509NameErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509NameError] rendering.
  String get _debug;
}

final class NameStructure extends X509NameErrorKind {
  const NameStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is NameStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class TooManyRelativeDistinguishedNames extends X509NameErrorKind {
  const TooManyRelativeDistinguishedNames();

  @override
  String get _debug => 'TooManyRelativeDistinguishedNames';

  @override
  bool operator ==(Object other) => other is TooManyRelativeDistinguishedNames;

  @override
  int get hashCode => 0;
}

final class EmptyRelativeDistinguishedName extends X509NameErrorKind {
  const EmptyRelativeDistinguishedName();

  @override
  String get _debug => 'EmptyRelativeDistinguishedName';

  @override
  bool operator ==(Object other) => other is EmptyRelativeDistinguishedName;

  @override
  int get hashCode => 1;
}

final class TooManyAttributes extends X509NameErrorKind {
  const TooManyAttributes();

  @override
  String get _debug => 'TooManyAttributes';

  @override
  bool operator ==(Object other) => other is TooManyAttributes;

  @override
  int get hashCode => 2;
}

final class UnsortedRelativeDistinguishedName extends X509NameErrorKind {
  const UnsortedRelativeDistinguishedName();

  @override
  String get _debug => 'UnsortedRelativeDistinguishedName';

  @override
  bool operator ==(Object other) => other is UnsortedRelativeDistinguishedName;

  @override
  int get hashCode => 3;
}

final class InvalidAttribute extends X509NameErrorKind {
  const InvalidAttribute(this.kind);

  final X509AttributeTypeAndValueErrorKind kind;

  @override
  String get _debug => 'InvalidAttribute(${kind._debug})';

  @override
  bool operator ==(Object other) =>
      other is InvalidAttribute && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

/// A redacted failure at a byte offset local to the Name.
final class X509NameError implements Exception {
  const X509NameError(this.kind, this.offset);

  final X509NameErrorKind kind;
  final int offset;

  static X509NameError _structure(Asn1Exception error) => X509NameError(
        NameStructure(error.kind, error.framingKind),
        error.offset,
      );

  static X509NameError _childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return X509NameError(
      NameStructure(error.kind, error.framingKind),
      base + error.offset,
    );
  }

  static X509NameError _rdnChildStructure(
    Asn1Exception error,
    int rdnOffset,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return X509NameError(
      NameStructure(error.kind, error.framingKind),
      rdnOffset + base + error.offset,
    );
  }

  static X509NameError _attribute(
    _AttributeError error,
    int attributeOffset,
  ) =>
      X509NameError(
        InvalidAttribute(error.kind),
        attributeOffset + error.offset,
      );

  @override
  bool operator ==(Object other) =>
      other is X509NameError && other.kind == kind && other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() => 'X.509 Name error ${kind._debug} at byte $offset';
}

/// One borrowed generic RFC 5280 `AttributeTypeAndValue`.
final class X509AttributeTypeAndValue {
  const X509AttributeTypeAndValue._({
    required this.attributeType,
    required this.value,
  });

  final ObjectIdentifier attributeType;
  final Asn1Element value;

  @override
  bool operator ==(Object other) =>
      other is X509AttributeTypeAndValue &&
      _bytesEqual(other.attributeType.encoded, attributeType.encoded) &&
      _sameElement(other.value, value);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(attributeType.encoded),
        Object.hashAll(value.encoded),
        value.depth,
      );

  // No toString: the reference's derived value-`Debug` nests OID
  // parse metadata and element framing, is unpinned by its own
  // suite, and leaks attribute bytes by design. Behavior is
  // verified through the accessors instead.
}

/// A borrowed view of one non-empty RDN in a decoded Name.
final class X509RelativeDistinguishedName {
  const X509RelativeDistinguishedName._(this._attributes);

  final List<X509AttributeTypeAndValue> _attributes;

  int get length => _attributes.length;

  bool get isEmpty => _attributes.isEmpty;

  X509AttributeTypeAndValue? get(int index) {
    if (index < 0 || index >= _attributes.length) {
      return null;
    }
    return _attributes[index];
  }

  Iterable<X509AttributeTypeAndValue> iter() => _attributes;

  @override
  bool operator ==(Object other) {
    if (other is! X509RelativeDistinguishedName) {
      return false;
    }
    if (other._attributes.length != _attributes.length) {
      return false;
    }
    for (var i = 0; i < _attributes.length; i++) {
      if (other._attributes[i] != _attributes[i]) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode => Object.hashAll(_attributes);

  // No toString: see [X509AttributeTypeAndValue].
}

/// One bounded, ordered, borrowed RFC 5280 Name.
final class X509Name {
  X509Name._({
    required this.encoded,
    required this.contents,
    required List<X509AttributeTypeAndValue> attributes,
    required List<int> rdnEnds,
  })  : _attributes = List.unmodifiable(attributes),
        _rdnEnds = List.unmodifiable(rdnEnds);

  /// The exact canonical DER encoding of the Name.
  final Uint8List encoded;

  /// The canonical DER contents without the outer tag and length.
  final Uint8List contents;

  final List<X509AttributeTypeAndValue> _attributes;
  final List<int> _rdnEnds;

  int get rdnCount => _rdnEnds.length;

  int get attributeCount => _attributes.length;

  bool get isEmpty => _rdnEnds.isEmpty;

  X509RelativeDistinguishedName? getRdn(int index) {
    if (index < 0 || index >= _rdnEnds.length) {
      return null;
    }
    final start = index == 0 ? 0 : _rdnEnds[index - 1];
    return X509RelativeDistinguishedName._(
        _attributes.sublist(start, _rdnEnds[index]));
  }

  Iterable<X509RelativeDistinguishedName> rdns() sync* {
    for (var index = 0; index < _rdnEnds.length; index++) {
      yield getRdn(index)!;
    }
  }

  // `encoded` and `contents` are deterministic re-encodings of
  // the attributes and splits (DER length framing is canonical,
  // so equal structures always carry equal bytes); comparing
  // them would add provably-dead arms. The partition is exact
  // without them.
  @override
  bool operator ==(Object other) {
    if (other is! X509Name) {
      return false;
    }
    return other._attributes.length == _attributes.length &&
        other._rdnEnds.length == _rdnEnds.length &&
        _attributesEqual(other._attributes, _attributes) &&
        _endsEqual(other._rdnEnds, _rdnEnds);
  }

  @override
  int get hashCode => Object.hash(
        Object.hashAll(_attributes),
        Object.hashAll(_rdnEnds),
      );

  // No toString: see [X509AttributeTypeAndValue].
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

/// Element equality mirroring the reference's derived `PartialEq`
/// over `(tag, encoded, header_len, depth)`: identical encoded
/// bytes deterministically re-parse to the identical tag and
/// header length, so encoded bytes plus depth are exactly the
/// same partition.
bool _sameElement(Asn1Element a, Asn1Element b) =>
    a.depth == b.depth && _bytesEqual(a.encoded, b.encoded);

bool _attributesEqual(
    List<X509AttributeTypeAndValue> a, List<X509AttributeTypeAndValue> b) {
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _endsEqual(List<int> a, List<int> b) {
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Whether `a` is lexicographically strictly greater than `b`.
///
/// Both inputs are complete DER elements here, so an equal
/// shared prefix implies equal total lengths (a complete length
/// field sits inside the shared prefix and decides the total):
/// the tail comparison is unreachable and spelled as `false`
/// with this proof instead of a dead arm.
bool _bytesGreaterThan(Uint8List a, Uint8List b) {
  final shared = a.length < b.length ? a.length : b.length;
  for (var i = 0; i < shared; i++) {
    if (a[i] > b[i]) {
      return true;
    }
    if (a[i] < b[i]) {
      return false;
    }
  }
  return false;
}

/// The private attribute-level failure (the reference keeps this
/// struct private while exporting its kind enum).
final class _AttributeError implements Exception {
  const _AttributeError(this.kind, this.offset);

  final X509AttributeTypeAndValueErrorKind kind;
  final int offset;

  static _AttributeError _structure(Asn1Exception error) => _AttributeError(
        AttributeStructure(error.kind, error.framingKind),
        error.offset,
      );

  static _AttributeError _childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final base =
        error.kind == Asn1ErrorKind.framing ? valueOffset : childOffset;
    return _AttributeError(
      AttributeStructure(error.kind, error.framingKind),
      base + error.offset,
    );
  }
}

/// Decode one exact RFC 5280 `Name` RDN sequence.
X509Name decodeX509Name(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final encoded = element.encoded;
  final contents = element.value;
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  late final Asn1Cursor rdns;
  try {
    rdns = decoder.sequence(element);
  } on Asn1Exception catch (error) {
    throw X509NameError._structure(error);
  }
  final attributes = <X509AttributeTypeAndValue>[];
  final rdnEnds = <int>[];

  while (rdns.remaining.isNotEmpty) {
    final rdnOffset =
        _childOffset(valueOffset, valueLength, rdns.remaining.length);
    late final Asn1Element rdn;
    try {
      // A non-empty DER cursor always yields one element (its
      // `read` returns null only on empty input, and malformed
      // input throws instead), mirroring the reference's
      // `.expect("a non-empty DER cursor must yield one element")`.
      rdn = rdns.read(decoder)!;
    } on Asn1Exception catch (error) {
      throw X509NameError._childStructure(error, valueOffset, rdnOffset);
    }

    if (rdnEnds.length == maxX509NameRdns) {
      throw X509NameError(const TooManyRelativeDistinguishedNames(), rdnOffset);
    }

    final rdnValueOffset = rdn.header.length;
    final rdnValueLength = rdn.value.length;
    late final Asn1Cursor members;
    try {
      members = decoder.set(rdn);
    } on Asn1Exception catch (error) {
      // The reference adds the RDN offset directly here, with no
      // framing/non-framing split.
      throw X509NameError(
        NameStructure(error.kind, error.framingKind),
        rdnOffset + error.offset,
      );
    }
    final firstAttribute = attributes.length;
    Uint8List? previousEncoding;

    while (members.remaining.isNotEmpty) {
      final attributeLocalOffset = _childOffset(
          rdnValueOffset, rdnValueLength, members.remaining.length);
      final attributeOffset = rdnOffset + attributeLocalOffset;
      late final Asn1Element attributeElement;
      try {
        attributeElement = members.read(decoder)!;
      } on Asn1Exception catch (error) {
        throw X509NameError._rdnChildStructure(
            error, rdnOffset, rdnValueOffset, attributeLocalOffset);
      }

      if (attributes.length == maxX509NameAttributes) {
        throw X509NameError(const TooManyAttributes(), attributeOffset);
      }
      final previous = previousEncoding;
      if (previous != null &&
          _bytesGreaterThan(previous, attributeElement.encoded)) {
        throw X509NameError(
            const UnsortedRelativeDistinguishedName(), attributeOffset);
      }

      late final X509AttributeTypeAndValue attribute;
      try {
        attribute = _decodeAttributeTypeAndValue(decoder, attributeElement);
      } on _AttributeError catch (error) {
        throw X509NameError._attribute(error, attributeOffset);
      }
      previousEncoding = attributeElement.encoded;
      attributes.add(attribute);
    }

    if (attributes.length == firstAttribute) {
      throw X509NameError(
          const EmptyRelativeDistinguishedName(), rdnOffset + rdnValueOffset);
    }

    rdnEnds.add(attributes.length);
  }

  return X509Name._(
    encoded: encoded,
    contents: contents,
    attributes: attributes,
    rdnEnds: rdnEnds,
  );
}

X509AttributeTypeAndValue _decodeAttributeTypeAndValue(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  late final Asn1Cursor fields;
  try {
    fields = decoder.sequence(element);
  } on Asn1Exception catch (error) {
    throw _AttributeError._structure(error);
  }

  final typeOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  late final Asn1Element typeElement;
  try {
    final read = fields.read(decoder);
    if (read == null) {
      throw _AttributeError(const AttributeMissingType(), typeOffset);
    }
    typeElement = read;
  } on Asn1Exception catch (error) {
    throw _AttributeError._childStructure(error, valueOffset, typeOffset);
  }
  late final ObjectIdentifier attributeType;
  try {
    attributeType = decodeObjectIdentifier(typeElement, decoder.limits);
  } on Asn1Exception catch (error) {
    throw _AttributeError(
      AttributeInvalidType(error.kind, error.framingKind),
      typeOffset + error.offset,
    );
  }

  final valueFieldOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  late final Asn1Element value;
  try {
    final read = fields.read(decoder);
    if (read == null) {
      throw _AttributeError(const AttributeMissingValue(), valueFieldOffset);
    }
    value = read;
  } on Asn1Exception catch (error) {
    throw _AttributeError._childStructure(error, valueOffset, valueFieldOffset);
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  try {
    if (fields.read(decoder) != null) {
      throw _AttributeError(const AttributeTrailingElement(), trailingOffset);
    }
  } on Asn1Exception catch (error) {
    throw _AttributeError._childStructure(error, valueOffset, trailingOffset);
  }

  return X509AttributeTypeAndValue._(
    attributeType: attributeType,
    value: value,
  );
}

int _childOffset(int valueOffset, int valueLength, int remainingLength) =>
    valueOffset + (valueLength - remainingLength);
