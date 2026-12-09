library;

// SPDX-License-Identifier: Apache-2.0
//
// Allocation-free TLS 1.3 inner-plaintext framing.
//
// Protected TLS 1.3 records hide their real content type inside authenticated
// cleartext. The cleartext contains content, one nonzero content-type byte,
// and optional zero padding. This package owns that small syntax boundary; it
// neither authenticates nor decrypts the bytes it receives.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record/tls13_record.dart'
    show TlsContentType;

export 'package:coding_adventures_tls13_record/tls13_record.dart'
    show TlsContentType;

/// RFC 8446's absolute ceiling for the complete encoded `TLSInnerPlaintext`.
const int tls13MaxInnerPlaintextLength = (1 << 14) + 1;

/// Largest exactly representable Dart integer (two's complement int64 maximum).
const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

/// Stable, cleartext-free failure categories for policy and syntax validation.
enum InnerPlaintextErrorKind {
  /// A policy allowed no protected content type.
  emptyContentTypePolicy,

  /// A policy repeated a protected content type.
  duplicateContentType,

  /// Protected ChangeCipherSpec is forbidden by TLS 1.3.
  protectedChangeCipherSpec,

  /// The caller's encoded-length ceiling was zero or exceeded the RFC limit.
  encodedLengthLimitOutOfRange,

  /// No byte was available for content type or content.
  emptyInnerPlaintext,

  /// The complete authenticated cleartext exceeded caller policy.
  innerPlaintextTooLong,

  /// The authenticated cleartext contained only zero padding.
  missingContentType,

  /// The final nonzero byte was not a recognized TLS content type.
  unknownContentType,

  /// A recognized protected content type was not allowed by caller policy.
  disallowedContentType,

  /// A protected handshake or alert carried no content.
  emptyControlContent,

  /// Content, type, and padding lengths could not be added safely.
  encodedLengthOverflow,

  /// Caller-owned encoding storage could not hold the complete value.
  outputTooSmall;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        InnerPlaintextErrorKind.emptyContentTypePolicy =>
          'EmptyContentTypePolicy',
        InnerPlaintextErrorKind.duplicateContentType => 'DuplicateContentType',
        InnerPlaintextErrorKind.protectedChangeCipherSpec =>
          'ProtectedChangeCipherSpec',
        InnerPlaintextErrorKind.encodedLengthLimitOutOfRange =>
          'EncodedLengthLimitOutOfRange',
        InnerPlaintextErrorKind.emptyInnerPlaintext => 'EmptyInnerPlaintext',
        InnerPlaintextErrorKind.innerPlaintextTooLong =>
          'InnerPlaintextTooLong',
        InnerPlaintextErrorKind.missingContentType => 'MissingContentType',
        InnerPlaintextErrorKind.unknownContentType => 'UnknownContentType',
        InnerPlaintextErrorKind.disallowedContentType =>
          'DisallowedContentType',
        InnerPlaintextErrorKind.emptyControlContent => 'EmptyControlContent',
        InnerPlaintextErrorKind.encodedLengthOverflow =>
          'EncodedLengthOverflow',
        InnerPlaintextErrorKind.outputTooSmall => 'OutputTooSmall',
      };
}

/// One redacted TLS inner-plaintext failure.
///
/// The error stores only a stable category. It never retains
/// authenticated cleartext, content-type wire values, or
/// lengths.
final class InnerPlaintextError implements Exception {
  const InnerPlaintextError._(this._kind);

  final InnerPlaintextErrorKind _kind;

  /// Return the stable failure category.
  InnerPlaintextErrorKind get kind => _kind;

  /// The reference `{:?}` spelling.
  String get debugName => 'InnerPlaintextError { kind: ${_kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'TLS 1.3 inner plaintext error ${_kind.debugName}';

  @override
  bool operator ==(Object other) =>
      other is InnerPlaintextError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;
}

/// Caller-owned authorization and encoded-size policy for protected records.
final class Tls13InnerPlaintextPolicy {
  const Tls13InnerPlaintextPolicy._(
    this._allowedContentTypes,
    this._maximumEncodedLength,
  );

