library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free TLS 1.3 outer-record framing.
//
// TLS places a five-byte envelope around every record. Plaintext and
// ciphertext deliberately have separate entry points. A plaintext caller
// supplies the record types its current state permits; ciphertext always
// uses the TLS 1.3 outer `application_data` type. Both paths enforce
// RFC 8446's absolute length ceilings before borrowing the fragment.

import 'dart:typed_data';

/// Bytes in the TLS record header.
const int tlsRecordHeaderLength = 5;

/// The TLS 1.2 legacy version value required on TLS 1.3 records.
const int tls13LegacyRecordVersion = 0x0303;

/// RFC 8446's absolute `TLSPlaintext.fragment` ceiling.
const int tls13MaxPlaintextFragmentLength = 1 << 14;

/// RFC 8446's absolute `TLSCiphertext.encrypted_record` ceiling.
const int tls13MaxCiphertextFragmentLength = (1 << 14) + 256;

/// A recognized TLS record content type.
///
/// Recognition is intentionally not authorization. A plaintext
/// record must also be allowed by the caller's
/// [Tls13PlaintextPolicy].
enum TlsContentType {
  /// Compatibility ChangeCipherSpec record.
  changeCipherSpec(20),

  /// Alert protocol record.
  alert(21),

  /// Handshake protocol record.
  handshake(22),

  /// Application-data record and the required TLS 1.3 ciphertext outer type.
  applicationData(23);

  const TlsContentType(this.wireValue);

  /// The one-byte wire value.
  final int wireValue;

  int get _policyBit => switch (this) {
        TlsContentType.changeCipherSpec => 1 << 0,
        TlsContentType.alert => 1 << 1,
        TlsContentType.handshake => 1 << 2,
        TlsContentType.applicationData => 1 << 3,
      };

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        TlsContentType.changeCipherSpec => 'ChangeCipherSpec',
        TlsContentType.alert => 'Alert',
        TlsContentType.handshake => 'Handshake',
        TlsContentType.applicationData => 'ApplicationData',
      };

  static TlsContentType _fromWire(int value) => switch (value) {
        20 => TlsContentType.changeCipherSpec,
        21 => TlsContentType.alert,
        22 => TlsContentType.handshake,
        23 => TlsContentType.applicationData,
        _ => throw const RecordError._(RecordErrorKind.unknownContentType),
      };
}

/// Stable, payload-free failure categories for policy, decoding, and encoding.
enum RecordErrorKind {
  /// A plaintext policy allowed no content type.
  emptyContentTypePolicy,

  /// A plaintext policy repeated a content type.
  duplicateContentType,

  /// A caller fragment ceiling was zero or exceeded the RFC 8446 maximum.
  fragmentLimitOutOfRange,

  /// Fewer than five bytes were available for a record header.
  truncatedHeader,

  /// The header carried an unrecognized content type.
  unknownContentType,

  /// A recognized plaintext content type was not allowed by caller policy.
  disallowedContentType,

  /// A ciphertext record did not use outer `application_data`.
  invalidCiphertextContentType,

  /// A ciphertext record did not carry the TLS 1.3 legacy version `0x0303`.
  invalidLegacyRecordVersion,

  /// The declared fragment exceeded caller policy.
  fragmentTooLong,

  /// The input ended before the complete declared fragment.
  truncatedFragment,

  /// Exact decoding found bytes after the declared record.
  trailingData,

  /// A control-plane plaintext record declared an empty fragment.
  emptyControlFragment,

  /// A ciphertext record declared an empty encrypted fragment.
  emptyCiphertextFragment,

  /// Caller-provided encoding storage could not hold the complete record.
  outputTooSmall;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        RecordErrorKind.emptyContentTypePolicy => 'EmptyContentTypePolicy',
        RecordErrorKind.duplicateContentType => 'DuplicateContentType',
        RecordErrorKind.fragmentLimitOutOfRange => 'FragmentLimitOutOfRange',
        RecordErrorKind.truncatedHeader => 'TruncatedHeader',
        RecordErrorKind.unknownContentType => 'UnknownContentType',
        RecordErrorKind.disallowedContentType => 'DisallowedContentType',
        RecordErrorKind.invalidCiphertextContentType =>
          'InvalidCiphertextContentType',
        RecordErrorKind.invalidLegacyRecordVersion =>
          'InvalidLegacyRecordVersion',
        RecordErrorKind.fragmentTooLong => 'FragmentTooLong',
        RecordErrorKind.truncatedFragment => 'TruncatedFragment',
        RecordErrorKind.trailingData => 'TrailingData',
        RecordErrorKind.emptyControlFragment => 'EmptyControlFragment',
        RecordErrorKind.emptyCiphertextFragment => 'EmptyCiphertextFragment',
        RecordErrorKind.outputTooSmall => 'OutputTooSmall',
      };
}

