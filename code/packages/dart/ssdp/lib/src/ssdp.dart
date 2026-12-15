/// Strict bounded SSDP M-SEARCH request and response framing.
///
/// Transcribed from the Rust `ssdp-protocol` crate: the same canonical
/// request encoding, the same header/USN/correlation/`max-age` gates in
/// the same order, and the same 19-variant error vocabulary with
/// byte-exact messages.
library;

import 'dart:convert';

/// Crate version this lane mirrors.
const String version = '0.1.0';

/// IPv4 multicast group and port every search request targets.
const String ssdpIpv4Host = '239.255.255.250:1900';

/// Largest accepted response datagram, in bytes.
const int maxDatagramBytes = 8 * 1024;

/// Largest accepted header count per response.
const int maxHeaderLines = 64;

/// Largest accepted header line, in bytes.
const int maxHeaderLineBytes = 1024;

/// Largest accepted search target, in bytes.
const int maxSearchTargetBytes = 256;

/// Largest accepted USN header value, in bytes.
const int maxUsnBytes = 512;

/// Largest accepted CACHE-CONTROL `max-age`, in seconds (7 days).
const int maxCacheAgeSeconds = 7 * 24 * 60 * 60;

/// Largest accepted BOOTID/CONFIGID value (u32 range).
const int maxUint32 = 0xffffffff;

/// One outbound SSDP search: target, MX wait, and user agent.
final class SearchRequest {
  const SearchRequest({
    required this.searchTarget,
    required this.maximumWaitSeconds,
    required this.userAgent,
  });

  /// The default `ssdp:all` probe with a 2-second MX wait.
  const SearchRequest.defaults()
      : searchTarget = 'ssdp:all',
        maximumWaitSeconds = 2,
        userAgent = 'coding-adventures/0.1 UPnP/2.0 smart-home-ssdp/0.1';

  final String searchTarget;
  final int maximumWaitSeconds;
  final String userAgent;

  @override
  bool operator ==(Object other) =>
      other is SearchRequest &&
      other.searchTarget == searchTarget &&
      other.maximumWaitSeconds == maximumWaitSeconds &&
      other.userAgent == userAgent;

  @override
  int get hashCode => Object.hash(searchTarget, maximumWaitSeconds, userAgent);

  @override
  String toString() => 'SearchRequest($searchTarget, mx=$maximumWaitSeconds)';
}

/// One decoded SSDP search response.
final class SearchResponse {
  const SearchResponse({
    required this.location,
    required this.server,
    required this.searchTarget,
    required this.uniqueServiceName,
    required this.uniqueDeviceName,
    required this.usnTarget,
    required this.maxAgeSeconds,
    required this.bootId,
    required this.configId,
  });

  final String location;
  final String server;
  final String searchTarget;
  final String uniqueServiceName;
  final String uniqueDeviceName;
  final String? usnTarget;
  final int maxAgeSeconds;
  final int? bootId;
  final int? configId;

  @override
  bool operator ==(Object other) =>
      other is SearchResponse &&
      other.location == location &&
      other.server == server &&
      other.searchTarget == searchTarget &&
      other.uniqueServiceName == uniqueServiceName &&
      other.uniqueDeviceName == uniqueDeviceName &&
      other.usnTarget == usnTarget &&
      other.maxAgeSeconds == maxAgeSeconds &&
      other.bootId == bootId &&
      other.configId == configId;

  @override
  int get hashCode => Object.hash(
        location,
        server,
        searchTarget,
        uniqueServiceName,
        uniqueDeviceName,
        usnTarget,
        maxAgeSeconds,
        bootId,
        configId,
      );

  @override
  String toString() => 'SearchResponse($searchTarget @ $location)';
}

/// Base of the 19-variant SSDP failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class SsdpError implements Exception {
  const SsdpError();

  String get debugName;
}

/// A request/response header value failed shape validation.
final class InvalidRequestField extends SsdpError {
  const InvalidRequestField(this.field);

  final String field;

  @override
  String get debugName => 'InvalidRequestField';

  @override
  bool operator ==(Object other) =>
      other is InvalidRequestField && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String toString() => 'invalid SSDP $field';
}

/// A search target failed shape or allowlist validation.
final class InvalidSearchTarget extends SsdpError {
  const InvalidSearchTarget();

  @override
  String get debugName => 'InvalidSearchTarget';