  /// Validate a protected-content allowlist and complete encoded-length cap.
  ///
  /// The allowlist is data rather than state-machine logic. It
  /// must be non-empty and duplicate-free, and cannot contain
  /// ChangeCipherSpec.
  factory Tls13InnerPlaintextPolicy(
    List<TlsContentType> allowedContentTypes,
    int maximumEncodedLength,
  ) {
    if (allowedContentTypes.isEmpty) {
      throw const InnerPlaintextError._(
        InnerPlaintextErrorKind.emptyContentTypePolicy,
      );
    }
    if (maximumEncodedLength <= 0 ||
        maximumEncodedLength > tls13MaxInnerPlaintextLength) {
      throw const InnerPlaintextError._(
        InnerPlaintextErrorKind.encodedLengthLimitOutOfRange,
      );
    }

    var allowed = 0;
    for (final contentType in allowedContentTypes) {
      // The pure bit mapping runs first so every switch arm
      // is live; the CCS rejection below still precedes the
      // duplicate check, exactly as in the reference.
      final bit = _contentTypeBit(contentType);
      if (contentType == TlsContentType.changeCipherSpec) {
        throw const InnerPlaintextError._(
          InnerPlaintextErrorKind.protectedChangeCipherSpec,
        );
      }
      if (allowed & bit != 0) {
        throw const InnerPlaintextError._(
          InnerPlaintextErrorKind.duplicateContentType,
        );
      }
      allowed |= bit;
    }

    return Tls13InnerPlaintextPolicy._(allowed, maximumEncodedLength);
  }

  final int _allowedContentTypes;
  final int _maximumEncodedLength;

  /// Return the maximum complete encoded length accepted by this policy.
  int get maximumEncodedLength => _maximumEncodedLength;

  bool _allows(TlsContentType contentType) =>
      _allowedContentTypes & _contentTypeBit(contentType) != 0;

  @override
  bool operator ==(Object other) =>
      other is Tls13InnerPlaintextPolicy &&
      other._allowedContentTypes == _allowedContentTypes &&
      other._maximumEncodedLength == _maximumEncodedLength;

  @override
  int get hashCode => Object.hash(_allowedContentTypes, _maximumEncodedLength);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'Tls13InnerPlaintextPolicy { allowed_content_types: $_allowedContentTypes, '
      'maximum_encoded_length: $_maximumEncodedLength }';
}

int _contentTypeBit(TlsContentType contentType) => switch (contentType) {
      TlsContentType.changeCipherSpec => 1 << 0,
      TlsContentType.alert => 1 << 1,
      TlsContentType.handshake => 1 << 2,
      TlsContentType.applicationData => 1 << 3,
    };

TlsContentType _protectedContentTypeFromWire(int value) => switch (value) {
      20 => throw const InnerPlaintextError._(
          InnerPlaintextErrorKind.protectedChangeCipherSpec,
        ),
      21 => TlsContentType.alert,
      22 => TlsContentType.handshake,
      23 => TlsContentType.applicationData,
      _ => throw const InnerPlaintextError._(
          InnerPlaintextErrorKind.unknownContentType,
        ),
    };

void _validateContent(
  Tls13InnerPlaintextPolicy policy,
  TlsContentType contentType,
  Uint8List content,
) {
  if (contentType == TlsContentType.changeCipherSpec) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.protectedChangeCipherSpec,
    );
  }
  if (!policy._allows(contentType)) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.disallowedContentType,
    );
  }
  if (content.isEmpty &&
      (contentType == TlsContentType.handshake ||
          contentType == TlsContentType.alert)) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.emptyControlContent,
    );
  }
}

/// Borrowed evidence for one validated `TLSInnerPlaintext` value.
final class Tls13InnerPlaintext {
  const Tls13InnerPlaintext._(
    this._contentType,
    this._content,
    this._paddingLength,
  );

