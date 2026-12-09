/// Generic RFC 5280 AlgorithmIdentifier values.
///
/// The Dart lane of the Rust `x509-algorithm-identifier` crate.
/// Decodes only the generic OID-plus-optional-parameters
/// container; deliberately owns no algorithm registry or
/// cryptographic authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;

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
sealed class X509AlgorithmIdentifierErrorKind {
  const X509AlgorithmIdentifierErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509AlgorithmIdentifierError] rendering.
  String get _debug;
}

final class Structure extends X509AlgorithmIdentifierErrorKind {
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

final class MissingAlgorithm extends X509AlgorithmIdentifierErrorKind {
  const MissingAlgorithm();

  @override
  String get _debug => 'MissingAlgorithm';

  @override
  bool operator ==(Object other) => other is MissingAlgorithm;

  @override
  int get hashCode => 1;
}

final class InvalidAlgorithm extends X509AlgorithmIdentifierErrorKind {
  const InvalidAlgorithm(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidAlgorithm(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidAlgorithm &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class TrailingElement extends X509AlgorithmIdentifierErrorKind {
  const TrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is TrailingElement;

  @override
  int get hashCode => 3;
}

/// A redacted failure at a byte offset local to the AlgorithmIdentifier.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, X509AlgorithmIdentifierError>`.
final class X509AlgorithmIdentifierError implements Exception {
  const X509AlgorithmIdentifierError(this.kind, this.offset);

  factory X509AlgorithmIdentifierError.structure(Asn1Exception error) =>
      X509AlgorithmIdentifierError(
          Structure(error.kind, error.framingKind), error.offset);

  factory X509AlgorithmIdentifierError.childStructure(
      Asn1Exception error, int valueOffset, int childOffset) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return X509AlgorithmIdentifierError(
        Structure(error.kind, error.framingKind), offset);
  }

  factory X509AlgorithmIdentifierError.algorithm(
      Asn1Exception error, int childOffset) {
    return X509AlgorithmIdentifierError(
        InvalidAlgorithm(error.kind, error.framingKind),
        childOffset + error.offset);
  }

  final X509AlgorithmIdentifierErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509AlgorithmIdentifierError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 algorithm identifier error ${kind._debug} at byte $offset';
}

/// One borrowed generic RFC 5280 algorithm identifier.
final class X509AlgorithmIdentifier {
  const X509AlgorithmIdentifier._(
      {required this.algorithm, required this.parameters});

  final ObjectIdentifier algorithm;
  final Asn1Element? parameters;

  @override
  bool operator ==(Object other) =>
      other is X509AlgorithmIdentifier &&
      _arcsEqual(other.algorithm.arcs, algorithm.arcs) &&
      _elementsEqual(other.parameters, parameters);

  @override
  int get hashCode => Object.hash(Object.hashAll(algorithm.arcs),
      parameters == null ? null : Object.hashAll(parameters!.encoded));
}

bool _arcsEqual(List<BigInt> a, List<BigInt> b) {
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

bool _elementsEqual(Asn1Element? a, Asn1Element? b) {
  if (a == null || b == null) {
    return a == null && b == null;
  }
  return _bytesEqual(a.encoded, b.encoded);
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

int _childOffset(int valueOffset, int valueLength, int remainingLength) =>
    valueOffset + (valueLength - remainingLength);

/// Decode one generic RFC 5280 `AlgorithmIdentifier` sequence.
X509AlgorithmIdentifier decodeX509AlgorithmIdentifier(
    Asn1Decoder decoder, Asn1Element element) {
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  final Asn1Cursor fields;
  try {
    fields = decoder.sequence(element);
  } on Asn1Exception catch (e) {
    throw X509AlgorithmIdentifierError.structure(e);
  }

  final algorithmOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? algorithmElement;
  try {
    algorithmElement = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509AlgorithmIdentifierError.childStructure(
        e, valueOffset, algorithmOffset);
  }
  if (algorithmElement == null) {
    throw X509AlgorithmIdentifierError(
        const MissingAlgorithm(), algorithmOffset);
  }
  final ObjectIdentifier algorithm;
  try {
    algorithm = decodeObjectIdentifier(algorithmElement, decoder.limits);
  } on Asn1Exception catch (e) {
    throw X509AlgorithmIdentifierError.algorithm(e, algorithmOffset);
  }

  final parametersOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? parameters;
  try {
    parameters = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509AlgorithmIdentifierError.childStructure(
        e, valueOffset, parametersOffset);
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? trailing;
  try {
    trailing = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509AlgorithmIdentifierError.childStructure(
        e, valueOffset, trailingOffset);
  }
  if (trailing != null) {
    throw X509AlgorithmIdentifierError(const TrailingElement(), trailingOffset);
  }
  return X509AlgorithmIdentifier._(
    algorithm: algorithm,
    parameters: parameters,
  );
}
