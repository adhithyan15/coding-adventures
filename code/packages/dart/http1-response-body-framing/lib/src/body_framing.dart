/// Strict allocation-free HTTP/1 response body-framing policy.
///
/// The Dart lane of the Rust `http1-response-body-framing`
/// crate. It consumes borrowed fields from a strict
/// response-head decoder. It does not authorize the existing
/// permissive `http1` or `http1-client` packages. It rejects
/// transfer coding, framing ambiguity, and noncanonical lengths
/// before returning a bounded body-consumption plan.
library;

import 'dart:typed_data';

/// The reference `usize` ceiling (64-bit): parsed lengths above
/// it are [InvalidContentLength], exactly like the reference's
/// checked arithmetic.
final BigInt _maxUint64 = BigInt.parse('ffffffffffffffff', radix: 16);

const _transferEncoding = 'Transfer-Encoding';
const _contentLength = 'Content-Length';

/// One borrowed response header produced by a strict response-head decoder.
final class Http1ResponseFramingHeader {
  const Http1ResponseFramingHeader(this.name, this.value);

  /// Retain one field from a strict HTTP/1 syntax decoder.
  ///
  /// Local field validation does not replace strict CRLF
  /// response-head parsing or authorize metadata from the
  /// existing permissive `http1` parser.
  final Uint8List name;
  final Uint8List value;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths escape.
  @override
  String toString() => 'Http1ResponseFramingHeader { name: "[REDACTED]", '
      'value: "[REDACTED]", name_length: ${name.length}, '
      'value_length: ${value.length} }';

  @override
  bool operator ==(Object other) =>
      other is Http1ResponseFramingHeader &&
      _bytesEqual(other.name, name) &&
      _bytesEqual(other.value, value);

  @override
  int get hashCode => Object.hash(Object.hashAll(name), Object.hashAll(value));
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// Semantics derived from the exact emitted request that caused this response.
///
/// A caller must not derive this value from response bytes or
/// other untrusted provider input.
enum Http1ResponseRequestSemantics { normal, head, connect }

/// Caller policy for consuming a response without an explicit length to EOF.
enum CloseDelimitedPolicy { reject, allow }

/// Caller-owned limits and close-delimited policy.
final class Http1ResponseBodyFramingPolicy {
  const Http1ResponseBodyFramingPolicy._(
      this.maximumBodyBytes, this.closeDelimited);

  factory Http1ResponseBodyFramingPolicy(
      int maximumBodyBytes, CloseDelimitedPolicy closeDelimited) {
    if (maximumBodyBytes < 0) {
      throw ArgumentError.value(
          maximumBodyBytes, 'maximumBodyBytes', 'must not be negative');
    }
    return Http1ResponseBodyFramingPolicy._(maximumBodyBytes, closeDelimited);
  }

  final int maximumBodyBytes;
  final CloseDelimitedPolicy closeDelimited;

  @override
  bool operator ==(Object other) =>
      other is Http1ResponseBodyFramingPolicy &&
      other.maximumBodyBytes == maximumBodyBytes &&
      other.closeDelimited == closeDelimited;

  @override
  int get hashCode => Object.hash(maximumBodyBytes, closeDelimited);

  @override
  String toString() =>
      'Http1ResponseBodyFramingPolicy { maximum_body_bytes: $maximumBodyBytes, '
      'close_delimited: ${_policyDebug(closeDelimited)} }';
}

String _policyDebug(CloseDelimitedPolicy policy) => switch (policy) {
      CloseDelimitedPolicy.reject => 'Reject',
      CloseDelimitedPolicy.allow => 'Allow',
    };

/// Exact body-consumption plan produced by the framing policy.
sealed class Http1ResponseBodyFraming {
  const Http1ResponseBodyFraming();
}

final class NoBody extends Http1ResponseBodyFraming {
  const NoBody();

  @override
  bool operator ==(Object other) => other is NoBody;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'NoBody';
}

final class ContentLength extends Http1ResponseBodyFraming {
  const ContentLength(this.length);

  final int length;

  @override
  bool operator ==(Object other) =>
      other is ContentLength && other.length == length;