  final TlsContentType _contentType;
  final Uint8List _content;
  final int _paddingLength;

  /// Return the authenticated inner content type.
  TlsContentType get contentType => _contentType;

  /// Borrow the authenticated content bytes.
  Uint8List get content => _content;

  /// Return the number of verified trailing zero-padding bytes.
  int get paddingLength => _paddingLength;

  @override
  bool operator ==(Object other) =>
      other is Tls13InnerPlaintext &&
      other._contentType == _contentType &&
      _bytesEqual(other._content, _content) &&
      other._paddingLength == _paddingLength;

  @override
  int get hashCode => Object.hash(
        _contentType,
        Object.hashAll(_content),
        _paddingLength,
      );

  /// Byte-exact with the reference's derived `Debug`, which
  /// prints the content bytes.
  @override
  String toString() =>
      'Tls13InnerPlaintext { content_type: ${_contentType.debugName}, '
      'content: [${_content.join(', ')}], '
      'padding_length: $_paddingLength }';
}

/// Decode one complete, already-authenticated TLS 1.3 inner plaintext.
///
/// The complete slice is bounded before the reverse padding
/// scan begins. This function does not authenticate or decrypt
/// its input; callers must invoke it only after a future AEAD
/// boundary has successfully authenticated the record.
Tls13InnerPlaintext decodeTls13InnerPlaintext(
  Tls13InnerPlaintextPolicy policy,
  Uint8List authenticatedCleartext,
) {
  if (authenticatedCleartext.isEmpty) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.emptyInnerPlaintext,
    );
  }
  if (authenticatedCleartext.length > policy.maximumEncodedLength) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.innerPlaintextTooLong,
    );
  }

  var contentTypeIndex = -1;
  for (var i = authenticatedCleartext.length - 1; i >= 0; i--) {
    if (authenticatedCleartext[i] != 0) {
      contentTypeIndex = i;
      break;
    }
  }
  if (contentTypeIndex < 0) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.missingContentType,
    );
  }
  final contentType = _protectedContentTypeFromWire(
    authenticatedCleartext[contentTypeIndex],
  );
  final content =
      Uint8List.sublistView(authenticatedCleartext, 0, contentTypeIndex);
  _validateContent(policy, contentType, content);

  return Tls13InnerPlaintext._(
    contentType,
    content,
    authenticatedCleartext.length - contentTypeIndex - 1,
  );
}

/// Encode one TLS 1.3 inner plaintext into caller-owned storage.
///
/// Output remains unchanged unless type policy, content
/// emptiness, checked length arithmetic, the complete
/// encoded-length ceiling, and output capacity have all
/// passed validation. Returns the encoded length.
int encodeTls13InnerPlaintext(
  Tls13InnerPlaintextPolicy policy,
  TlsContentType contentType,
  Uint8List content,
  int paddingLength,
  Uint8List output,
) {
  _validateContent(policy, contentType, content);
  // Dart integers wrap at 2^63-1 while the reference wraps
  // at 2^64-1. A negative padding length is unrepresentable
  // as the reference `usize` and joins the unsafe-arithmetic
  // channel; totals Dart cannot represent always exceed the
  // (at most 16385-byte) policy ceiling, so they report
  // TooLong exactly as the reference would. Genuine
  // EncodedLengthOverflow needs a sum above 2^64-1, which no
  // Dart integer can name.
  if (paddingLength < 0) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.encodedLengthOverflow,
    );
  }
  if (paddingLength > _maxInt64 - content.length - 1) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.innerPlaintextTooLong,
    );
  }
  final encodedLength = content.length + 1 + paddingLength;
  if (encodedLength > policy.maximumEncodedLength) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.innerPlaintextTooLong,
    );
  }
  if (output.length < encodedLength) {
    throw const InnerPlaintextError._(
      InnerPlaintextErrorKind.outputTooSmall,
    );
  }

  output.setRange(0, content.length, content);
  output[content.length] = contentType.wireValue;
  output.fillRange(content.length + 1, encodedLength, 0);
  return encodedLength;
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
