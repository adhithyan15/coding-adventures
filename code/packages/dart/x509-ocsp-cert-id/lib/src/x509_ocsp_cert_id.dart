library;

// SPDX-License-Identifier: Apache-2.0
//
// RFC 6960 OCSP certificate identifiers.
//
// An OCSP response names a certificate through four values: a hash algorithm,
// hashes of the issuer's name and public key, and the certificate serial
// number. This package decodes only that `CertID` container. It deliberately
// owns no hash registry, certificate binding, response signature, responder
// authorization, status, freshness, or transport authority.

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart'
    as alg_id;
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart'
    as serial;

/// Stable failure categories. No category retains identifier bytes.
sealed class X509OcspCertIdErrorKind {
  const X509OcspCertIdErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// ASN.1 structure decoding failed.
final class CertIdStructure extends X509OcspCertIdErrorKind {
  const CertIdStructure(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is CertIdStructure &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName => 'Structure(${_asn1Debug(kind, framingKind)})';
}

/// The hash algorithm field is missing.
final class MissingHashAlgorithm extends X509OcspCertIdErrorKind {
  const MissingHashAlgorithm();

  @override
  bool operator ==(Object other) => other is MissingHashAlgorithm;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'MissingHashAlgorithm';
}

/// The hash algorithm identifier is malformed.
final class InvalidHashAlgorithm extends X509OcspCertIdErrorKind {
  const InvalidHashAlgorithm(this.kind);

  /// The wrapped identifier failure category.
  final alg_id.X509AlgorithmIdentifierErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is InvalidHashAlgorithm && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InvalidHashAlgorithm(${_algIdDebug(kind)})';
}

/// The issuer-name hash field is missing.
final class MissingIssuerNameHash extends X509OcspCertIdErrorKind {
  const MissingIssuerNameHash();

  @override
  bool operator ==(Object other) => other is MissingIssuerNameHash;

  @override
  int get hashCode => 3;

  @override
  String get debugName => 'MissingIssuerNameHash';
}

/// The issuer-name hash is not a primitive OCTET STRING.
final class InvalidIssuerNameHash extends X509OcspCertIdErrorKind {
  const InvalidIssuerNameHash(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is InvalidIssuerNameHash &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName =>
      'InvalidIssuerNameHash(${_asn1Debug(kind, framingKind)})';
}

/// The issuer-key hash field is missing.
final class MissingIssuerKeyHash extends X509OcspCertIdErrorKind {
  const MissingIssuerKeyHash();

  @override
  bool operator ==(Object other) => other is MissingIssuerKeyHash;

  @override
  int get hashCode => 5;

  @override
  String get debugName => 'MissingIssuerKeyHash';
}

/// The issuer-key hash is not a primitive OCTET STRING.
final class InvalidIssuerKeyHash extends X509OcspCertIdErrorKind {
  const InvalidIssuerKeyHash(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is InvalidIssuerKeyHash &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName =>
      'InvalidIssuerKeyHash(${_asn1Debug(kind, framingKind)})';
}

/// The serial-number field is missing.
final class MissingSerialNumber extends X509OcspCertIdErrorKind {
  const MissingSerialNumber();

  @override
  bool operator ==(Object other) => other is MissingSerialNumber;

  @override
  int get hashCode => 7;

  @override
  String get debugName => 'MissingSerialNumber';
}

/// The serial number is malformed.
final class InvalidSerialNumber extends X509OcspCertIdErrorKind {
  const InvalidSerialNumber(this.kind);

  /// The wrapped serial-number failure category.
  final serial.X509SerialNumberErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is InvalidSerialNumber && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InvalidSerialNumber(${_serialDebug(kind)})';
}

/// A trailing fifth field follows the serial number.
final class TrailingElement extends X509OcspCertIdErrorKind {
  const TrailingElement();

  @override
  bool operator ==(Object other) => other is TrailingElement;

  @override
  int get hashCode => 9;

  @override
  String get debugName => 'TrailingElement';
}

/// A redacted failure at a byte offset local to the `CertID` element.
final class X509OcspCertIdError implements Exception {
  const X509OcspCertIdError._(this._kind, this._offset);

  final X509OcspCertIdErrorKind _kind;
  final int _offset;

