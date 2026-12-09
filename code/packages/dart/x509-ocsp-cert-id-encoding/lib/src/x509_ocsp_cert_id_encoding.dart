library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free RFC 6960 OCSP `CertID` encoding.
//
// This package validates exact caller-owned algorithm and
// serial-number DER, then frames those bytes with caller-owned
// issuer hashes as one `CertID`. It owns no hash selection,
// hashing, certificate binding, issuer authority, revocation,
// request, transport, or network authority.
//
// Fidelity notes: failures throw [X509OcspCertIdEncodingError]
// (the reference returns `Result`; Dart has no `Result`, and
// the sibling lanes throw their error types too). Borrowed
// bytes become snapshots: validation copies every caller
// slice, accessors copy on read, and encoding copies the span
// (the reference borrows all of these for the wrapper's whole
// lifetime, which forbids caller-side mutation — copies are
// observably identical). Length arithmetic is direct: the
// reference `checked_add` chains can only fail past 2^64,
// while caller slices are bounded by memory, so
// [EncodingLengthOverflow] is a provably unreachable defensive
// arm (kept for API completeness, pinned by construction).

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart'
    as alg_id;
import 'package:coding_adventures_x509_serial_number/x509_serial_number.dart'
    as serial;

/// Stable identifier-encoding failures retaining no caller bytes or lengths.
sealed class X509OcspCertIdEncodingErrorKind {
  const X509OcspCertIdEncodingErrorKind();

  /// The algorithm input is not one complete canonical DER element.
  factory X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
    Asn1ErrorKind kind, [
    DerErrorKind? framingKind,
  ]) =>
      EncodingAlgorithmIdentifierFraming(kind, framingKind);

  /// The element is not a structurally valid `AlgorithmIdentifier`.
  factory X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(
    alg_id.X509AlgorithmIdentifierErrorKind kind,
  ) =>
      EncodingInvalidAlgorithmIdentifier(kind);

  /// The serial input is not one complete canonical DER element.
  factory X509OcspCertIdEncodingErrorKind.serialNumberFraming(
    Asn1ErrorKind kind, [
    DerErrorKind? framingKind,
  ]) =>
      EncodingSerialNumberFraming(kind, framingKind);

  /// The element is not a positive bounded RFC 5280 serial number.
  factory X509OcspCertIdEncodingErrorKind.invalidSerialNumber(
    serial.X509SerialNumberErrorKind kind,
  ) =>
      EncodingInvalidSerialNumber(kind);

  /// A complete encoded length cannot be represented by this platform.
  static const lengthOverflow = EncodingLengthOverflow();

  /// Caller-owned output cannot hold the complete identifier.
  static const outputTooSmall = EncodingOutputTooSmall();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The algorithm input is not one complete canonical DER element.