  @override
  bool operator ==(Object other) => other is InvalidSearchTarget;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid SSDP search target';
}

/// The MX wait fell outside 1–5 seconds.
final class InvalidMaximumWait extends SsdpError {
  const InvalidMaximumWait(this.value);

  final int value;

  @override
  String get debugName => 'InvalidMaximumWait';

  @override
  bool operator ==(Object other) =>
      other is InvalidMaximumWait && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'SSDP MX must be between 1 and 5, got $value';
}

/// The datagram exceeded the byte limit.
final class DatagramTooLarge extends SsdpError {
  const DatagramTooLarge({required this.actual, required this.maximum});

  final int actual;
  final int maximum;

  @override
  String get debugName => 'DatagramTooLarge';

  @override
  bool operator ==(Object other) =>
      other is DatagramTooLarge &&
      other.actual == actual &&
      other.maximum == maximum;

  @override
  int get hashCode => Object.hash(actual, maximum);

  @override
  String toString() =>
      'SSDP datagram is $actual bytes, exceeding the $maximum-byte limit';
}

/// The datagram held non-ASCII bytes.
final class InvalidEncoding extends SsdpError {
  const InvalidEncoding();

  @override
  String get debugName => 'InvalidEncoding';

  @override
  bool operator ==(Object other) => other is InvalidEncoding;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'SSDP datagram must be ASCII';
}

/// The datagram did not end with one empty header line.
final class MissingTerminator extends SsdpError {
  const MissingTerminator();

  @override
  String get debugName => 'MissingTerminator';

  @override
  bool operator ==(Object other) => other is MissingTerminator;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'SSDP datagram must end with one empty header line';
}

/// Bytes followed the terminating empty header line.
final class UnexpectedBody extends SsdpError {
  const UnexpectedBody();

  @override
  String get debugName => 'UnexpectedBody';

  @override
  bool operator ==(Object other) => other is UnexpectedBody;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'SSDP search response must not have a body';
}

/// The status line was not exactly `HTTP/1.1 200 OK`.
final class InvalidStatusLine extends SsdpError {
  const InvalidStatusLine();

  @override
  String get debugName => 'InvalidStatusLine';

  @override
  bool operator ==(Object other) => other is InvalidStatusLine;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'SSDP search response must be HTTP/1.1 200 OK';
}

/// The response carried more than 64 headers.
final class TooManyHeaders extends SsdpError {
  const TooManyHeaders();

  @override
  String get debugName => 'TooManyHeaders';

  @override
  bool operator ==(Object other) => other is TooManyHeaders;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'SSDP response exceeds the $maxHeaderLines-header limit';
}

/// A header line exceeded 1024 bytes.
final class HeaderLineTooLong extends SsdpError {
  const HeaderLineTooLong();

  @override
  String get debugName => 'HeaderLineTooLong';

  @override
  bool operator ==(Object other) => other is HeaderLineTooLong;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'SSDP header exceeds the $maxHeaderLineBytes-byte limit';
}

/// A header line failed the `name: value` shape or token grammar.
final class InvalidHeaderLine extends SsdpError {
  const InvalidHeaderLine();

  @override
  String get debugName => 'InvalidHeaderLine';

  @override
  bool operator ==(Object other) => other is InvalidHeaderLine;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'invalid SSDP header line';
}

/// A header name repeated (compared case-insensitively).
final class DuplicateHeader extends SsdpError {
  const DuplicateHeader(this.name);

  /// The lowercased repeated name.
  final String name;

  @override
  String get debugName => 'DuplicateHeader';

  @override
  bool operator ==(Object other) =>
      other is DuplicateHeader && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'duplicate SSDP header `$name`';
}

/// A required header was absent or empty.
final class MissingHeader extends SsdpError {
  const MissingHeader(this.name);

  final String name;

  @override
  String get debugName => 'MissingHeader';

  @override
  bool operator ==(Object other) =>
      other is MissingHeader && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'SSDP response is missing $name';
}

/// The EXT header carried a non-empty value.
final class InvalidExt extends SsdpError {
  const InvalidExt();

  @override
  String get debugName => 'InvalidExt';

  @override
  bool operator ==(Object other) => other is InvalidExt;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'SSDP EXT header must be empty';
}

/// The CACHE-CONTROL value had no usable `max-age` directive.
final class InvalidCacheControl extends SsdpError {
  const InvalidCacheControl();

