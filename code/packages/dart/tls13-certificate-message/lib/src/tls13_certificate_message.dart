library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 Certificate message decoding.
//
// This package decodes one already-delimited RFC 8446 `Certificate` handshake
// body into borrowed request-context and certificate-entry slices. It applies
// explicit caller-owned byte and entry-count ceilings before scanning.

import 'dart:typed_data';

/// Caller-owned resource ceilings for one Certificate body.
final class Tls13CertificateMessageLimits {
  /// Retain six byte- and entry-count ceilings without validation.
  const Tls13CertificateMessageLimits(
    this._maxMessageBytes,
    this._maxRequestContextBytes,
    this._maxCertificateListBytes,
    this._maxCertificateCount,
    this._maxCertificateBytes,
    this._maxExtensionsBytes,
  );

  final int _maxMessageBytes;
  final int _maxRequestContextBytes;
  final int _maxCertificateListBytes;
  final int _maxCertificateCount;
  final int _maxCertificateBytes;
  final int _maxExtensionsBytes;

  @override
  bool operator ==(Object other) =>
      other is Tls13CertificateMessageLimits &&
      other._maxMessageBytes == _maxMessageBytes &&
      other._maxRequestContextBytes == _maxRequestContextBytes &&
      other._maxCertificateListBytes == _maxCertificateListBytes &&
      other._maxCertificateCount == _maxCertificateCount &&
      other._maxCertificateBytes == _maxCertificateBytes &&
      other._maxExtensionsBytes == _maxExtensionsBytes;

  @override
  int get hashCode => Object.hash(
        _maxMessageBytes,
        _maxRequestContextBytes,
        _maxCertificateListBytes,
        _maxCertificateCount,
        _maxCertificateBytes,
        _maxExtensionsBytes,
      );

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'Tls13CertificateMessageLimits { max_message_bytes: $_maxMessageBytes, '
      'max_request_context_bytes: $_maxRequestContextBytes, '
      'max_certificate_list_bytes: $_maxCertificateListBytes, '
      'max_certificate_count: $_maxCertificateCount, '
      'max_certificate_bytes: $_maxCertificateBytes, '
      'max_extensions_bytes: $_maxExtensionsBytes }';
}

/// The field whose length or contents were truncated.
enum Tls13CertificateMessageField {
  /// The request-context length or bytes.
  requestContext,

  /// The three-byte certificate-list length.
  certificateListLength,

  /// The certificate-list bytes.
  certificateList,

  /// One three-byte certificate length.
  certificateLength,

  /// One certificate's bytes.
  certificate,

  /// One two-byte extensions length.
  extensionsLength,

  /// One entry's extension bytes.
  extensions;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        Tls13CertificateMessageField.requestContext => 'RequestContext',
        Tls13CertificateMessageField.certificateListLength =>
          'CertificateListLength',
        Tls13CertificateMessageField.certificateList => 'CertificateList',
        Tls13CertificateMessageField.certificateLength => 'CertificateLength',
        Tls13CertificateMessageField.certificate => 'Certificate',
        Tls13CertificateMessageField.extensionsLength => 'ExtensionsLength',
        Tls13CertificateMessageField.extensions => 'Extensions',
      };
}

/// Stable, payload-free failure categories.
sealed class Tls13CertificateMessageErrorKind {
  const Tls13CertificateMessageErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The complete body exceeded the caller-owned byte ceiling.
final class MessageTooLarge extends Tls13CertificateMessageErrorKind {
  const MessageTooLarge();

  @override
  String get debugName => 'MessageTooLarge';

  @override
  bool operator ==(Object other) => other is MessageTooLarge;

  @override
  int get hashCode => 0;
}

/// The request context exceeded its caller-owned byte ceiling.
final class RequestContextTooLarge extends Tls13CertificateMessageErrorKind {
  const RequestContextTooLarge();

  @override
  String get debugName => 'RequestContextTooLarge';

  @override
  bool operator ==(Object other) => other is RequestContextTooLarge;

  @override
  int get hashCode => 1;
}

/// The certificate list exceeded its caller-owned byte ceiling.
final class CertificateListTooLarge extends Tls13CertificateMessageErrorKind {
  const CertificateListTooLarge();

  @override
  String get debugName => 'CertificateListTooLarge';

  @override
  bool operator ==(Object other) => other is CertificateListTooLarge;

  @override
  int get hashCode => 2;
}

/// The entry count exceeded its caller-owned ceiling.
final class TooManyCertificates extends Tls13CertificateMessageErrorKind {
  const TooManyCertificates();