/// One redacted TLS record failure.
///
/// The error stores only a stable category. It never retains
/// the record, fragment, declared length, content-type byte,
/// or caller output buffer.
final class RecordError implements Exception {
  const RecordError._(this._kind);

  final RecordErrorKind _kind;

  /// Return the stable failure category.
  RecordErrorKind get kind => _kind;

  /// The reference `{:?}` spelling.
  String get debugName => 'RecordError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'TLS 1.3 record error ${_kind.debugName}';

  @override
  bool operator ==(Object other) =>
      other is RecordError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;
}

/// Caller-owned plaintext record policy.
///
/// Construction turns a list into a compact set only after
/// rejecting an empty set, duplicate entries, and an invalid
/// size ceiling.
final class Tls13PlaintextPolicy {
  const Tls13PlaintextPolicy._(
      this._allowedContentTypes, this._maximumFragmentLength);

  /// Validate one explicit plaintext policy.
  factory Tls13PlaintextPolicy(
    List<TlsContentType> allowedContentTypes,
    int maximumFragmentLength,
  ) {
    if (allowedContentTypes.isEmpty) {
      throw const RecordError._(RecordErrorKind.emptyContentTypePolicy);
    }
    _validateFragmentLimit(
      maximumFragmentLength,
      tls13MaxPlaintextFragmentLength,
    );

    var allowed = 0;
    for (final contentType in allowedContentTypes) {
      final bit = contentType._policyBit;
      if (allowed & bit != 0) {
        throw const RecordError._(RecordErrorKind.duplicateContentType);
      }
      allowed |= bit;
    }

    return Tls13PlaintextPolicy._(allowed, maximumFragmentLength);
  }

  final int _allowedContentTypes;
  final int _maximumFragmentLength;

  /// Return whether this policy allows one recognized content type.
  bool allows(TlsContentType contentType) =>
      _allowedContentTypes & contentType._policyBit != 0;

  /// Return the caller's validated fragment ceiling.
  int get maximumFragmentLength => _maximumFragmentLength;

  @override
  bool operator ==(Object other) =>
      other is Tls13PlaintextPolicy &&
      other._allowedContentTypes == _allowedContentTypes &&
      other._maximumFragmentLength == _maximumFragmentLength;

  @override
  int get hashCode => Object.hash(_allowedContentTypes, _maximumFragmentLength);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'Tls13PlaintextPolicy { allowed_content_types: $_allowedContentTypes, '
      'maximum_fragment_length: $_maximumFragmentLength }';
}

/// Caller-owned ciphertext record policy.
final class Tls13CiphertextPolicy {
  const Tls13CiphertextPolicy._(this._maximumFragmentLength);

  /// Validate a ciphertext fragment ceiling.
  factory Tls13CiphertextPolicy(int maximumFragmentLength) {
    _validateFragmentLimit(
      maximumFragmentLength,
      tls13MaxCiphertextFragmentLength,
    );
    return Tls13CiphertextPolicy._(maximumFragmentLength);
  }

  final int _maximumFragmentLength;

  /// Return the caller's validated fragment ceiling.
  int get maximumFragmentLength => _maximumFragmentLength;

  @override
  bool operator ==(Object other) =>
      other is Tls13CiphertextPolicy &&
      other._maximumFragmentLength == _maximumFragmentLength;

  @override
  int get hashCode => _maximumFragmentLength;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'Tls13CiphertextPolicy { maximum_fragment_length: $_maximumFragmentLength }';
}

/// One validated borrowed `TLSPlaintext` record.
final class Tls13PlaintextRecord {
  const Tls13PlaintextRecord._(
    this._contentType,
    this._legacyRecordVersion,
    this._fragment,
  );

  final TlsContentType _contentType;
  final int _legacyRecordVersion;
  final Uint8List _fragment;