  @override
  String get debugName => 'InvalidCacheControl';

  @override
  bool operator ==(Object other) => other is InvalidCacheControl;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'invalid SSDP CACHE-CONTROL max-age';
}

/// A BOOTID/CONFIGID value was not a u32.
final class InvalidUnsignedHeader extends SsdpError {
  const InvalidUnsignedHeader(this.name);

  final String name;

  @override
  String get debugName => 'InvalidUnsignedHeader';

  @override
  bool operator ==(Object other) =>
      other is InvalidUnsignedHeader && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'invalid SSDP $name unsigned integer';
}

/// The USN/UDN value failed shape validation.
final class InvalidUsn extends SsdpError {
  const InvalidUsn();

  @override
  String get debugName => 'InvalidUsn';

  @override
  bool operator ==(Object other) => other is InvalidUsn;

  @override
  int get hashCode => 10;

  @override
  String toString() => 'invalid SSDP USN/UDN';
}

/// The response target did not match the requested target.
final class SearchTargetMismatch extends SsdpError {
  const SearchTargetMismatch({required this.expected, required this.actual});

  final String expected;
  final String actual;

  @override
  String get debugName => 'SearchTargetMismatch';

  @override
  bool operator ==(Object other) =>
      other is SearchTargetMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'SSDP response target `$actual` does not match requested `$expected`';
}

/// The USN target did not match the response target.
final class UsnTargetMismatch extends SsdpError {
  const UsnTargetMismatch({required this.expected, required this.actual});

  final String expected;
  final String? actual;

  @override
  String get debugName => 'UsnTargetMismatch';

  @override
  bool operator ==(Object other) =>
      other is UsnTargetMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'SSDP USN target ${_debugOption(actual)} does not match response target `$expected`';
}

/// Mirrors Rust `{:?}` on `Option<String>` for ASCII-only inputs: `None`,
/// or `Some("...")` with Rust `str` Debug escaping. Only ASCII bytes can
/// reach here (the datagram encoding gate), so only the ASCII escape table
/// is needed: short forms for `" \ \n \r \t \0`, `\u{h}` with minimal
/// lowercase hex for every other C0 byte and DEL.
String _debugOption(String? value) {
  if (value == null) return 'None';
  final buffer = StringBuffer('Some("');
  for (var i = 0; i < value.length; i++) {
    final unit = value.codeUnitAt(i);
    switch (unit) {
      case 0x22:
        buffer.write(r'\"');
      case 0x5c:
        buffer.write(r'\\');
      case 0x0a:
        buffer.write(r'\n');
      case 0x0d:
        buffer.write(r'\r');
      case 0x09:
        buffer.write(r'\t');
      case 0x00:
        buffer.write(r'\0');
      default:
        if (unit >= 0x20 && unit <= 0x7e) {
          buffer.writeCharCode(unit);
        } else {
          buffer.write('\\u{${unit.toRadixString(16)}}');
        }
    }
  }
  buffer.write('")');
  return buffer.toString();
}

/// Renders one canonical `M-SEARCH` datagram for [request].
List<int> encodeMSearch(SearchRequest request) {
  _validateSearchTarget(request.searchTarget);
  if (request.maximumWaitSeconds < 1 || request.maximumWaitSeconds > 5) {
    throw InvalidMaximumWait(request.maximumWaitSeconds);
  }
  _validateHeaderValue('USER-AGENT', request.userAgent, 256);
  return utf8.encode(
    'M-SEARCH * HTTP/1.1\r\n'
    'HOST: $ssdpIpv4Host\r\n'
    'MAN: "ssdp:discover"\r\n'
    'MX: ${request.maximumWaitSeconds}\r\n'
    'ST: ${request.searchTarget}\r\n'
    'USER-AGENT: ${request.userAgent}\r\n'
    '\r\n',
  );
}

