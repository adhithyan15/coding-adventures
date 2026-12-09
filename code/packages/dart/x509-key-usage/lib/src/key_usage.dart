/// Bounded RFC 5280 Key Usage values.
///
/// The Dart lane of the Rust `x509-key-usage` crate.
/// Recognizes and decodes only the Key Usage extension; grants
/// no certificate-role, certificate-path, trust-root, or
/// cryptographic authority.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';

/// RFC 5280 `id-ce-keyUsage` (`2.5.29.15`).
const keyUsageOid = <int>[2, 5, 29, 15];

const _definedBitCount = 9;

/// One defined RFC 5280 Key Usage bit.
enum KeyUsageBit {
  digitalSignature(1 << 0),
  contentCommitment(1 << 1),
  keyEncipherment(1 << 2),
  dataEncipherment(1 << 3),
  keyAgreement(1 << 4),
  keyCertSign(1 << 5),
  crlSign(1 << 6),
  encipherOnly(1 << 7),
  decipherOnly(1 << 8);

  const KeyUsageBit(this.value);

  /// The normalized mask bit for this usage.
  final int value;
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
sealed class KeyUsageErrorKind {
  const KeyUsageErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [KeyUsageError] rendering.
  String get _debug;
}

final class WrongExtensionId extends KeyUsageErrorKind {
  const WrongExtensionId();

  @override
  String get _debug => 'WrongExtensionId';

  @override
  bool operator ==(Object other) => other is WrongExtensionId;

  @override
  int get hashCode => 0;
}

final class Structure extends KeyUsageErrorKind {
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

final class InvalidBitString extends KeyUsageErrorKind {
  const InvalidBitString(this.kind, [this.framingKind]);

  final Asn1ErrorKind kind;
  final DerErrorKind? framingKind;

  @override
  String get _debug => 'InvalidBitString(${_asn1Debug(kind, framingKind)})';

  @override
  bool operator ==(Object other) =>
      other is InvalidBitString &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);
}

final class Empty extends KeyUsageErrorKind {
  const Empty();

  @override
  String get _debug => 'Empty';

  @override
  bool operator ==(Object other) => other is Empty;

  @override
  int get hashCode => 3;
}

final class UndefinedBit extends KeyUsageErrorKind {
  const UndefinedBit();

  @override
  String get _debug => 'UndefinedBit';

  @override
  bool operator ==(Object other) => other is UndefinedBit;

  @override
  int get hashCode => 4;
}

final class NonMinimalNamedBitString extends KeyUsageErrorKind {
  const NonMinimalNamedBitString();

  @override
  String get _debug => 'NonMinimalNamedBitString';

  @override
  bool operator ==(Object other) => other is NonMinimalNamedBitString;

  @override
  int get hashCode => 5;
}

/// A redacted failure at an offset local to the encapsulated value.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, KeyUsageError>`.
final class KeyUsageError implements Exception {
  const KeyUsageError(this.kind, this.offset);

  factory KeyUsageError.structure(Asn1Exception error) =>
      KeyUsageError(Structure(error.kind, error.framingKind), error.offset);

  factory KeyUsageError.bitString(Asn1Exception error) => KeyUsageError(
      InvalidBitString(error.kind, error.framingKind), error.offset);

  final KeyUsageErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is KeyUsageError && other.kind == kind && other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  @override
  String toString() => 'X.509 key usage error ${kind._debug} at byte $offset';
}

/// One validated RFC 5280 Key Usage value.
final class KeyUsage {
  const KeyUsage._(this._bits);

  final int _bits;

  /// Return whether one defined usage is asserted.
  bool contains(KeyUsageBit usage) => _bits & usage.value != 0;

  /// Return the normalized nine-bit mask, with RFC bit zero at bit zero.
  int get bits => _bits;

  @override
  bool operator ==(Object other) => other is KeyUsage && other._bits == _bits;

  @override
  int get hashCode => _bits;

  @override
  String toString() => 'KeyUsage { bits: $_bits }';
}

bool _namedBitIsSet(Uint8List bytes, int bit) =>
    bytes[bit ~/ 8] & (0x80 >> (bit % 8)) != 0;

/// Decode one generic extension as exact RFC 5280 Key Usage.
KeyUsage decodeKeyUsage(
  Asn1Decoder decoder,
  X509ExtensionValue extension,
) {
  final arcs = extension.extensionId.arcs;
  var matchesOid = arcs.length == keyUsageOid.length;
  if (matchesOid) {
    for (var index = 0; index < keyUsageOid.length; index++) {
      if (arcs[index] != BigInt.from(keyUsageOid[index])) {
        matchesOid = false;
        break;
      }
    }
  }
  if (!matchesOid) {
    throw const KeyUsageError(WrongExtensionId(), 0);
  }

  late final Asn1Element element;
  try {
    element = decoder.decodeExact(extension.extensionValue);
  } on Asn1Exception catch (error) {
    throw KeyUsageError.structure(error);
  }
  final valueOffset = element.header.length;
  late final DerBitString bitString;
  try {
    bitString = decodeBitString(element);
  } on Asn1Exception catch (error) {
    throw KeyUsageError.bitString(error);
  }
  final bytes = bitString.bytes;

  if (bitString.bitLength == 0) {
    throw KeyUsageError(const Empty(), valueOffset);
  }

  for (var bit = _definedBitCount; bit < bitString.bitLength; bit++) {
    if (_namedBitIsSet(bytes, bit)) {
      throw KeyUsageError(
        const UndefinedBit(),
        valueOffset + 1 + bit ~/ 8,
      );
    }
  }

  final lastBit = bitString.bitLength - 1;
  if (!_namedBitIsSet(bytes, lastBit)) {
    throw KeyUsageError(
      const NonMinimalNamedBitString(),
      valueOffset + 1 + lastBit ~/ 8,
    );
  }

  var bits = 0;
  final folded = bitString.bitLength < _definedBitCount
      ? bitString.bitLength
      : _definedBitCount;
  for (var bit = 0; bit < folded; bit++) {
    if (_namedBitIsSet(bytes, bit)) {
      bits |= 1 << bit;
    }
  }

  return KeyUsage._(bits);
}
