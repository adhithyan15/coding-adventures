/// Bounded X.509 RSA public keys.
///
/// The Dart lane of the Rust `x509-rsa-public-key` crate. A
/// generic `SubjectPublicKeyInfo` says only that an
/// algorithm identifier and a BIT STRING were well formed;
/// this library adds the deliberately narrower RSA boundary
/// (identifier plus canonical PKCS #1 payload) without
/// allocating or acquiring any signing, verification, trust,
/// TLS, clock, or network authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';

/// RFC 3279 `rsaEncryption` (`1.2.840.113549.1.1.1`).
const List<int> rsaEncryptionOid = [1, 2, 840, 113549, 1, 1, 1];

final BigInt _u64Max = BigInt.parse('18446744073709551615');

final List<BigInt> _rsaEncryptionArcs = [
  for (final arc in rsaEncryptionOid) BigInt.from(arc)
];

/// Capitalize the first letter: every Dart `Asn1ErrorKind` /
/// `DerErrorKind` name is the Rust `{:?}` variant with a lowercase
/// initial, verified against both enums.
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

/// Stable caller-policy construction failures. No category retains policy.
enum RsaPublicKeyPolicyDefinitionErrorKind {
  zeroMinimumModulusBits,
  invertedModulusBitRange,
  emptyAllowedPublicExponents,
  invalidAllowedPublicExponent,
  duplicateAllowedPublicExponent;

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug => switch (this) {
        RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits =>
          'ZeroMinimumModulusBits',
        RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange =>
          'InvertedModulusBitRange',
        RsaPublicKeyPolicyDefinitionErrorKind.emptyAllowedPublicExponents =>
          'EmptyAllowedPublicExponents',
        RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent =>
          'InvalidAllowedPublicExponent',
        RsaPublicKeyPolicyDefinitionErrorKind.duplicateAllowedPublicExponent =>
          'DuplicateAllowedPublicExponent',
      };
}

/// A redacted invalid-policy error.
final class RsaPublicKeyPolicyDefinitionError implements Exception {
  const RsaPublicKeyPolicyDefinitionError(this.kind);

  final RsaPublicKeyPolicyDefinitionErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPublicKeyPolicyDefinitionError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA public-key policy definition error ${kind._debug}';
}

/// One caller-supplied, validated RSA public-key strength policy.
///
/// The exponent allowlist is pinned by copying: policy
/// validation must not be invalidated by later caller
/// mutation (the borrowed reference slice cannot change under
/// the borrow checker, and the copy restores that guarantee).
final class RsaPublicKeyPolicy {
  const RsaPublicKeyPolicy._(
    this._minimumModulusBits,
    this._maximumModulusBits,
    this._allowedPublicExponents,
  );

  factory RsaPublicKeyPolicy(
    int minimumModulusBits,
    int maximumModulusBits,
    List<BigInt> allowedPublicExponents,
  ) {
    if (minimumModulusBits == 0) {
      throw const RsaPublicKeyPolicyDefinitionError(
        RsaPublicKeyPolicyDefinitionErrorKind.zeroMinimumModulusBits,
      );
    }
    if (minimumModulusBits > maximumModulusBits) {
      throw const RsaPublicKeyPolicyDefinitionError(
        RsaPublicKeyPolicyDefinitionErrorKind.invertedModulusBitRange,
      );
    }
    if (allowedPublicExponents.isEmpty) {
      throw const RsaPublicKeyPolicyDefinitionError(
        RsaPublicKeyPolicyDefinitionErrorKind.emptyAllowedPublicExponents,
      );
    }
    for (var index = 0; index < allowedPublicExponents.length; index++) {
      final exponent = allowedPublicExponents[index];
      // Odd exponents of at least 3 that fit the reference
      // `u64`; anything else is an invalid entry.
      if (exponent < BigInt.from(3) || exponent.isEven || exponent > _u64Max) {
        throw const RsaPublicKeyPolicyDefinitionError(
          RsaPublicKeyPolicyDefinitionErrorKind.invalidAllowedPublicExponent,
        );
      }
      if (allowedPublicExponents.sublist(0, index).contains(exponent)) {
        throw const RsaPublicKeyPolicyDefinitionError(
          RsaPublicKeyPolicyDefinitionErrorKind.duplicateAllowedPublicExponent,
        );
      }
    }
    return RsaPublicKeyPolicy._(
      minimumModulusBits,
      maximumModulusBits,
      List.of(allowedPublicExponents),
    );
  }

