library;

// SPDX-License-Identifier: Apache-2.0
//
// Minimal unsigned RFC 6960 OCSP request framing.
//
// This package validates one caller-supplied canonical
// `CertID` and wraps those exact bytes in the minimal
// unsigned, single-request `OCSPRequest` shape. It owns no
// hash selection, certificate binding, nonce, transport, or
// network authority.
//
// Fidelity notes: failures throw [X509OcspRequestError] (the
// reference returns `Result`; Dart has no `Result`, and the
// sibling lanes throw their error types too). Borrowed bytes
// become snapshots: [ValidatedX509OcspRequestCertId] copies
// the caller slice at validation, and
// [EncodedX509OcspRequest] copies the encoded span at encode
// time (the reference borrows both for the wrapper's whole
// lifetime, which forbids caller-side mutation — the copy is
// observably identical). Nested length arithmetic is direct:
// the reference `checked_add` chain can only fail past 2^64,
// while caller slices are bounded by memory, so
// [RequestLengthOverflow] is a provably unreachable defensive
// arm (kept in the kind hierarchy for API completeness, with
// its `Debug` pinned by direct construction).

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart';
import 'package:coding_adventures_x509_ocsp_cert_id/x509_ocsp_cert_id.dart';

/// Stable request-framing failures retaining no caller bytes or lengths.
sealed class X509OcspRequestErrorKind {
  const X509OcspRequestErrorKind();

  /// The complete caller input is not one canonical DER element.
  factory X509OcspRequestErrorKind.certIdFraming(
    Asn1ErrorKind kind, [
    DerErrorKind? framingKind,
  ]) =>
      RequestCertIdFraming(kind, framingKind);

  /// The canonical element is not a structurally valid OCSP `CertID`.
  factory X509OcspRequestErrorKind.invalidCertId(
    X509OcspCertIdErrorKind kind,
  ) =>
      RequestInvalidCertId(kind);

  /// A nested encoded length cannot be represented by this platform.
  static const lengthOverflow = RequestLengthOverflow();

  /// Caller-owned output cannot hold the complete request.
  static const outputTooSmall = RequestOutputTooSmall();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The complete caller input is not one canonical DER element.
final class RequestCertIdFraming extends X509OcspRequestErrorKind {
  const RequestCertIdFraming(this.kind, [this.framingKind]);

  /// The wrapped ASN.1 failure category.
  final Asn1ErrorKind kind;

  /// The wrapped DER framing failure, when any.
  final DerErrorKind? framingKind;

  @override
  bool operator ==(Object other) =>
      other is RequestCertIdFraming &&
      other.kind == kind &&
      other.framingKind == framingKind;

  @override
  int get hashCode => Object.hash(kind, framingKind);

  @override
  String get debugName => 'CertIdFraming(${_asn1Debug(kind, framingKind)})';
}

/// The canonical element is not a structurally valid OCSP `CertID`.
final class RequestInvalidCertId extends X509OcspRequestErrorKind {
  const RequestInvalidCertId(this.kind);

  /// The wrapped CertID failure category.
  final X509OcspCertIdErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RequestInvalidCertId && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InvalidCertId(${kind.debugName})';
}

/// A nested encoded length cannot be represented by this platform.
final class RequestLengthOverflow extends X509OcspRequestErrorKind {
  const RequestLengthOverflow();

  @override
  bool operator ==(Object other) => other is RequestLengthOverflow;

  @override
  int get hashCode => 2;

  @override
  String get debugName => 'LengthOverflow';
}

/// Caller-owned output cannot hold the complete request.
final class RequestOutputTooSmall extends X509OcspRequestErrorKind {
  const RequestOutputTooSmall();

  @override
  bool operator ==(Object other) => other is RequestOutputTooSmall;

  @override
  int get hashCode => 3;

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

/// A redacted OCSP request-framing failure.
final class X509OcspRequestError implements Exception {
  const X509OcspRequestError._(this._kind);

  final X509OcspRequestErrorKind _kind;

  /// Return the stable payload-free failure category.
  X509OcspRequestErrorKind get kind => _kind;

  @override
  bool operator ==(Object other) =>
      other is X509OcspRequestError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;

  /// The reference `{:?}` spelling.
  String get debugName => 'X509OcspRequestError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'X.509 OCSP request framing error ${_kind.debugName}';
}

/// One exact canonical `CertID` admitted for minimal OCSP request framing.
///
/// The value retains both the structural decode and exact
/// caller bytes. It proves no hash policy or certificate
/// binding.
final class ValidatedX509OcspRequestCertId {
  const ValidatedX509OcspRequestCertId._(
    this._encodedCertId,
    this._certId,
    this._lengths,
  );

  final Uint8List _encodedCertId;
  final X509OcspCertId _certId;
  final _RequestLengths _lengths;

  /// Return the exact canonical DER supplied by the caller.
  Uint8List get encodedCertId => Uint8List.fromList(_encodedCertId);