  /// Return the stable, payload-free failure category.
  X509OcspCertIdErrorKind get kind => _kind;

  /// Return the failing byte offset relative to the `CertID` element.
  int get offset => _offset;

  @override
  bool operator ==(Object other) =>
      other is X509OcspCertIdError &&
      other._kind == _kind &&
      other._offset == _offset;

  @override
  int get hashCode => Object.hash(_kind, _offset);

  /// The reference `{:?}` spelling.
  String get debugName =>
      'X509OcspCertIdError { kind: ${_kind.debugName}, offset: $_offset }';

  /// The reference's `Display` rendering.
  @override
  String toString() =>
      'X.509 OCSP certificate identifier error ${_kind.debugName} at byte $_offset';
}

/// One borrowed, structurally valid RFC 6960 `CertID`.
///
/// The OCTET STRING lengths remain uninterpreted because their
/// required sizes depend on the later data-driven hash-algorithm
/// policy. Retaining bytes here is identity data, not proof that
/// they match any issuer or certificate.
final class X509OcspCertId {
  const X509OcspCertId._({
    required this.contents,
    required this.hashAlgorithm,
    required this.issuerNameHash,
    required this.issuerKeyHash,
    required this.serialNumber,
  });

  /// The canonical DER contents without the outer SEQUENCE framing.
  final Uint8List contents;

  /// The generic, structurally validated hash algorithm identifier.
  final alg_id.X509AlgorithmIdentifier hashAlgorithm;

  /// The exact issuer-name hash OCTET STRING contents.
  final Uint8List issuerNameHash;

  /// The exact issuer-key hash OCTET STRING contents.
  final Uint8List issuerKeyHash;

  /// The validated positive RFC 5280 certificate serial number.
  final serial.X509SerialNumber serialNumber;

  // Every field is a deterministic pure function of the
  // contents bytes (decoding is pure over successful parses),
  // so contents equality is exactly value equality; comparing
  // field by field would add uncoverable branches.
  @override
  bool operator ==(Object other) =>
      other is X509OcspCertId && _bytesEqual(other.contents, contents);