  final int _minimumModulusBits;
  final int _maximumModulusBits;
  final List<BigInt> _allowedPublicExponents;

  int get minimumModulusBits => _minimumModulusBits;

  int get maximumModulusBits => _maximumModulusBits;

  List<BigInt> get allowedPublicExponents =>
      List.unmodifiable(_allowedPublicExponents);

  bool _permitsModulusBits(int bits) =>
      _minimumModulusBits <= bits && bits <= _maximumModulusBits;

  bool _permitsPublicExponent(BigInt exponent) =>
      _allowedPublicExponents.contains(exponent);

  @override
  bool operator ==(Object other) =>
      other is RsaPublicKeyPolicy &&
      other._minimumModulusBits == _minimumModulusBits &&
      other._maximumModulusBits == _maximumModulusBits &&
      _bigIntsEqual(other._allowedPublicExponents, _allowedPublicExponents);

  @override
  int get hashCode => Object.hash(
        _minimumModulusBits,
        _maximumModulusBits,
        Object.hashAll(_allowedPublicExponents),
      );

  @override
  String toString() =>
      'RsaPublicKeyPolicy { minimum_modulus_bits: $_minimumModulusBits, '
      'maximum_modulus_bits: $_maximumModulusBits, '
      'allowed_public_exponents: $_allowedPublicExponents }';
}