  @override
  String get debugName => 'TooManyCertificates';

  @override
  bool operator ==(Object other) => other is TooManyCertificates;

  @override
  int get hashCode => 3;
}

/// One certificate entry carried no bytes.
final class EmptyCertificate extends Tls13CertificateMessageErrorKind {
  const EmptyCertificate();

  @override
  String get debugName => 'EmptyCertificate';

  @override
  bool operator ==(Object other) => other is EmptyCertificate;

  @override
  int get hashCode => 4;
}

/// One certificate exceeded its caller-owned byte ceiling.
final class CertificateTooLarge extends Tls13CertificateMessageErrorKind {
  const CertificateTooLarge();

  @override
  String get debugName => 'CertificateTooLarge';

  @override
  bool operator ==(Object other) => other is CertificateTooLarge;

  @override
  int get hashCode => 5;
}

/// One entry's extensions exceeded their caller-owned byte ceiling.
final class ExtensionsTooLarge extends Tls13CertificateMessageErrorKind {
  const ExtensionsTooLarge();

  @override
  String get debugName => 'ExtensionsTooLarge';

  @override
  bool operator ==(Object other) => other is ExtensionsTooLarge;

  @override
  int get hashCode => 6;
}

/// One field's length or contents were truncated.
final class Truncated extends Tls13CertificateMessageErrorKind {
  const Truncated(this.field);

  /// The field whose length or contents were truncated.
  final Tls13CertificateMessageField field;

  @override
  String get debugName => 'Truncated(${field.debugName})';

  @override
  bool operator ==(Object other) => other is Truncated && other.field == field;

  @override
  int get hashCode => Object.hash(7, field);
}

/// Bytes followed the declared certificate list.
final class TrailingData extends Tls13CertificateMessageErrorKind {
  const TrailingData();

  @override
  String get debugName => 'TrailingData';

  @override
  bool operator ==(Object other) => other is TrailingData;

  @override
  int get hashCode => 8;
}

/// A redacted failure at an offset local to the Certificate body.
final class Tls13CertificateMessageError implements Exception {
  const Tls13CertificateMessageError._(this._kind, this._offset);

  final Tls13CertificateMessageErrorKind _kind;
  final int _offset;

  /// Return the stable payload-free failure category.
  Tls13CertificateMessageErrorKind get kind => _kind;

  /// Return the byte offset at which validation failed.
  int get offset => _offset;

  /// The reference `{:?}` spelling.
  String get debugName =>
      'Tls13CertificateMessageError { kind: ${_kind.debugName}, offset: $_offset }';

  /// The reference's `Display` rendering.
  @override
  String toString() =>
      'TLS 1.3 Certificate message error ${_kind.debugName} at byte $_offset';

  @override
  bool operator ==(Object other) =>
      other is Tls13CertificateMessageError &&
      other._kind == _kind &&
      other._offset == _offset;

  @override
  int get hashCode => Object.hash(_kind, _offset);
}

/// One borrowed TLS 1.3 CertificateEntry.
final class Tls13CertificateEntry {
  const Tls13CertificateEntry._(
    this._certificateData,
    this._encodedExtensions,
    this._extensions,
    this._index,
  );

  final Uint8List _certificateData;
  final Uint8List _encodedExtensions;
  final Uint8List _extensions;
  final int _index;

  /// Borrow one entry's exact certificate bytes.
  Uint8List get certificateData => _certificateData;

  /// Borrow one entry's exact extension bytes.
  Uint8List get extensions => _extensions;

  /// Borrow the exact two-byte-length-prefixed extension vector.
  Uint8List get encodedExtensions => _encodedExtensions;

  /// Return this entry's zero-based position in the list.
  int get index => _index;

  @override
  bool operator ==(Object other) =>
      other is Tls13CertificateEntry &&
      _bytesEqual(other._certificateData, _certificateData) &&
      _bytesEqual(other._encodedExtensions, _encodedExtensions) &&
      _bytesEqual(other._extensions, _extensions) &&
      other._index == _index;

  @override
  int get hashCode => Object.hash(
        Object.hashAll(_certificateData),
        Object.hashAll(_encodedExtensions),
        Object.hashAll(_extensions),
        _index,
      );

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'Tls13CertificateEntry { certificate_length: ${_certificateData.length}, '
      'extensions_length: ${_extensions.length}, index: $_index }';
}

/// A fully framed, borrowed Certificate handshake body.
final class Tls13CertificateMessage {
  const Tls13CertificateMessage._(
    this._encoded,
    this._requestContext,
    this._certificateList,
    this._certificateCount,
  );