  /// Return the structurally decoded identifier.
  X509OcspCertId get certId => _certId;

  /// Return the exact output length required by the minimal request.
  int get encodedRequestLen => _lengths.ocspRequest;

  /// Byte-exact with the reference's manual `Debug` (probed).
  @override
  String toString() => 'ValidatedX509OcspRequestCertId';
}

class _RequestLengths {
  const _RequestLengths({
    required this.request,
    required this.requestList,
    required this.tbsRequest,
    required this.ocspRequest,
  });

  final int request;
  final int requestList;
  final int tbsRequest;
  final int ocspRequest;

  // Proof: each nesting adds 1 + length-of-length + 0 bytes to
  // a caller slice bounded by memory (far below 2^63), so the
  // reference `checked_add` chain cannot fail and plain
  // arithmetic is exact here.
  factory _RequestLengths.forCertId(int certIdLength) {
    final request = _sequenceEncodedLen(certIdLength);
    final requestList = _sequenceEncodedLen(request);
    final tbsRequest = _sequenceEncodedLen(requestList);
    final ocspRequest = _sequenceEncodedLen(tbsRequest);
    return _RequestLengths(
      request: request,
      requestList: requestList,
      tbsRequest: tbsRequest,
      ocspRequest: ocspRequest,
    );
  }
}

/// Validate one complete canonical OCSP `CertID` for request framing.
///
/// Caller-owned ASN.1 limits bound DER length, depth, element,
/// and OID work. Throws [X509OcspRequestError] on refusal.
ValidatedX509OcspRequestCertId validateX509OcspRequestCertId(
  Uint8List encodedCertId,
  Asn1Limits limits,
) {
  final decoder = Asn1Decoder(limits);
  final Asn1Element element;
  try {
    element = decoder.decodeExact(encodedCertId);
  } on Asn1Exception catch (error) {
    throw X509OcspRequestError._(
      X509OcspRequestErrorKind.certIdFraming(error.kind, error.framingKind),
    );
  }
  final X509OcspCertId certId;
  try {
    certId = decodeX509OcspCertId(decoder, element);
  } on X509OcspCertIdError catch (error) {
    throw X509OcspRequestError._(
      X509OcspRequestErrorKind.invalidCertId(error.kind),
    );
  }
  return ValidatedX509OcspRequestCertId._(
    Uint8List.fromList(encodedCertId),
    certId,
    _RequestLengths.forCertId(encodedCertId.length),
  );
}

/// One encoded minimal unsigned OCSP request bound to its exact identifier.
final class EncodedX509OcspRequest {
  const EncodedX509OcspRequest._(this._certId, this._encoded);

  final ValidatedX509OcspRequestCertId _certId;
  final Uint8List _encoded;

  /// Return the exact validated identifier wrapped by this request.
  ValidatedX509OcspRequestCertId get certId => _certId;

  /// Return the complete encoded request.
  Uint8List get encoded => Uint8List.fromList(_encoded);

  /// Byte-exact with the reference's manual `Debug` (probed).
  @override
  String toString() => 'EncodedX509OcspRequest';
}

/// Encode the minimal unsigned RFC 6960 request containing one exact `CertID`.
///
/// The default version, requestor name, all extensions, and
/// optional signature are omitted. All nested lengths and
/// complete output capacity are validated before caller-owned
/// output changes. Extra output capacity remains untouched.
/// Throws [X509OcspRequestError] on refusal.
EncodedX509OcspRequest encodeUnsignedX509OcspRequest(
  ValidatedX509OcspRequestCertId certId,
  Uint8List output,
) {
  final lengths = certId._lengths;
  if (output.length < lengths.ocspRequest) {
    throw const X509OcspRequestError._(
      X509OcspRequestErrorKind.outputTooSmall,
    );
  }

  var offset = 0;
  offset = _writeSequenceHeader(output, offset, lengths.tbsRequest);
  offset = _writeSequenceHeader(output, offset, lengths.requestList);
  offset = _writeSequenceHeader(output, offset, lengths.request);
  offset = _writeSequenceHeader(
    output,
    offset,
    certId._encodedCertId.length,
  );
  final end = offset + certId._encodedCertId.length;
  output.setRange(offset, end, certId._encodedCertId);
  assert(end == lengths.ocspRequest);

  return EncodedX509OcspRequest._(
    certId,
    Uint8List.fromList(output.sublist(0, end)),
  );
}

int _sequenceEncodedLen(int contentsLength) =>
    1 + _derLengthEncodedLen(contentsLength) + contentsLength;

int _derLengthEncodedLen(int length) {
  if (length <= 127) {
    return 1;
  } else {
    return 1 + ((length.bitLength + 7) ~/ 8);
  }
}

int _writeSequenceHeader(List<int> output, int offset, int contentsLength) {
  output[offset] = 0x30;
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
