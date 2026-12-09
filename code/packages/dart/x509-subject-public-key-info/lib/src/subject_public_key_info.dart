/// Generic RFC 5280 SubjectPublicKeyInfo values.
///
/// The Dart lane of the Rust `x509-subject-public-key-info`
/// crate. Composes only the generic algorithm-plus-key-bit-
/// string container; deliberately owns no algorithm registry
/// or cryptographic authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart';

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

/// The Rust `{:?}` of a wrapped algorithm-identifier kind.
String _algorithmDebug(X509AlgorithmIdentifierErrorKind kind) => switch (kind) {
      Structure(:final kind, :final framingKind) =>
        'Structure(${_asn1Debug(kind, framingKind)})',
      // The dependency's bare `MissingAlgorithm` (ours is prefixed).
      MissingAlgorithm() => 'MissingAlgorithm',
      InvalidAlgorithm(:final kind, :final framingKind) =>
        'InvalidAlgorithm(${_asn1Debug(kind, framingKind)})',
      TrailingElement() => 'TrailingElement',
    };

/// Stable failure categories. No category retains source bytes.
sealed class X509SubjectPublicKeyInfoErrorKind {
  const X509SubjectPublicKeyInfoErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509SubjectPublicKeyInfoError] rendering.
  String get _debug;
}

final class SpkiStructure extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is SpkiStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class SpkiMissingAlgorithm extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiMissingAlgorithm();

  @override
  String get _debug => 'MissingAlgorithm';

  @override
  bool operator ==(Object other) => other is SpkiMissingAlgorithm;

  @override
  int get hashCode => 1;
}

final class SpkiInvalidAlgorithm extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiInvalidAlgorithm(this.kind);

  final X509AlgorithmIdentifierErrorKind kind;

  @override
  String get _debug => 'InvalidAlgorithm(${_algorithmDebug(kind)})';

  @override
  bool operator ==(Object other) =>
      other is SpkiInvalidAlgorithm && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;
}

final class SpkiMissingSubjectPublicKey
    extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiMissingSubjectPublicKey();

  @override
  String get _debug => 'MissingSubjectPublicKey';

  @override
  bool operator ==(Object other) => other is SpkiMissingSubjectPublicKey;

  @override
  int get hashCode => 3;
}

final class SpkiInvalidSubjectPublicKey
    extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiInvalidSubjectPublicKey(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug =>
      'InvalidSubjectPublicKey(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is SpkiInvalidSubjectPublicKey &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class SpkiTrailingElement extends X509SubjectPublicKeyInfoErrorKind {
  const SpkiTrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is SpkiTrailingElement;

  @override
  int get hashCode => 5;
}

/// A redacted failure at a byte offset local to the
/// SubjectPublicKeyInfo.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, X509SubjectPublicKeyInfoError>`.
final class X509SubjectPublicKeyInfoError implements Exception {
  const X509SubjectPublicKeyInfoError(this.kind, this.offset);

  factory X509SubjectPublicKeyInfoError.structure(Asn1Exception error) =>
      X509SubjectPublicKeyInfoError(
        SpkiStructure(error.kind, error.framingKind),
        error.offset,
      );

  factory X509SubjectPublicKeyInfoError.childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return X509SubjectPublicKeyInfoError(
      SpkiStructure(error.kind, error.framingKind),
      offset,
    );
  }

  factory X509SubjectPublicKeyInfoError.algorithm(
    X509AlgorithmIdentifierError error,
    int childOffset,
  ) =>
      X509SubjectPublicKeyInfoError(
        SpkiInvalidAlgorithm(error.kind),
        childOffset + error.offset,
      );

  factory X509SubjectPublicKeyInfoError.subjectPublicKey(
    Asn1Exception error,
    int childOffset,
  ) =>
      X509SubjectPublicKeyInfoError(
        SpkiInvalidSubjectPublicKey(error.kind, error.framingKind),
        childOffset + error.offset,
      );

  final X509SubjectPublicKeyInfoErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509SubjectPublicKeyInfoError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'X.509 subject public key info error ${kind._debug} at byte $offset';
}

/// One borrowed generic RFC 5280 subject public key information value.
final class X509SubjectPublicKeyInfo {
  const X509SubjectPublicKeyInfo._({
    required this.contents,
    required this.algorithm,
    required this.subjectPublicKey,
  });

  /// The canonical DER contents of the sequence without its
  /// outer tag and length.
  final Uint8List contents;

  /// The decoded algorithm identifier.
  final X509AlgorithmIdentifier algorithm;

  /// The decoded subject public key bit string.
  final DerBitString subjectPublicKey;

  @override
  bool operator ==(Object other) =>
      other is X509SubjectPublicKeyInfo &&
      _bytesEqual(other.contents, contents) &&
      other.algorithm == algorithm &&
      _bitStringsEqual(other.subjectPublicKey, subjectPublicKey);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(contents),
        algorithm,
        Object.hash(
          Object.hashAll(subjectPublicKey.bytes),
          subjectPublicKey.unusedBits,
        ),
      );
}

bool _bitStringsEqual(DerBitString a, DerBitString b) =>
    a.unusedBits == b.unusedBits &&
    a.bitLength == b.bitLength &&
    _bytesEqual(a.bytes, b.bytes);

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

/// Decode one generic RFC 5280 `SubjectPublicKeyInfo` sequence.
X509SubjectPublicKeyInfo decodeX509SubjectPublicKeyInfo(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final contents = element.value;
  final valueOffset = element.header.length;
  final valueLength = element.value.length;
  final Asn1Cursor fields;
  try {
    fields = decoder.sequence(element);
  } on Asn1Exception catch (e) {
    throw X509SubjectPublicKeyInfoError.structure(e);
  }

  final algorithmOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? algorithmElement;
  try {
    algorithmElement = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509SubjectPublicKeyInfoError.childStructure(
      e,
      valueOffset,
      algorithmOffset,
    );
  }
  if (algorithmElement == null) {
    throw X509SubjectPublicKeyInfoError(
      const SpkiMissingAlgorithm(),
      algorithmOffset,
    );
  }
  final X509AlgorithmIdentifier algorithm;
  try {
    algorithm = decodeX509AlgorithmIdentifier(decoder, algorithmElement);
  } on X509AlgorithmIdentifierError catch (e) {
    throw X509SubjectPublicKeyInfoError.algorithm(e, algorithmOffset);
  }

  final subjectPublicKeyOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? subjectPublicKeyElement;
  try {
    subjectPublicKeyElement = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509SubjectPublicKeyInfoError.childStructure(
      e,
      valueOffset,
      subjectPublicKeyOffset,
    );
  }
  if (subjectPublicKeyElement == null) {
    throw X509SubjectPublicKeyInfoError(
      const SpkiMissingSubjectPublicKey(),
      subjectPublicKeyOffset,
    );
  }
  final DerBitString subjectPublicKey;
  try {
    subjectPublicKey = decodeBitString(subjectPublicKeyElement);
  } on Asn1Exception catch (e) {
    throw X509SubjectPublicKeyInfoError.subjectPublicKey(
      e,
      subjectPublicKeyOffset,
    );
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? trailing;
  try {
    trailing = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw X509SubjectPublicKeyInfoError.childStructure(
      e,
      valueOffset,
      trailingOffset,
    );
  }
  if (trailing != null) {
    throw X509SubjectPublicKeyInfoError(
      const SpkiTrailingElement(),
      trailingOffset,
    );
  }

  return X509SubjectPublicKeyInfo._(
    contents: contents,
    algorithm: algorithm,
    subjectPublicKey: subjectPublicKey,
  );
}