final class EncodingAlgorithmIdentifierFraming
    extends X509OcspCertIdEncodingErrorKind {
  const EncodingAlgorithmIdentifierFraming(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is EncodingAlgorithmIdentifierFraming &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName =>
      'AlgorithmIdentifierFraming(${_asn1Debug(kind, framingKind)})';
}

/// The element is not a structurally valid `AlgorithmIdentifier`.
final class EncodingInvalidAlgorithmIdentifier
    extends X509OcspCertIdEncodingErrorKind {
  const EncodingInvalidAlgorithmIdentifier(this.kind);

  /// The wrapped algorithm-identifier failure category.
  final alg_id.X509AlgorithmIdentifierErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is EncodingInvalidAlgorithmIdentifier && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InvalidAlgorithmIdentifier(${_algIdDebug(kind)})';
}

/// The serial input is not one complete canonical DER element.
final class EncodingSerialNumberFraming
    extends X509OcspCertIdEncodingErrorKind {
  const EncodingSerialNumberFraming(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is EncodingSerialNumberFraming &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName =>
      'SerialNumberFraming(${_asn1Debug(kind, framingKind)})';
}

/// The element is not a positive bounded RFC 5280 serial number.
final class EncodingInvalidSerialNumber
    extends X509OcspCertIdEncodingErrorKind {
  const EncodingInvalidSerialNumber(this.kind);

  /// The wrapped serial-number failure category.
  final serial.X509SerialNumberErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is EncodingInvalidSerialNumber && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InvalidSerialNumber(${_serialDebug(kind)})';
}

/// A complete encoded length cannot be represented by this platform.
final class EncodingLengthOverflow extends X509OcspCertIdEncodingErrorKind {
  const EncodingLengthOverflow();

  @override
  bool operator ==(Object other) => other is EncodingLengthOverflow;

  @override
  int get hashCode => 4;

  @override
  String get debugName => 'LengthOverflow';
}

/// Caller-owned output cannot hold the complete identifier.
final class EncodingOutputTooSmall extends X509OcspCertIdEncodingErrorKind {
  const EncodingOutputTooSmall();

  @override
  bool operator ==(Object other) => other is EncodingOutputTooSmall;

  @override
  int get hashCode => 5;

  @override
  String get debugName => 'OutputTooSmall';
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

/// A redacted OCSP identifier-encoding failure.
final class X509OcspCertIdEncodingError implements Exception {
  const X509OcspCertIdEncodingError._(this._kind);

  final X509OcspCertIdEncodingErrorKind _kind;

  /// Return the stable payload-free failure category.
  X509OcspCertIdEncodingErrorKind get kind => _kind;

  @override
  bool operator ==(Object other) =>
      other is X509OcspCertIdEncodingError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;

  /// The reference `{:?}` spelling.
  String get debugName =>
      'X509OcspCertIdEncodingError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'X.509 OCSP CertID encoding error ${_kind.debugName}';
}

/// Exact canonical inputs admitted for one OCSP `CertID` encoding.
final class ValidatedX509OcspCertIdFields {
  const ValidatedX509OcspCertIdFields._(
    this._algorithmIdentifierDer,
    this._algorithmIdentifier,
    this._issuerNameHash,
    this._issuerKeyHash,
    this._serialNumberDer,
    this._serialNumber,
    this._contentsLen,
    this._encodedLen,
  );

  final Uint8List _algorithmIdentifierDer;
  final alg_id.X509AlgorithmIdentifier _algorithmIdentifier;
  final Uint8List _issuerNameHash;
  final Uint8List _issuerKeyHash;
  final Uint8List _serialNumberDer;
  final serial.X509SerialNumber _serialNumber;
  final int _contentsLen;
  final int _encodedLen;

  /// Return the exact canonical `AlgorithmIdentifier` DER.
  Uint8List get algorithmIdentifierDer =>
      Uint8List.fromList(_algorithmIdentifierDer);

  /// Return the structurally decoded algorithm identifier.
  alg_id.X509AlgorithmIdentifier get algorithmIdentifier =>
      _algorithmIdentifier;

  /// Return the exact caller-owned issuer-name hash bytes.
  Uint8List get issuerNameHash => Uint8List.fromList(_issuerNameHash);

  /// Return the exact caller-owned issuer-key hash bytes.
  Uint8List get issuerKeyHash => Uint8List.fromList(_issuerKeyHash);

  /// Return the exact canonical serial-number INTEGER DER.
  Uint8List get serialNumberDer => Uint8List.fromList(_serialNumberDer);

  /// Return the validated positive serial number.
  serial.X509SerialNumber get serialNumber => _serialNumber;

  /// Return the exact output length required for this identifier.
  int get encodedLen => _encodedLen;

  /// Byte-exact with the reference's manual `Debug` (probed).
  @override
  String toString() => 'ValidatedX509OcspCertIdFields';
}

/// Validate exact caller inputs and preflight one complete `CertID` length.
///
/// One decoder shares the caller-owned depth, element, length,
/// and OID-arc budgets across both DER inputs. Hash bytes
/// remain uninterpreted. Throws [X509OcspCertIdEncodingError]
/// on refusal.
ValidatedX509OcspCertIdFields validateX509OcspCertIdFields(
  Uint8List algorithmIdentifierDer,
  Uint8List issuerNameHash,
  Uint8List issuerKeyHash,
  Uint8List serialNumberDer,
  Asn1Limits limits,
) {
  final decoder = Asn1Decoder(limits);
  final Asn1Element algorithmElement;
  try {
    algorithmElement = decoder.decodeExact(algorithmIdentifierDer);
  } on Asn1Exception catch (error) {
    throw X509OcspCertIdEncodingError._(
      X509OcspCertIdEncodingErrorKind.algorithmIdentifierFraming(
        error.kind,
        error.framingKind,
      ),
    );
  }
  final alg_id.X509AlgorithmIdentifier algorithmIdentifier;
  try {
    algorithmIdentifier = alg_id.decodeX509AlgorithmIdentifier(
      decoder,
      algorithmElement,
    );
  } on alg_id.X509AlgorithmIdentifierError catch (error) {
    throw X509OcspCertIdEncodingError._(
      X509OcspCertIdEncodingErrorKind.invalidAlgorithmIdentifier(error.kind),
    );
  }

  final Asn1Element serialElement;
  try {
    serialElement = decoder.decodeExact(serialNumberDer);
  } on Asn1Exception catch (error) {
    throw X509OcspCertIdEncodingError._(
      X509OcspCertIdEncodingErrorKind.serialNumberFraming(
        error.kind,
        error.framingKind,
      ),
    );
  }
  final serial.X509SerialNumber serialNumber;
  try {
    serialNumber = serial.decodeX509SerialNumber(serialElement);
  } on serial.X509SerialNumberError catch (error) {
    throw X509OcspCertIdEncodingError._(
      X509OcspCertIdEncodingErrorKind.invalidSerialNumber(error.kind),
    );
  }

  // Proof: every length derives from caller slices bounded by
  // memory (far below 2^63), so the reference `checked_add`
  // chains cannot fail and plain arithmetic is exact here.
  final nameHashLen = _tlvEncodedLen(issuerNameHash.length);
  final keyHashLen = _tlvEncodedLen(issuerKeyHash.length);
  final contentsLen = algorithmIdentifierDer.length +
      nameHashLen +
      keyHashLen +
      serialNumberDer.length;
  final encodedLen = _tlvEncodedLen(contentsLen);

  return ValidatedX509OcspCertIdFields._(
    Uint8List.fromList(algorithmIdentifierDer),
    algorithmIdentifier,
    Uint8List.fromList(issuerNameHash),
    Uint8List.fromList(issuerKeyHash),
    Uint8List.fromList(serialNumberDer),
    serialNumber,
    contentsLen,
    encodedLen,
  );
}

/// One encoded `CertID` bound to its exact validated caller inputs.
final class EncodedX509OcspCertId {
  const EncodedX509OcspCertId._(this._fields, this._encoded);

  final ValidatedX509OcspCertIdFields _fields;
  final Uint8List _encoded;

  /// Return the exact validated fields encoded by this value.
  ValidatedX509OcspCertIdFields get fields => _fields;

  /// Return the complete canonical DER `CertID`.
  Uint8List get encoded => Uint8List.fromList(_encoded);

  /// Byte-exact with the reference's manual `Debug` (probed).
  @override
  String toString() => 'EncodedX509OcspCertId';
}

/// Encode one exact RFC 6960 `CertID` into caller-owned output.
///
/// Every nested length and complete output capacity was
/// preflighted during validation. An undersized output is
/// rejected before any byte changes, and extra capacity
/// remains untouched. Throws [X509OcspCertIdEncodingError] on
/// refusal.
EncodedX509OcspCertId encodeX509OcspCertId(
  ValidatedX509OcspCertIdFields fields,
  Uint8List output,
) {
  if (output.length < fields._encodedLen) {
    throw const X509OcspCertIdEncodingError._(
      X509OcspCertIdEncodingErrorKind.outputTooSmall,
    );
  }

  var offset = 0;
  offset = _writeHeader(output, offset, 0x30, fields._contentsLen);
  offset = _copyBytes(output, offset, fields._algorithmIdentifierDer);
  offset = _writeHeader(output, offset, 0x04, fields._issuerNameHash.length);
  offset = _copyBytes(output, offset, fields._issuerNameHash);
  offset = _writeHeader(output, offset, 0x04, fields._issuerKeyHash.length);
  offset = _copyBytes(output, offset, fields._issuerKeyHash);
  offset = _copyBytes(output, offset, fields._serialNumberDer);
  assert(offset == fields._encodedLen);

  return EncodedX509OcspCertId._(
    fields,
    Uint8List.fromList(output.sublist(0, offset)),
  );
}

int _tlvEncodedLen(int contentsLength) =>
    1 + _derLengthEncodedLen(contentsLength) + contentsLength;

int _derLengthEncodedLen(int length) {
  if (length <= 127) {
    return 1;
  } else {
    return 1 + ((length.bitLength + 7) ~/ 8);
  }
}

int _writeHeader(
  List<int> output,
  int offset,
  int tag,
  int contentsLength,
) {
  output[offset] = tag;
  offset += 1;
  return _writeDerLength(output, offset, contentsLength);
}

int _writeDerLength(List<int> output, int offset, int length) {
  if (length <= 127) {
    output[offset] = length;
    return offset + 1;
  }

  // Minimal big-endian bytes, matching the reference scan for
  // the first nonzero byte.
  final count = (length.bitLength + 7) ~/ 8;
  output[offset] = 0x80 | count;
  offset += 1;
  for (var i = count - 1; i >= 0; i--) {
    output[offset] = (length >> (8 * i)) & 0xff;
    offset += 1;
  }
  return offset;
}

int _copyBytes(List<int> output, int offset, List<int> bytes) {
  final end = offset + bytes.length;
  output.setRange(offset, end, bytes);
  return end;
}
