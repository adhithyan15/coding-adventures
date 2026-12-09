/// Bounded allocation-free HTTP/1 response-head decoding.
///
/// The Dart lane of the Rust `http1-response-head` crate. It
/// parses strict HTTP/1.0 and HTTP/1.1 response-line and header
/// syntax from caller-borrowed bytes. It retains the exact
/// encoded head and the unconsumed body tail without allocating
/// or classifying body framing.
library;

import 'dart:typed_data';

/// Fixed maximum number of headers this package can retain.
const maxHttp1ResponseHeaders = 64;

/// Largest complete response head accepted by this package.
const maxHttp1ResponseHeadBytes = 65535;

/// Largest individual response-line or field-line accepted by this package.
const maxHttp1ResponseLineBytes = 8 * 1024;

/// HTTP versions admitted by this deliberately narrow response parser.
enum Http1ResponseVersion { http10, http11 }

String _versionDebug(Http1ResponseVersion version) => switch (version) {
      Http1ResponseVersion.http10 => 'Http10',
      Http1ResponseVersion.http11 => 'Http11',
    };

/// Caller-owned resource limits for one response head.
final class Http1ResponseHeadLimits {
  const Http1ResponseHeadLimits._(
      this.maximumHeadBytes, this.maximumLineBytes, this.maximumHeaders);

  /// Validate complete-head, individual-line, and retained-header ceilings.
  ///
  /// Throws [InvalidLimits] when a head/line ceiling is zero or
  /// exceeds its repository maximum, when the line ceiling
  /// exceeds the head ceiling, or when the header ceiling exceeds
  /// the package maximum (negatives are unrepresentable as the
  /// reference `usize` and rejected here the same way). A zero
  /// header ceiling is valid, like the reference; a negative one
  /// throws [ArgumentError].
  factory Http1ResponseHeadLimits(
      int maximumHeadBytes, int maximumLineBytes, int maximumHeaders) {
    if (maximumHeadBytes <= 0 ||
        maximumHeadBytes > maxHttp1ResponseHeadBytes ||
        maximumLineBytes <= 0 ||
        maximumLineBytes > maxHttp1ResponseLineBytes ||
        maximumLineBytes > maximumHeadBytes ||
        maximumHeaders > maxHttp1ResponseHeaders) {
      throw const InvalidLimits();
    }
    if (maximumHeaders < 0) {
      throw ArgumentError.value(
          maximumHeaders, 'maximumHeaders', 'must not be negative');
    }
    return Http1ResponseHeadLimits._(
        maximumHeadBytes, maximumLineBytes, maximumHeaders);
  }

  final int maximumHeadBytes;
  final int maximumLineBytes;
  final int maximumHeaders;

  @override
  bool operator ==(Object other) =>
      other is Http1ResponseHeadLimits &&
      other.maximumHeadBytes == maximumHeadBytes &&
      other.maximumLineBytes == maximumLineBytes &&
      other.maximumHeaders == maximumHeaders;

  @override
  int get hashCode =>
      Object.hash(maximumHeadBytes, maximumLineBytes, maximumHeaders);

  @override
  String toString() =>
      'Http1ResponseHeadLimits { maximum_head_bytes: $maximumHeadBytes, '
      'maximum_line_bytes: $maximumLineBytes, '
      'maximum_headers: $maximumHeaders }';
}

/// One borrowed response header field in original wire order.
///
/// Both views borrow the decoded input (never copied), like the
/// reference's borrows.
final class Http1ResponseHeader {
  const Http1ResponseHeader._(this.name, this.value);

  final Uint8List name;
  final Uint8List value;

  /// Compare an ASCII caller name without normalizing or allocating.
  bool nameEqIgnoreAsciiCase(List<int> expected) {
    if (name.length != expected.length) {
      return false;
    }
    for (var index = 0; index < name.length; index++) {
      var a = name[index];
      var b = expected[index];
      if (a >= 0x41 && a <= 0x5a) {
        a += 0x20;
      }
      if (b >= 0x41 && b <= 0x5a) {
        b += 0x20;
      }
      if (a != b) {
        return false;
      }
    }
    return true;
  }

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths escape.
  @override
  String toString() =>
      'Http1ResponseHeader { name: "[REDACTED]", value: "[REDACTED]", '
      'name_length: ${name.length}, value_length: ${value.length} }';

  @override
  bool operator ==(Object other) =>
      other is Http1ResponseHeader &&
      _bytesEqual(other.name, name) &&
      _bytesEqual(other.value, value);

  @override
  int get hashCode => Object.hash(Object.hashAll(name), Object.hashAll(value));
}