  /// Return the validated outer content type.
  TlsContentType get contentType => _contentType;

  /// Return the retained, uninterpreted plaintext legacy record version.
  ///
  /// RFC 8446 requires receivers to ignore this deprecated
  /// field. A later handshake layer may retain it for
  /// diagnostics but must not use it for version negotiation
  /// or record acceptance.
  int get legacyRecordVersion => _legacyRecordVersion;

  /// Borrow the exact declared plaintext fragment.
  Uint8List get fragment => _fragment;

  @override
  bool operator ==(Object other) =>
      other is Tls13PlaintextRecord &&
      other._contentType == _contentType &&
      other._legacyRecordVersion == _legacyRecordVersion &&
      _bytesEqual(other._fragment, _fragment);

  @override
  int get hashCode => Object.hash(
        _contentType,
        _legacyRecordVersion,
        Object.hashAll(_fragment),
      );

  /// Byte-exact with the reference's derived `Debug`, which
  /// prints the fragment bytes.
  @override
  String toString() =>
      'Tls13PlaintextRecord { content_type: ${_contentType.debugName}, '
      'legacy_record_version: $_legacyRecordVersion, '
      'fragment: [${_fragment.join(', ')}] }';
}

/// One validated borrowed `TLSCiphertext` record.
final class Tls13CiphertextRecord {
  const Tls13CiphertextRecord._(this._fragment);

  final Uint8List _fragment;

  /// Return the fixed TLS 1.3 ciphertext outer content type.
  TlsContentType get outerContentType => TlsContentType.applicationData;

  /// Return the validated TLS 1.3 legacy record version.
  int get legacyRecordVersion => tls13LegacyRecordVersion;

  /// Borrow the exact declared encrypted fragment.
  Uint8List get fragment => _fragment;

  @override
  bool operator ==(Object other) =>
      other is Tls13CiphertextRecord && _bytesEqual(other._fragment, _fragment);

  @override
  int get hashCode => Object.hashAll(_fragment);

  /// Byte-exact with the reference's derived `Debug`, which
  /// prints the fragment bytes.
  @override
  String toString() =>
      'Tls13CiphertextRecord { fragment: [${_fragment.join(', ')}] }';
}

void _validateFragmentLimit(int maximum, int protocolMaximum) {
  if (maximum <= 0 || maximum > protocolMaximum) {
    throw const RecordError._(RecordErrorKind.fragmentLimitOutOfRange);
  }
}

/// Decode one `TLSPlaintext` record and return the unconsumed stream tail.
(Tls13PlaintextRecord, Uint8List) decodeTls13PlaintextPrefix(
  Tls13PlaintextPolicy policy,
  Uint8List input,
) {
  final framed = _decodeRecordPrefix(input, policy.maximumFragmentLength);
  final contentType = TlsContentType._fromWire(framed.rawContentType);
  _validatePlaintextFragment(policy, contentType, framed.fragment);
  return (
    Tls13PlaintextRecord._(
      contentType,
      framed.legacyRecordVersion,
      framed.fragment,
    ),
    framed.remainder,
  );
}

/// Decode exactly one `TLSPlaintext` record.
Tls13PlaintextRecord decodeTls13Plaintext(
  Tls13PlaintextPolicy policy,
  Uint8List input,
) {
  final (record, remainder) = decodeTls13PlaintextPrefix(policy, input);
  _requireExact(remainder);
  return record;
}

/// Decode one `TLSCiphertext` record and return the unconsumed stream tail.
(Tls13CiphertextRecord, Uint8List) decodeTls13CiphertextPrefix(
  Tls13CiphertextPolicy policy,
  Uint8List input,
) {
  final framed = _decodeRecordPrefix(input, policy.maximumFragmentLength);
  if (framed.rawContentType != TlsContentType.applicationData.wireValue) {
    throw const RecordError._(RecordErrorKind.invalidCiphertextContentType);
  }
  if (framed.legacyRecordVersion != tls13LegacyRecordVersion) {
    throw const RecordError._(RecordErrorKind.invalidLegacyRecordVersion);
  }
  _validateCiphertextFragment(policy, framed.fragment);
  return (
    Tls13CiphertextRecord._(framed.fragment),
    framed.remainder,
  );
}