  @override
  int get hashCode => Object.hashAll(contents);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'X509OcspCertId { hash_algorithm: "validated AlgorithmIdentifier", '
      'issuer_name_hash_len: ${issuerNameHash.length}, '
      'issuer_key_hash_len: ${issuerKeyHash.length}, '
      'serial_number_len: ${serialNumber.encodedLen} }';
}

/// Decode one exact RFC 6960 `CertID` SEQUENCE.
///
/// The supplied decoder owns the shared DER depth, element,
/// length, and OID-arc budgets. Every nested decoder consumes
/// those same budgets.
X509OcspCertId decodeX509OcspCertId(
  Asn1Decoder decoder,
  Asn1Element element,
) {
  final contents = element.value;
  final valueOffset = element.header.length;
  final valueLength = contents.length;
  final Asn1Cursor fields;
  try {
    fields = decoder.sequence(element);
  } on Asn1Exception catch (error) {
    throw X509OcspCertIdError._(
      CertIdStructure(error.kind, error.framingKind),
      error.offset,
    );
  }

  X509OcspCertIdError childStructure(
    Asn1Exception error,
    int valueOffset,
    int childOffset,
  ) {
    final offset = error.kind == Asn1ErrorKind.framing
        ? valueOffset + error.offset
        : childOffset + error.offset;
    return X509OcspCertIdError._(
      CertIdStructure(error.kind, error.framingKind),
      offset,
    );
  }

  Asn1Element? readField() {
    try {
      return fields.read(decoder);
    } on Asn1Exception catch (error) {
      throw childStructure(
        error,
        valueOffset,
        _childOffset(valueOffset, valueLength, fields.remaining.length),
      );
    }
  }

  final hashAlgorithmOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final hashAlgorithmElement = readField();
  if (hashAlgorithmElement == null) {
    throw X509OcspCertIdError._(
      const MissingHashAlgorithm(),
      hashAlgorithmOffset,
    );
  }
  final alg_id.X509AlgorithmIdentifier hashAlgorithm;
  try {
    hashAlgorithm = alg_id.decodeX509AlgorithmIdentifier(
      decoder,
      hashAlgorithmElement,
    );
  } on alg_id.X509AlgorithmIdentifierError catch (error) {
    throw X509OcspCertIdError._(
      InvalidHashAlgorithm(error.kind),
      hashAlgorithmOffset + error.offset,
    );
  }

  final issuerNameHashOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final issuerNameHashElement = readField();
  if (issuerNameHashElement == null) {
    throw X509OcspCertIdError._(
      const MissingIssuerNameHash(),
      issuerNameHashOffset,
    );
  }
  final Uint8List issuerNameHash;
  try {
    issuerNameHash = decodeOctetString(issuerNameHashElement);
  } on Asn1Exception catch (error) {
    throw X509OcspCertIdError._(
      InvalidIssuerNameHash(error.kind, error.framingKind),
      issuerNameHashOffset + error.offset,
    );
  }

  final issuerKeyHashOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final issuerKeyHashElement = readField();
  if (issuerKeyHashElement == null) {
    throw X509OcspCertIdError._(
      const MissingIssuerKeyHash(),
      issuerKeyHashOffset,
    );
  }
  final Uint8List issuerKeyHash;
  try {
    issuerKeyHash = decodeOctetString(issuerKeyHashElement);
  } on Asn1Exception catch (error) {
    throw X509OcspCertIdError._(
      InvalidIssuerKeyHash(error.kind, error.framingKind),
      issuerKeyHashOffset + error.offset,
    );
  }

  final serialNumberOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  final serialNumberElement = readField();
  if (serialNumberElement == null) {
    throw X509OcspCertIdError._(
      const MissingSerialNumber(),
      serialNumberOffset,
    );
  }
  final serial.X509SerialNumber serialNumber;
  try {
    serialNumber = serial.decodeX509SerialNumber(serialNumberElement);
  } on serial.X509SerialNumberError catch (error) {
    throw X509OcspCertIdError._(
      InvalidSerialNumber(error.kind),
      serialNumberOffset + error.offset,
    );
  }

  final trailingOffset =
      _childOffset(valueOffset, valueLength, fields.remaining.length);
  if (readField() != null) {
    throw X509OcspCertIdError._(
      const TrailingElement(),
      trailingOffset,
    );
  }

  return X509OcspCertId._(
    contents: contents,
    hashAlgorithm: hashAlgorithm,
    issuerNameHash: issuerNameHash,
    issuerKeyHash: issuerKeyHash,
    serialNumber: serialNumber,
  );
}

int _childOffset(int valueOffset, int valueLength, int remainingLength) =>
    valueOffset + (valueLength - remainingLength);

bool _bytesEqual(Uint8List left, Uint8List right) {
  if (left.length != right.length) {
    return false;
  }
  for (var i = 0; i < left.length; i++) {
    if (left[i] != right[i]) {
      return false;
    }
  }
  return true;
}

/// Capitalize-first transcription shared by the ASN.1 and DER
/// spellings (the dependency lanes' own convention).
String _rustVariant(String dartName) =>
    dartName[0].toUpperCase() + dartName.substring(1);

String _asn1Debug(Asn1ErrorKind kind, DerErrorKind? framingKind) {
  final inner = _rustVariant(kind.name);
  if (kind != Asn1ErrorKind.framing || framingKind == null) {
    return inner;
  }
  return '$inner(${_rustVariant(framingKind.name)})';
}

String _algIdDebug(alg_id.X509AlgorithmIdentifierErrorKind kind) =>
    switch (kind) {
      alg_id.Structure(kind: final inner, framingKind: final framing) =>
        'Structure(${_asn1Debug(inner, framing)})',
      alg_id.MissingAlgorithm() => 'MissingAlgorithm',
      alg_id.InvalidAlgorithm(kind: final inner, framingKind: final framing) =>
        'InvalidAlgorithm(${_asn1Debug(inner, framing)})',
      alg_id.TrailingElement() => 'TrailingElement',
    };

String _serialDebug(serial.X509SerialNumberErrorKind kind) => switch (kind) {
      serial.Structure(kind: final inner, framingKind: final framing) =>
        'Structure(${_asn1Debug(inner, framing)})',
      serial.NotPositive() => 'NotPositive',
      serial.TooLong() => 'TooLong',
    };