bool _bytesEqual(List<int> a, List<int> b) {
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

/// One exact borrowed response head plus its unconsumed stream tail.
final class Http1ResponseHead {
  const Http1ResponseHead._({
    required this.version,
    required this.statusCode,
    required this.reasonPhrase,
    required List<Http1ResponseHeader> headers,
    required this.encodedHead,
    required this.bodyTail,
  }) : _headers = headers;

  final Http1ResponseVersion version;
  final int statusCode;
  final Uint8List reasonPhrase;
  final List<Http1ResponseHeader> _headers;
  final Uint8List encodedHead;
  final Uint8List bodyTail;

  List<Http1ResponseHeader> get headers =>
      List<Http1ResponseHeader>.unmodifiable(_headers);

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the version, status, and counts escape.
  @override
  String toString() =>
      'Http1ResponseHead { version: ${_versionDebug(version)}, '
      'status_code: $statusCode, reason_phrase: "[REDACTED]", '
      'header_count: ${_headers.length}, encoded_head: "[REDACTED]", '
      'body_tail: "[REDACTED]" }';
}

/// Stable payload-free failures for limits and response-head syntax.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1ResponseHeadError>`.
sealed class Http1ResponseHeadError implements Exception {
  const Http1ResponseHeadError();
}

final class InvalidLimits extends Http1ResponseHeadError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP/1 response-head limits';
}

final class IncompleteHead extends Http1ResponseHeadError {
  const IncompleteHead();

  @override
  bool operator ==(Object other) => other is IncompleteHead;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'incomplete HTTP/1 response head';
}

final class HeadTooLong extends Http1ResponseHeadError {
  const HeadTooLong();

  @override
  bool operator ==(Object other) => other is HeadTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP/1 response head exceeds its byte limit';
}

final class InvalidLineEnding extends Http1ResponseHeadError {
  const InvalidLineEnding();

  @override
  bool operator ==(Object other) => other is InvalidLineEnding;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'invalid HTTP/1 response line ending';
}

final class LineTooLong extends Http1ResponseHeadError {
  const LineTooLong();

  @override
  bool operator ==(Object other) => other is LineTooLong;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'HTTP/1 response line exceeds its byte limit';
}

final class InvalidVersion extends Http1ResponseHeadError {
  const InvalidVersion();

  @override
  bool operator ==(Object other) => other is InvalidVersion;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'unsupported HTTP response version';
}

final class InvalidStatusLine extends Http1ResponseHeadError {
  const InvalidStatusLine();

  @override
  bool operator ==(Object other) => other is InvalidStatusLine;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'invalid HTTP response status line';
}

final class InvalidStatusCode extends Http1ResponseHeadError {
  const InvalidStatusCode();

  @override
  bool operator ==(Object other) => other is InvalidStatusCode;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'invalid HTTP response status code';
}

final class InvalidReasonPhrase extends Http1ResponseHeadError {
  const InvalidReasonPhrase();

  @override
  bool operator ==(Object other) => other is InvalidReasonPhrase;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'invalid HTTP response reason phrase';
}

final class TooManyHeaders extends Http1ResponseHeadError {
  const TooManyHeaders();

  @override
  bool operator ==(Object other) => other is TooManyHeaders;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'HTTP response exceeds its header-count limit';
}

final class ObsoleteLineFolding extends Http1ResponseHeadError {
  const ObsoleteLineFolding();

  @override
  bool operator ==(Object other) => other is ObsoleteLineFolding;

  @override
  int get hashCode => 10;

  @override
  String toString() => 'obsolete HTTP response line folding is forbidden';
}

final class MissingHeaderColon extends Http1ResponseHeadError {
  const MissingHeaderColon();

  @override
  bool operator ==(Object other) => other is MissingHeaderColon;

  @override
  int get hashCode => 11;

  @override
  String toString() => 'HTTP response header is missing a colon';
}

final class EmptyHeaderName extends Http1ResponseHeadError {
  const EmptyHeaderName();

  @override
  bool operator ==(Object other) => other is EmptyHeaderName;

  @override
  int get hashCode => 12;

  @override
  String toString() => 'HTTP response header name is empty';
}

final class InvalidHeaderName extends Http1ResponseHeadError {
  const InvalidHeaderName();

  @override
  bool operator ==(Object other) => other is InvalidHeaderName;

  @override
  int get hashCode => 13;

  @override
  String toString() => 'invalid HTTP response header name';
}

final class InvalidHeaderValue extends Http1ResponseHeadError {
  const InvalidHeaderValue();

  @override
  bool operator ==(Object other) => other is InvalidHeaderValue;

  @override
  int get hashCode => 14;