/// Decode exactly one `TLSCiphertext` record.
Tls13CiphertextRecord decodeTls13Ciphertext(
  Tls13CiphertextPolicy policy,
  Uint8List input,
) {
  final (record, remainder) = decodeTls13CiphertextPrefix(policy, input);
  _requireExact(remainder);
  return record;
}

/// Encode one validated `TLSPlaintext` record into caller-owned storage.
///
/// The output is not modified unless content type, fragment
/// length, emptiness, and complete output capacity have all
/// passed validation. Returns the encoded length.
int encodeTls13Plaintext(
  Tls13PlaintextPolicy policy,
  TlsContentType contentType,
  Uint8List fragment,
  Uint8List output,
) {
  _validatePlaintextFragment(policy, contentType, fragment);
  return _encodeRecord(contentType, fragment, output);
}

/// Encode one validated `TLSCiphertext` record into caller-owned storage.
///
/// The output is not modified unless fragment length,
/// non-emptiness, and complete output capacity have all
/// passed validation. Returns the encoded length.
int encodeTls13Ciphertext(
  Tls13CiphertextPolicy policy,
  Uint8List fragment,
  Uint8List output,
) {
  _validateCiphertextFragment(policy, fragment);
  return _encodeRecord(TlsContentType.applicationData, fragment, output);
}

({
  int rawContentType,
  int legacyRecordVersion,
  Uint8List fragment,
  Uint8List remainder
}) _decodeRecordPrefix(Uint8List input, int maximumFragmentLength) {
  if (input.length < tlsRecordHeaderLength) {
    throw const RecordError._(RecordErrorKind.truncatedHeader);
  }
  final legacyRecordVersion = (input[1] << 8) | input[2];
  final fragmentLength = (input[3] << 8) | input[4];
  if (fragmentLength > maximumFragmentLength) {
    throw const RecordError._(RecordErrorKind.fragmentTooLong);
  }
  final recordLength = tlsRecordHeaderLength + fragmentLength;
  if (input.length < recordLength) {
    throw const RecordError._(RecordErrorKind.truncatedFragment);
  }

  return (
    rawContentType: input[0],
    legacyRecordVersion: legacyRecordVersion,
    fragment: Uint8List.view(
      input.buffer,
      input.offsetInBytes + tlsRecordHeaderLength,
      fragmentLength,
    ),
    remainder: Uint8List.view(
      input.buffer,
      input.offsetInBytes + recordLength,
      input.length - recordLength,
    ),
  );
}

void _requireExact(Uint8List remainder) {
  if (remainder.isNotEmpty) {
    throw const RecordError._(RecordErrorKind.trailingData);
  }
}

void _validatePlaintextFragment(
  Tls13PlaintextPolicy policy,
  TlsContentType contentType,
  Uint8List fragment,
) {
  if (!policy.allows(contentType)) {
    throw const RecordError._(RecordErrorKind.disallowedContentType);
  }
  if (fragment.length > policy.maximumFragmentLength) {
    throw const RecordError._(RecordErrorKind.fragmentTooLong);
  }
  if (fragment.isEmpty && contentType != TlsContentType.applicationData) {
    throw const RecordError._(RecordErrorKind.emptyControlFragment);
  }
}

void _validateCiphertextFragment(
  Tls13CiphertextPolicy policy,
  Uint8List fragment,
) {
  if (fragment.isEmpty) {
    throw const RecordError._(RecordErrorKind.emptyCiphertextFragment);
  }
  if (fragment.length > policy.maximumFragmentLength) {
    throw const RecordError._(RecordErrorKind.fragmentTooLong);
  }
}

int _encodeRecord(
  TlsContentType contentType,
  Uint8List fragment,
  Uint8List output,
) {
  final recordLength = tlsRecordHeaderLength + fragment.length;
  if (output.length < recordLength) {
    throw const RecordError._(RecordErrorKind.outputTooSmall);
  }

  // Fragment lengths already passed a protocol ceiling far
  // below `u16.max`, so the reference's checked conversion
  // arm is dead: the masking below always fits.
  output[0] = contentType.wireValue;
  output[1] = (tls13LegacyRecordVersion >> 8) & 0xff;
  output[2] = tls13LegacyRecordVersion & 0xff;
  output[3] = (fragment.length >> 8) & 0xff;
  output[4] = fragment.length & 0xff;
  output.setRange(
    tlsRecordHeaderLength,
    recordLength,
    fragment,
  );
  return recordLength;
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