/// Decodes one search response, correlating it against [requestedTarget].
SearchResponse decodeSearchResponse(List<int> bytes, String requestedTarget) {
  _validateSearchTarget(requestedTarget);
  if (bytes.length > maxDatagramBytes) {
    throw DatagramTooLarge(actual: bytes.length, maximum: maxDatagramBytes);
  }
  if (!bytes.every((byte) => byte <= 0x7f)) {
    throw const InvalidEncoding();
  }
  final source = String.fromCharCodes(bytes);
  if (!source.endsWith('\r\n\r\n')) throw const MissingTerminator();
  final head = source.substring(0, source.length - 4);
  if (head.contains('\r\n\r\n')) throw const UnexpectedBody();

  // `split` never yields an empty list, so `lines[0]` always exists.
  final lines = head.split('\r\n');
  if (lines[0] != 'HTTP/1.1 200 OK') throw const InvalidStatusLine();
  final headers = <String, String>{};
  final headerLines = lines.sublist(1);
  for (var index = 0; index < headerLines.length; index++) {
    if (index >= maxHeaderLines) throw const TooManyHeaders();
    final line = headerLines[index];
    if (line.length > maxHeaderLineBytes) throw const HeaderLineTooLong();
    if (line.startsWith(' ') || line.startsWith('\t')) {
      throw const InvalidHeaderLine();
    }
    final colon = line.indexOf(':');
    if (colon < 0) throw const InvalidHeaderLine();
    final name = line.substring(0, colon);
    if (name.isEmpty || !_isToken(name)) throw const InvalidHeaderLine();
    final key = name.toLowerCase();
    final value = line.substring(colon + 1).trim();
    if (value.contains('\r') || value.contains('\n')) {
      throw const InvalidHeaderLine();
    }
    if (headers.containsKey(key)) throw DuplicateHeader(key);
    headers[key] = value;
  }

  final ext = _required(headers, 'ext');
  if (ext.isNotEmpty) throw const InvalidExt();
  final location = _requiredNonempty(headers, 'location');
  final server = _requiredNonempty(headers, 'server');
  final searchTarget = _requiredNonempty(headers, 'st');
  _validateSearchTarget(searchTarget);
  _correlateSearchTarget(requestedTarget, searchTarget);
  final uniqueServiceName = _requiredNonempty(headers, 'usn');
  if (uniqueServiceName.length > maxUsnBytes) throw const InvalidUsn();
  final parsed = _parseUsn(uniqueServiceName);
  final uniqueDeviceName = parsed.$1;
  final usnTarget = parsed.$2;
  _correlateUsnTarget(searchTarget, uniqueDeviceName, usnTarget);
  final maxAgeSeconds =
      _parseMaxAge(_requiredNonempty(headers, 'cache-control'));
  final bootId = _optionalU32(headers, 'bootid.upnp.org');
  final configId = _optionalU32(headers, 'configid.upnp.org');

  _validateHeaderValue('LOCATION', location, 2048);
  _validateHeaderValue('SERVER', server, 512);
  return SearchResponse(
    location: location,
    server: server,
    searchTarget: searchTarget,
    uniqueServiceName: uniqueServiceName,
    uniqueDeviceName: uniqueDeviceName,
    usnTarget: usnTarget,
    maxAgeSeconds: maxAgeSeconds,
    bootId: bootId,
    configId: configId,
  );
}

bool _isToken(String name) {
  // `!#$%&'*+-.^_`|~` plus ASCII alphanumerics, like the Rust table.
  const symbols = {
    0x21, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2a, 0x2b, 0x2d, 0x2e, //
    0x5e, 0x5f, 0x60, 0x7c, 0x7e, //
  };
  for (var i = 0; i < name.length; i++) {
    final unit = name.codeUnitAt(i);
    final alnum = (unit >= 0x30 && unit <= 0x39) ||
        (unit >= 0x41 && unit <= 0x5a) ||
        (unit >= 0x61 && unit <= 0x7a);
    if (!alnum && !symbols.contains(unit)) return false;
  }
  return true;
}

bool _isAscii(String value) {
  for (var i = 0; i < value.length; i++) {
    if (value.codeUnitAt(i) > 0x7f) return false;
  }
  return true;
}

void _validateSearchTarget(String value) {
  // The byte-length checks read as UTF-16 length: every rejected non-ASCII
  // input fails the ASCII check with the same error either way, and for
  // ASCII inputs the two lengths coincide. Condition order is likewise
  // unobservable — all four arms raise InvalidSearchTarget.
  if (value.isEmpty ||
      value.length > maxSearchTargetBytes ||
      !_isAscii(value) ||
      value.codeUnits.any((unit) => unit <= 0x20 || unit == 0x7f)) {
    throw const InvalidSearchTarget();
  }
  final supported = value == 'ssdp:all' ||
      value == 'upnp:rootdevice' ||
      value.startsWith('uuid:') ||
      value.startsWith('urn:');
  if (!supported) throw const InvalidSearchTarget();
}