  @override
  int get hashCode => length.hashCode;

  @override
  String toString() => 'ContentLength($length)';
}

final class UntilClose extends Http1ResponseBodyFraming {
  const UntilClose(this.maximumBodyBytes);

  final int maximumBodyBytes;

  @override
  bool operator ==(Object other) =>
      other is UntilClose && other.maximumBodyBytes == maximumBodyBytes;

  @override
  int get hashCode => maximumBodyBytes.hashCode;

  @override
  String toString() => 'UntilClose { maximum_body_bytes: $maximumBodyBytes }';
}

/// Stable payload-free framing failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ResponseBodyFramingError>`.
sealed class Http1ResponseBodyFramingError implements Exception {
  const Http1ResponseBodyFramingError();
}

final class InvalidStatusCode extends Http1ResponseBodyFramingError {
  const InvalidStatusCode();

  @override
  bool operator ==(Object other) => other is InvalidStatusCode;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP response status code';
}

final class InvalidHeaderName extends Http1ResponseBodyFramingError {
  const InvalidHeaderName();

  @override
  bool operator ==(Object other) => other is InvalidHeaderName;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'invalid HTTP response header name';
}

final class InvalidHeaderValue extends Http1ResponseBodyFramingError {
  const InvalidHeaderValue();

  @override
  bool operator ==(Object other) => other is InvalidHeaderValue;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'invalid HTTP response header value';
}

final class TransferEncodingForbidden extends Http1ResponseBodyFramingError {
  const TransferEncodingForbidden();

  @override
  bool operator ==(Object other) => other is TransferEncodingForbidden;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'HTTP transfer encoding is not supported';
}

final class DuplicateContentLength extends Http1ResponseBodyFramingError {
  const DuplicateContentLength();

  @override
  bool operator ==(Object other) => other is DuplicateContentLength;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'duplicate HTTP Content-Length is forbidden';
}

final class InvalidContentLength extends Http1ResponseBodyFramingError {
  const InvalidContentLength();

  @override
  bool operator ==(Object other) => other is InvalidContentLength;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'invalid HTTP Content-Length';
}

final class NonCanonicalContentLength extends Http1ResponseBodyFramingError {
  const NonCanonicalContentLength();

  @override
  bool operator ==(Object other) => other is NonCanonicalContentLength;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'noncanonical HTTP Content-Length';
}

final class ContentLengthTooLarge extends Http1ResponseBodyFramingError {
  const ContentLengthTooLarge();

  @override
  bool operator ==(Object other) => other is ContentLengthTooLarge;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'HTTP Content-Length exceeds the body limit';
}

final class ContentLengthForbidden extends Http1ResponseBodyFramingError {
  const ContentLengthForbidden();

  @override
  bool operator ==(Object other) => other is ContentLengthForbidden;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'HTTP Content-Length is forbidden for this response';
}

final class CloseDelimitedForbidden extends Http1ResponseBodyFramingError {
  const CloseDelimitedForbidden();

  @override
  bool operator ==(Object other) => other is CloseDelimitedForbidden;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'close-delimited HTTP response body is forbidden';
}

final class SuccessfulConnectUnsupported extends Http1ResponseBodyFramingError {
  const SuccessfulConnectUnsupported();

  @override
  bool operator ==(Object other) => other is SuccessfulConnectUnsupported;

  @override
  int get hashCode => 10;