bool _bigIntsEqual(List<BigInt> a, List<BigInt> b) {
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

/// Stable key failure categories. No category retains source or policy bytes.
sealed class RsaPublicKeyErrorKind {
  const RsaPublicKeyErrorKind();

  /// The reference `{:?}` spelling, for the byte-exact
  /// [RsaPublicKeyError] rendering.
  String get _debug;
}

final class WrongAlgorithm extends RsaPublicKeyErrorKind {
  const WrongAlgorithm();

  @override
  String get _debug => 'WrongAlgorithm';

  @override
  bool operator ==(Object other) => other is WrongAlgorithm;

  @override
  int get hashCode => 0;
}

final class MissingAlgorithmParameters extends RsaPublicKeyErrorKind {
  const MissingAlgorithmParameters();

  @override
  String get _debug => 'MissingAlgorithmParameters';

  @override
  bool operator ==(Object other) => other is MissingAlgorithmParameters;

  @override
  int get hashCode => 1;
}

final class InvalidAlgorithmParameters extends RsaPublicKeyErrorKind {
  const InvalidAlgorithmParameters(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug =>
      'InvalidAlgorithmParameters(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidAlgorithmParameters &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class EmptySubjectPublicKey extends RsaPublicKeyErrorKind {
  const EmptySubjectPublicKey();

  @override
  String get _debug => 'EmptySubjectPublicKey';

  @override
  bool operator ==(Object other) => other is EmptySubjectPublicKey;

  @override
  int get hashCode => 3;
}

final class NonByteAlignedSubjectPublicKey extends RsaPublicKeyErrorKind {
  const NonByteAlignedSubjectPublicKey();

  @override
  String get _debug => 'NonByteAlignedSubjectPublicKey';

  @override
  bool operator ==(Object other) => other is NonByteAlignedSubjectPublicKey;

  @override
  int get hashCode => 4;
}

final class RsaStructure extends RsaPublicKeyErrorKind {
  const RsaStructure(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'Structure(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is RsaStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class MissingModulus extends RsaPublicKeyErrorKind {
  const MissingModulus();

  @override
  String get _debug => 'MissingModulus';

  @override
  bool operator ==(Object other) => other is MissingModulus;

  @override
  int get hashCode => 6;
}

final class InvalidModulus extends RsaPublicKeyErrorKind {
  const InvalidModulus(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidModulus(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidModulus &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class NonPositiveModulus extends RsaPublicKeyErrorKind {
  const NonPositiveModulus();

  @override
  String get _debug => 'NonPositiveModulus';

  @override
  bool operator ==(Object other) => other is NonPositiveModulus;

  @override
  int get hashCode => 8;
}

final class EvenModulus extends RsaPublicKeyErrorKind {
  const EvenModulus();

  @override
  String get _debug => 'EvenModulus';

  @override
  bool operator ==(Object other) => other is EvenModulus;

  @override
  int get hashCode => 9;
}

final class ModulusBitLengthOverflow extends RsaPublicKeyErrorKind {
  const ModulusBitLengthOverflow();

  @override
  String get _debug => 'ModulusBitLengthOverflow';

  @override
  bool operator ==(Object other) => other is ModulusBitLengthOverflow;

  @override
  int get hashCode => 10;
}

final class ModulusBitLengthOutOfRange extends RsaPublicKeyErrorKind {
  const ModulusBitLengthOutOfRange();

  @override
  String get _debug => 'ModulusBitLengthOutOfRange';

  @override
  bool operator ==(Object other) => other is ModulusBitLengthOutOfRange;

  @override
  int get hashCode => 11;
}

final class MissingPublicExponent extends RsaPublicKeyErrorKind {
  const MissingPublicExponent();

  @override
  String get _debug => 'MissingPublicExponent';

  @override
  bool operator ==(Object other) => other is MissingPublicExponent;

  @override
  int get hashCode => 12;
}

final class InvalidPublicExponent extends RsaPublicKeyErrorKind {
  const InvalidPublicExponent(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug =>
      'InvalidPublicExponent(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidPublicExponent &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class PublicExponentTooSmall extends RsaPublicKeyErrorKind {
  const PublicExponentTooSmall();

  @override
  String get _debug => 'PublicExponentTooSmall';

  @override
  bool operator ==(Object other) => other is PublicExponentTooSmall;

  @override
  int get hashCode => 14;
}

final class EvenPublicExponent extends RsaPublicKeyErrorKind {
  const EvenPublicExponent();

  @override
  String get _debug => 'EvenPublicExponent';

  @override
  bool operator ==(Object other) => other is EvenPublicExponent;

  @override
  int get hashCode => 15;
}

final class PublicExponentNotLessThanModulus extends RsaPublicKeyErrorKind {
  const PublicExponentNotLessThanModulus();

  @override
  String get _debug => 'PublicExponentNotLessThanModulus';

  @override
  bool operator ==(Object other) => other is PublicExponentNotLessThanModulus;

  @override
  int get hashCode => 16;
}

final class PublicExponentNotAllowed extends RsaPublicKeyErrorKind {
  const PublicExponentNotAllowed();

  @override
  String get _debug => 'PublicExponentNotAllowed';

  @override
  bool operator ==(Object other) => other is PublicExponentNotAllowed;

  @override
  int get hashCode => 17;
}

final class RsaTrailingElement extends RsaPublicKeyErrorKind {
  const RsaTrailingElement();

  @override
  String get _debug => 'TrailingElement';

  @override
  bool operator ==(Object other) => other is RsaTrailingElement;

  @override
  int get hashCode => 18;
}

/// A redacted failure at an offset local to the nested PKCS #1 payload.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPublicKeyError>`.
final class RsaPublicKeyError implements Exception {
  const RsaPublicKeyError(this.kind, this.offset);

  factory RsaPublicKeyError.structure(Asn1Exception error) => RsaPublicKeyError(
        RsaStructure(error.kind, error.framingKind),
        error.offset,
      );

  factory RsaPublicKeyError.childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return RsaPublicKeyError(
      RsaStructure(error.kind, error.framingKind),
      offset,
    );
  }

  factory RsaPublicKeyError.modulus(Asn1Exception error, int childOffset) =>
      RsaPublicKeyError(
        InvalidModulus(error.kind, error.framingKind),
        childOffset + error.offset,
      );

  factory RsaPublicKeyError.publicExponent(
    Asn1Exception error,
    int childOffset,
  ) =>
      RsaPublicKeyError(
        InvalidPublicExponent(error.kind, error.framingKind),
        childOffset + error.offset,
      );

  final RsaPublicKeyErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is RsaPublicKeyError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() =>
      'RSA public-key error ${kind._debug} at payload byte $offset';
}

/// One borrowed RSA public key that passed structural and caller policy checks.
final class ValidatedRsaPublicKey {
  const ValidatedRsaPublicKey._({
    required this.modulus,
    required this.modulusBits,
    required this.publicExponent,
  });

  /// Normalized unsigned, big-endian modulus magnitude.
  final Uint8List modulus;

  final int modulusBits;
  final BigInt publicExponent;

  // The bit length is functionally determined by the
  // modulus bytes, so comparing bytes and exponent compares
  // the whole value.
  @override
  bool operator ==(Object other) =>
      other is ValidatedRsaPublicKey &&
      _bytesEqual(other.modulus, modulus) &&
      other.publicExponent == publicExponent;

  @override
  int get hashCode => Object.hash(
        Object.hashAll(modulus),
        modulusBits,
        publicExponent,
      );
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

int _unsignedBitLength(Uint8List magnitude) {
  // The reference `checked_*` chain cannot fail on 64-bit
  // targets (lengths are memory-bounded far below 2^61),
  // where the overflow arm is equally dead. `bitLength` is
  // exactly eight minus the leading-zero count, including
  // for zero.
  return (magnitude.length - 1) * 8 + magnitude[0].bitLength;
}

bool _exponentIsLessThanModulus(BigInt exponent, Uint8List modulus) {
  if (modulus.length > 8) {
    return true;
  }
  var modulusValue = BigInt.zero;
  for (final byte in modulus) {
    modulusValue = (modulusValue << 8) | BigInt.from(byte);
  }
  return exponent < modulusValue;
}

/// Validate one decoded SubjectPublicKeyInfo as an RSA public key.
///
/// A new decoder owns the nested PKCS #1 budget because the
/// generic SPKI was already decoded by a different schema
/// walk. The nested decoder never sees the containing
/// certificate or receives authority from it.
ValidatedRsaPublicKey validateRsaPublicKey(
  X509SubjectPublicKeyInfo subjectPublicKeyInfo,
  RsaPublicKeyPolicy policy,
  Asn1Limits limits,
) {
  final algorithm = subjectPublicKeyInfo.algorithm;
  if (!algorithm.algorithm.equals(_rsaEncryptionArcs)) {
    throw const RsaPublicKeyError(WrongAlgorithm(), 0);
  }
  final parameters = algorithm.parameters;
  if (parameters == null) {
    throw const RsaPublicKeyError(MissingAlgorithmParameters(), 0);
  }
  try {
    decodeNull(parameters);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError(
      InvalidAlgorithmParameters(e.kind, e.framingKind),
      0,
    );
  }

  final subjectPublicKey = subjectPublicKeyInfo.subjectPublicKey;
  if (subjectPublicKey.bytes.isEmpty) {
    throw const RsaPublicKeyError(EmptySubjectPublicKey(), 0);
  }
  if (subjectPublicKey.unusedBits != 0) {
    throw const RsaPublicKeyError(NonByteAlignedSubjectPublicKey(), 0);
  }

  final decoder = Asn1Decoder(limits);
  final Asn1Element root;
  try {
    root = decoder.decodeExact(subjectPublicKey.bytes);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.structure(e);
  }
  return _decodePkcs1PublicKey(decoder, root, policy);
}

ValidatedRsaPublicKey _decodePkcs1PublicKey(
  Asn1Decoder decoder,
  Asn1Element root,
  RsaPublicKeyPolicy policy,
) {
  final valueOffset = root.header.length;
  final valueLength = root.value.length;
  final Asn1Cursor fields;
  try {
    fields = decoder.sequence(root);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.structure(e);
  }

  final modulusOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? modulusElement;
  try {
    modulusElement = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.childStructure(e, valueOffset, modulusOffset);
  }
  if (modulusElement == null) {
    throw RsaPublicKeyError(
      const MissingModulus(),
      modulusOffset,
    );
  }
  final DerInteger modulusInteger;
  try {
    modulusInteger = decodeInteger(modulusElement);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.modulus(e, modulusOffset);
  }
  final modulus = _positiveMagnitude(modulusInteger);
  if (modulus == null) {
    throw RsaPublicKeyError(
      const NonPositiveModulus(),
      modulusOffset + modulusElement.header.length,
    );
  }
  // Nonempty: `_positiveMagnitude` only returns nonempty magnitudes.
  if (modulus.last.isEven) {
    throw RsaPublicKeyError(
      const EvenModulus(),
      modulusOffset + modulusElement.encoded.length - 1,
    );
  }
  final modulusBits = _unsignedBitLength(modulus);
  if (!policy._permitsModulusBits(modulusBits)) {
    throw RsaPublicKeyError(
      const ModulusBitLengthOutOfRange(),
      modulusOffset,
    );
  }

  final exponentOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? exponentElement;
  try {
    exponentElement = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.childStructure(e, valueOffset, exponentOffset);
  }
  if (exponentElement == null) {
    throw RsaPublicKeyError(
      const MissingPublicExponent(),
      exponentOffset,
    );
  }
  final DerInteger exponentInteger;
  try {
    exponentInteger = decodeInteger(exponentElement);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.publicExponent(e, exponentOffset);
  }
  final BigInt publicExponent;
  try {
    publicExponent = exponentInteger.toU64();
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.publicExponent(e, exponentOffset);
  }
  if (publicExponent < BigInt.from(3)) {
    throw RsaPublicKeyError(
      const PublicExponentTooSmall(),
      exponentOffset,
    );
  }
  if (publicExponent.isEven) {
    throw RsaPublicKeyError(
      const EvenPublicExponent(),
      exponentOffset,
    );
  }
  if (!_exponentIsLessThanModulus(publicExponent, modulus)) {
    throw RsaPublicKeyError(
      const PublicExponentNotLessThanModulus(),
      exponentOffset,
    );
  }
  if (!policy._permitsPublicExponent(publicExponent)) {
    throw RsaPublicKeyError(
      const PublicExponentNotAllowed(),
      exponentOffset,
    );
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final Asn1Element? trailing;
  try {
    trailing = fields.read(decoder);
  } on Asn1Exception catch (e) {
    throw RsaPublicKeyError.childStructure(e, valueOffset, trailingOffset);
  }
  if (trailing != null) {
    throw RsaPublicKeyError(
      const RsaTrailingElement(),
      trailingOffset,
    );
  }

  return ValidatedRsaPublicKey._(
    modulus: modulus,
    modulusBits: modulusBits,
    publicExponent: publicExponent,
  );
}

Uint8List? _positiveMagnitude(DerInteger integer) {
  if (integer.isNegative) {
    return null;
  }
  final signed = integer.signedBytes;
  final magnitude = signed[0] == 0 ? Uint8List.sublistView(signed, 1) : signed;
  // The decoder proves minimal encoding, so a nonempty
  // stripped magnitude always holds a nonzero byte.
  if (magnitude.isEmpty) {
    return null;
  }
  return magnitude;
}