void _validateHeaderValue(String field, String value, int maximum) {
  // Same length/ASCII reasoning as [_validateSearchTarget]: spaces stay
  // legal here (strict `<`, like the Rust `byte < b' '`), only C0
  // controls and DEL are rejected.
  if (value.isEmpty ||
      value.length > maximum ||
      !_isAscii(value) ||
      value.codeUnits.any((unit) => unit < 0x20 || unit == 0x7f)) {
    throw InvalidRequestField(field);
  }
}

String _required(Map<String, String> headers, String name) {
  final value = headers[name];
  if (value == null) throw MissingHeader(name);
  return value;
}

String _requiredNonempty(Map<String, String> headers, String name) {
  final value = _required(headers, name);
  if (value.isEmpty) throw MissingHeader(name);
  return value;
}

int _parseMaxAge(String value) {
  int? found;
  for (final directive in value.split(',')) {
    final trimmed = directive.trim();
    if (!trimmed.startsWith('max-age=')) continue;
    final raw = trimmed.substring('max-age='.length);
    if (found != null || raw.isEmpty || !_isDigits(raw)) {
      throw const InvalidCacheControl();
    }
    // Dart ints are 64-bit: digit strings past int64 range throw instead
    // of overflowing like the Rust u32 parse. Both map to the same error.
    try {
      found = int.parse(raw);
    } on FormatException {
      throw const InvalidCacheControl();
    }
  }
  if (found == null || found < 1 || found > maxCacheAgeSeconds) {
    throw const InvalidCacheControl();
  }
  return found;
}

bool _isDigits(String value) {
  for (var i = 0; i < value.length; i++) {
    final unit = value.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) return false;
  }
  return true;
}

int? _optionalU32(Map<String, String> headers, String name) {
  final value = headers[name];
  if (value == null) return null;
  if (value.isEmpty || !_isDigits(value)) {
    throw InvalidUnsignedHeader(name);
  }
  int parsed;
  try {
    parsed = int.parse(value);
  } on FormatException {
    throw InvalidUnsignedHeader(name);
  }
  if (parsed > maxUint32) throw InvalidUnsignedHeader(name);
  return parsed;
}

(String, String?) _parseUsn(String value) {
  String udn;
  String? target;
  final sep = value.indexOf('::');
  if (sep >= 0) {
    target = value.substring(sep + 2);
    if (target.isEmpty || target.contains('::')) throw const InvalidUsn();
    udn = value.substring(0, sep);
  } else {
    udn = value;
  }
  if (!udn.startsWith('uuid:')) throw const InvalidUsn();
  final identifier = udn.substring('uuid:'.length);
  if (identifier.isEmpty ||
      identifier.length > 128 ||
      !_isAscii(identifier) ||
      !_isUdnIdentifier(identifier)) {
    throw const InvalidUsn();
  }
  return (udn.toLowerCase(), target);
}

bool _isUdnIdentifier(String identifier) {
  for (var i = 0; i < identifier.length; i++) {
    final unit = identifier.codeUnitAt(i);
    final alnum = (unit >= 0x30 && unit <= 0x39) ||
        (unit >= 0x41 && unit <= 0x5a) ||
        (unit >= 0x61 && unit <= 0x7a);
    if (!alnum &&
        unit != 0x2d &&
        unit != 0x2e &&
        unit != 0x5f &&
        unit != 0x3a) {
      return false;
    }
  }
  return true;
}

void _correlateSearchTarget(String requested, String actual) {
  if (requested == 'ssdp:all' || requested == actual) return;
  throw SearchTargetMismatch(expected: requested, actual: actual);
}

void _correlateUsnTarget(
    String searchTarget, String uniqueDeviceName, String? actual) {
  // Both sides are ASCII (datagram gate + validated target), so
  // lowercasing both sides matches `eq_ignore_ascii_case` exactly.
  if (searchTarget.startsWith('uuid:')) {
    if (actual == null &&
        uniqueDeviceName.toLowerCase() == searchTarget.toLowerCase()) {
      return;
    }
  } else if (actual == searchTarget) {
    return;
  }
  throw UsnTargetMismatch(expected: searchTarget, actual: actual);
}