  @override
  String toString() => 'successful HTTP CONNECT tunnel framing is unsupported';
}

bool _isTokenOctet(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    byte == 0x21 ||
    byte == 0x23 ||
    byte == 0x24 ||
    byte == 0x25 ||
    byte == 0x26 ||
    byte == 0x27 ||
    byte == 0x2a ||
    byte == 0x2b ||
    byte == 0x2d ||
    byte == 0x2e ||
    byte == 0x5e ||
    byte == 0x5f ||
    byte == 0x60 ||
    byte == 0x7c ||
    byte == 0x7e;

bool _isFieldValueOctet(int byte) =>
    byte == 0x09 || (byte >= 0x20 && byte <= 0x7e) || byte >= 0x80;

int _toLower(int byte) => byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte;

bool _equalsIgnoreAsciiCase(Uint8List name, String expected) {
  if (name.length != expected.length) {
    return false;
  }
  for (var index = 0; index < name.length; index++) {
    if (_toLower(name[index]) != _toLower(expected.codeUnitAt(index))) {
      return false;
    }
  }
  return true;
}

void _validateHeader(Http1ResponseFramingHeader header) {
  if (header.name.isEmpty) {
    throw const InvalidHeaderName();
  }
  for (var index = 0; index < header.name.length; index++) {
    if (!_isTokenOctet(header.name[index])) {
      throw const InvalidHeaderName();
    }
  }
  for (var index = 0; index < header.value.length; index++) {
    if (!_isFieldValueOctet(header.value[index])) {
      throw const InvalidHeaderValue();
    }
  }
}

BigInt _parseContentLength(Uint8List value) {
  var start = 0;
  var end = value.length;
  while (start < end && (value[start] == 0x20 || value[start] == 0x09)) {
    start += 1;
  }
  while (end > start && (value[end - 1] == 0x20 || value[end - 1] == 0x09)) {
    end -= 1;
  }
  if (start == end) {
    throw const InvalidContentLength();
  }
  for (var index = start; index < end; index++) {
    final byte = value[index];
    if (byte < 0x30 || byte > 0x39) {
      throw const InvalidContentLength();
    }
  }
  if (end - start > 1 && value[start] == 0x30) {
    throw const NonCanonicalContentLength();
  }
  // Left-to-right like the reference fold, so the first
  // overflowing digit reports InvalidContentLength exactly when
  // the reference's checked arithmetic fails.
  var length = BigInt.zero;
  for (var index = start; index < end; index++) {
    length = length * BigInt.from(10) + BigInt.from(value[index] - 0x30);
    if (length > _maxUint64) {
      throw const InvalidContentLength();
    }
  }
  return length;
}

/// Classify one final or informational response into a bounded body plan.
///
/// `request` must be bound to the exact emitted request. `policy`
/// is trusted caller configuration, not a choice derived from
/// response bytes.
Http1ResponseBodyFraming classifyHttp1ResponseBody(
  Http1ResponseRequestSemantics request,
  int statusCode,
  List<Http1ResponseFramingHeader> headers,
  Http1ResponseBodyFramingPolicy policy,
) {
  if (statusCode < 100 || statusCode > 599) {
    throw const InvalidStatusCode();
  }

  BigInt? contentLength;
  for (final header in headers) {
    _validateHeader(header);
    if (_equalsIgnoreAsciiCase(header.name, _transferEncoding)) {
      throw const TransferEncodingForbidden();
    }
    if (_equalsIgnoreAsciiCase(header.name, _contentLength)) {
      if (contentLength != null) {
        throw const DuplicateContentLength();
      }
      contentLength = _parseContentLength(header.value);
    }
  }

  // The status is established as 100..=599 above, so the
  // reference's `(100..200).contains` is spelled `< 200` (the
  // `>= 100` arm would be dead).
  if (statusCode < 200 || statusCode == 204) {
    if (contentLength != null) {
      throw const ContentLengthForbidden();
    }
    return const NoBody();
  }
  if (request == Http1ResponseRequestSemantics.head || statusCode == 304) {
    return const NoBody();
  }
  // Likewise only 200..=599 minus 204 and 304 reach here, so the
  // reference's `(200..300).contains` is spelled `< 300`.
  if (request == Http1ResponseRequestSemantics.connect && statusCode < 300) {
    throw const SuccessfulConnectUnsupported();
  }

  final length = contentLength;
  if (length != null) {
    if (length > BigInt.from(policy.maximumBodyBytes)) {
      throw const ContentLengthTooLarge();
    }
    return ContentLength(length.toInt());
  }
  if (policy.closeDelimited == CloseDelimitedPolicy.allow) {
    return UntilClose(policy.maximumBodyBytes);
  }
  throw const CloseDelimitedForbidden();
}