  @override
  String toString() => 'invalid HTTP response header value';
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

/// Decode one response head and retain the unconsumed body bytes.
Http1ResponseHead decodeHttp1ResponseHead(
  Uint8List input,
  Http1ResponseHeadLimits limits,
) {
  var status = _nextLine(input, 0, limits);
  final statusLine = status.$1;
  var offset = status.$2;
  final parsed = _parseStatusLine(statusLine);
  final headers = <Http1ResponseHeader>[];

  while (true) {
    status = _nextLine(input, offset, limits);
    final line = status.$1;
    offset = status.$2;
    if (line.isEmpty) {
      break;
    }
    if (headers.length >= limits.maximumHeaders) {
      throw const TooManyHeaders();
    }
    headers.add(_parseHeader(line));
  }

  return Http1ResponseHead._(
    version: parsed.$1,
    statusCode: parsed.$2,
    reasonPhrase: parsed.$3,
    headers: headers,
    encodedHead: Uint8List.sublistView(input, 0, offset),
    bodyTail: Uint8List.sublistView(input, offset),
  );
}

(Uint8List, int) _nextLine(
    Uint8List input, int start, Http1ResponseHeadLimits limits) {
  var index = start;
  while (index < input.length && index < limits.maximumHeadBytes) {
    final byte = input[index];
    if (byte == 0x0d) {
      if (index + 1 >= input.length) {
        if (input.length >= limits.maximumHeadBytes) {
          throw const HeadTooLong();
        }
        throw const IncompleteHead();
      }
      if (input[index + 1] != 0x0a) {
        throw const InvalidLineEnding();
      }
      final next = index + 2;
      if (next > limits.maximumHeadBytes) {
        throw const HeadTooLong();
      }
      if (index - start > limits.maximumLineBytes) {
        throw const LineTooLong();
      }
      return (Uint8List.sublistView(input, start, index), next);
    }
    if (byte == 0x0a) {
      throw const InvalidLineEnding();
    }
    index += 1;
  }

  if (index >= limits.maximumHeadBytes) {
    throw const HeadTooLong();
  }
  throw const IncompleteHead();
}

(Http1ResponseVersion, int, Uint8List) _parseStatusLine(Uint8List line) {
  if (line.length < 13 || line[8] != 0x20 || line[12] != 0x20) {
    throw const InvalidStatusLine();
  }
  final Http1ResponseVersion version;
  if (_bytesEqual(line.sublist(0, 8), 'HTTP/1.0'.codeUnits)) {
    version = Http1ResponseVersion.http10;
  } else if (_bytesEqual(line.sublist(0, 8), 'HTTP/1.1'.codeUnits)) {
    version = Http1ResponseVersion.http11;
  } else {
    throw const InvalidVersion();
  }
  final digits = Uint8List.sublistView(line, 9, 12);
  for (var index = 0; index < 3; index++) {
    final byte = digits[index];
    if (byte < 0x30 || byte > 0x39) {
      throw const InvalidStatusCode();
    }
  }
  final statusCode =
      (digits[0] - 0x30) * 100 + (digits[1] - 0x30) * 10 + (digits[2] - 0x30);
  if (statusCode < 100 || statusCode > 599) {
    throw const InvalidStatusCode();
  }
  final reasonPhrase = Uint8List.sublistView(line, 13);
  for (var index = 0; index < reasonPhrase.length; index++) {
    if (!_isFieldValueOctet(reasonPhrase[index])) {
      throw const InvalidReasonPhrase();
    }
  }
  return (version, statusCode, reasonPhrase);
}

Http1ResponseHeader _parseHeader(Uint8List line) {
  // NOTE: no empty check here. The header loop breaks on empty
  // lines before parsing, so `line` is always non-empty; an
  // `isEmpty` guard would be a provably-dead arm (the lane-59/60
  // precedent).
  if (line[0] == 0x20 || line[0] == 0x09) {
    throw const ObsoleteLineFolding();
  }
  final colon = line.indexOf(0x3a);
  if (colon < 0) {
    throw const MissingHeaderColon();
  }
  final name = Uint8List.sublistView(line, 0, colon);
  if (name.isEmpty) {
    throw const EmptyHeaderName();
  }
  for (var index = 0; index < name.length; index++) {
    if (!_isTokenOctet(name[index])) {
      throw const InvalidHeaderName();
    }
  }
  final rawValue = Uint8List.sublistView(line, colon + 1);
  for (var index = 0; index < rawValue.length; index++) {
    if (!_isFieldValueOctet(rawValue[index])) {
      throw const InvalidHeaderValue();
    }
  }
  var start = 0;
  var end = rawValue.length;
  while (start < end && (rawValue[start] == 0x20 || rawValue[start] == 0x09)) {
    start += 1;
  }
  while (
      end > start && (rawValue[end - 1] == 0x20 || rawValue[end - 1] == 0x09)) {
    end -= 1;
  }
  return Http1ResponseHeader._(
    name,
    Uint8List.sublistView(rawValue, start, end),
  );
}