  final Uint8List _encoded;
  final Uint8List _requestContext;
  final Uint8List _certificateList;
  final int _certificateCount;

  /// Borrow the exact already-delimited body bytes.
  Uint8List get encoded => _encoded;

  /// Borrow the exact request-context bytes.
  Uint8List get requestContext => _requestContext;

  /// Return the number of validated certificate entries.
  int get certificateCount => _certificateCount;

  /// Iterate over the validated entries in wire order.
  Tls13CertificateEntries get entries =>
      Tls13CertificateEntries._(_certificateList, 0);

  @override
  bool operator ==(Object other) =>
      other is Tls13CertificateMessage &&
      _bytesEqual(other._encoded, _encoded) &&
      _bytesEqual(other._requestContext, _requestContext) &&
      _bytesEqual(other._certificateList, _certificateList) &&
      other._certificateCount == _certificateCount;

  @override
  int get hashCode => Object.hash(
        Object.hashAll(_encoded),
        Object.hashAll(_requestContext),
        Object.hashAll(_certificateList),
        _certificateCount,
      );

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'Tls13CertificateMessage { encoded_length: ${_encoded.length}, '
      'request_context_length: ${_requestContext.length}, '
      'certificate_list_length: ${_certificateList.length}, '
      'certificate_count: $_certificateCount }';
}

/// Iterator over entries already validated by the decoder.
///
/// The iterable is the iterator itself: iterating consumes, and
/// a fresh traversal starts from [Tls13CertificateMessage.entries].
/// Exhaustion is fused: [moveNext] stays false once spent.
final class Tls13CertificateEntries extends Iterable<Tls13CertificateEntry>
    implements Iterator<Tls13CertificateEntry> {
  Tls13CertificateEntries._(this._remaining, this._index);

  Uint8List _remaining;
  int _index;
  late Tls13CertificateEntry _current;

  @override
  Tls13CertificateEntry get current => _current;

  @override
  bool moveNext() {
    if (_remaining.isEmpty) {
      return false;
    }
    // Infallible: `validate_entries` walked this exact framing
    // path over these exact bytes, so every length below is
    // present and every slice below is in range; only the
    // empty check is live.
    final base = _remaining.offsetInBytes;
    final certificateLength =
        (_remaining[0] << 16) | (_remaining[1] << 8) | _remaining[2];
    const certificateStart = 3;
    final certificateEnd = certificateStart + certificateLength;
    final certificateData = Uint8List.view(
      _remaining.buffer,
      base + certificateStart,
      certificateLength,
    );
    final extensionsLengthEnd = certificateEnd + 2;
    final extensionsLength =
        (_remaining[certificateEnd] << 8) | _remaining[certificateEnd + 1];
    final entryEnd = extensionsLengthEnd + extensionsLength;
    final encodedExtensions = Uint8List.view(
      _remaining.buffer,
      base + certificateEnd,
      2 + extensionsLength,
    );
    final extensions = Uint8List.view(
      _remaining.buffer,
      base + extensionsLengthEnd,
      extensionsLength,
    );
    _current = Tls13CertificateEntry._(
      certificateData,
      encodedExtensions,
      extensions,
      _index,
    );
    _remaining = Uint8List.view(
      _remaining.buffer,
      base + entryEnd,
      _remaining.length - entryEnd,
    );
    _index++;
    return true;
  }

  @override
  Tls13CertificateEntries get iterator => this;

  @override
  bool operator ==(Object other) =>
      other is Tls13CertificateEntries &&
      _bytesEqual(other._remaining, _remaining) &&
      other._index == _index;

  @override
  int get hashCode => Object.hash(Object.hashAll(_remaining), _index);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'Tls13CertificateEntries { remaining_length: ${_remaining.length}, '
      'next_index: $_index }';
}

/// Decode one exact TLS 1.3 Certificate handshake body.
///
/// Empty certificate lists and non-empty request contexts are structurally
/// valid. Handshake-role policy must decide whether either is permitted at the
/// caller's exact protocol state.
Tls13CertificateMessage decodeTls13CertificateMessage(
  Uint8List encoded,
  Tls13CertificateMessageLimits limits,
) {
  if (encoded.length > limits._maxMessageBytes) {
    throw const Tls13CertificateMessageError._(MessageTooLarge(), 0);
  }
  if (encoded.isEmpty) {
    throw const Tls13CertificateMessageError._(
      Truncated(Tls13CertificateMessageField.requestContext),
      0,
    );
  }
  final contextLength = encoded[0];
  if (contextLength > limits._maxRequestContextBytes) {
    throw const Tls13CertificateMessageError._(RequestContextTooLarge(), 0);
  }
  // The one-byte wire length bounds this sum to 256.
  final contextEnd = 1 + contextLength;
  if (encoded.length < contextEnd) {
    throw Tls13CertificateMessageError._(
      const Truncated(Tls13CertificateMessageField.requestContext),
      encoded.length,
    );
  }
  final requestContext =
      Uint8List.view(encoded.buffer, encoded.offsetInBytes + 1, contextLength);
  final listLengthEnd = contextEnd + 3;
  if (encoded.length < listLengthEnd) {
    throw Tls13CertificateMessageError._(
      const Truncated(Tls13CertificateMessageField.certificateListLength),
      contextEnd,
    );
  }
  final certificateListLength = (encoded[contextEnd] << 16) |
      (encoded[contextEnd + 1] << 8) |
      encoded[contextEnd + 2];
  if (certificateListLength > limits._maxCertificateListBytes) {
    throw Tls13CertificateMessageError._(
      const CertificateListTooLarge(),
      contextEnd,
    );
  }
  // The three-byte vector length bounds this sum below 2^24 + 259.
  final listEnd = listLengthEnd + certificateListLength;
  if (encoded.length < listEnd) {
    throw Tls13CertificateMessageError._(
      const Truncated(Tls13CertificateMessageField.certificateList),
      encoded.length,
    );
  }
  if (listEnd != encoded.length) {
    throw Tls13CertificateMessageError._(
      const TrailingData(),
      listEnd,
    );
  }
  final certificateList = Uint8List.view(
    encoded.buffer,
    encoded.offsetInBytes + listLengthEnd,
    certificateListLength,
  );

  final certificateCount = _validateEntries(
    certificateList,
    listLengthEnd,
    limits,
  );
  return Tls13CertificateMessage._(
    encoded,
    requestContext,
    certificateList,
    certificateCount,
  );
}

int _validateEntries(
  Uint8List remaining,
  int baseOffset,
  Tls13CertificateMessageLimits limits,
) {
  var count = 0;
  var consumed = 0;
  var rest = remaining;
  while (rest.isNotEmpty) {
    final entryOffset = baseOffset + consumed;
    if (count >= limits._maxCertificateCount) {
      throw Tls13CertificateMessageError._(
        const TooManyCertificates(),
        entryOffset,
      );
    }
    if (rest.length < 3) {
      throw Tls13CertificateMessageError._(
        const Truncated(Tls13CertificateMessageField.certificateLength),
        entryOffset,
      );
    }
    final certificateLength = (rest[0] << 16) | (rest[1] << 8) | rest[2];
    if (certificateLength == 0) {
      throw Tls13CertificateMessageError._(
        const EmptyCertificate(),
        entryOffset,
      );
    }
    if (certificateLength > limits._maxCertificateBytes) {
      throw Tls13CertificateMessageError._(
        const CertificateTooLarge(),
        entryOffset,
      );
    }
    // Certificate and extension lengths are bounded by their wire widths.
    final certificateEnd = 3 + certificateLength;
    if (rest.length < certificateEnd) {
      throw Tls13CertificateMessageError._(
        const Truncated(Tls13CertificateMessageField.certificate),
        entryOffset + 3,
      );
    }
    final extensionsLengthEnd = certificateEnd + 2;
    if (rest.length < extensionsLengthEnd) {
      throw Tls13CertificateMessageError._(
        const Truncated(Tls13CertificateMessageField.extensionsLength),
        entryOffset + certificateEnd,
      );
    }
    final extensionsLength =
        (rest[certificateEnd] << 8) | rest[certificateEnd + 1];
    if (extensionsLength > limits._maxExtensionsBytes) {
      throw Tls13CertificateMessageError._(
        const ExtensionsTooLarge(),
        entryOffset + certificateEnd,
      );
    }
    final entryEnd = extensionsLengthEnd + extensionsLength;
    if (rest.length < entryEnd) {
      throw Tls13CertificateMessageError._(
        const Truncated(Tls13CertificateMessageField.extensions),
        entryOffset + extensionsLengthEnd,
      );
    }
    rest = Uint8List.view(
      rest.buffer,
      rest.offsetInBytes + entryEnd,
      rest.length - entryEnd,
    );
    consumed += entryEnd;
    count += 1;
  }
  return count;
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
