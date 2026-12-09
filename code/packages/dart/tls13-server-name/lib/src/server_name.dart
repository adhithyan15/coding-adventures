/// Bounded TLS 1.3 `server_name` extension framing.
///
/// The Dart lane of the Rust `tls13-server-name` crate. RFC 6066
/// gives the ClientHello extension data a nested
/// two-byte-length-prefixed list containing typed server names.
/// The only defined name type is `host_name`, and a list cannot
/// contain two values of the same type. This library deliberately
/// admits exactly one DNS hostname, which is the only wire shape
/// a current TLS client can use without inventing future name
/// semantics.
///
/// The validated name is borrowed and encoding is
/// allocation-free. Decoding receives already-delimited
/// extension data and does not decide whether an extension is
/// present in the right handshake message.
library;

import 'dart:convert';
import 'dart:typed_data';

/// The IANA extension type for `server_name`.
const serverNameExtensionType = 0;

/// The only `NameType` currently defined by RFC 6066.
const hostNameType = 0;

/// The maximum textual DNS name length without a trailing root dot.
const maxDnsNameLength = 253;

/// The maximum DNS label length.
const maxDnsLabelLength = 63;

/// The maximum encoded extension-data length admitted by this package.
///
/// This includes the two-byte `ServerNameList` length, one-byte
/// name type, two-byte hostname length, and a maximum-size DNS
/// hostname.
const maxClientExtensionDataLength = 2 + 1 + 2 + maxDnsNameLength;

/// Stable, payload-free DNS hostname failure categories.
enum InvalidDnsNameKind {
  empty,
  tooLong,
  nonAscii,
  trailingDot,
  emptyLabel,
  labelTooLong,
  invalidCharacter,
  leadingHyphen,
  trailingHyphen,
  ipLiteral,
}

/// Stable, payload-free server-name framing and policy failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, ServerNameError>`.
sealed class ServerNameError implements Exception {
  const ServerNameError();
}

final class InvalidDnsName extends ServerNameError {
  const InvalidDnsName(this.kind);

  final InvalidDnsNameKind kind;

  @override
  bool operator ==(Object other) =>
      other is InvalidDnsName && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'invalid TLS server DNS name';
}

final class MalformedClientExtension extends ServerNameError {
  const MalformedClientExtension();

  @override
  bool operator ==(Object other) => other is MalformedClientExtension;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'malformed TLS client server-name extension';
}

final class UnsupportedNameType extends ServerNameError {
  const UnsupportedNameType();

  @override
  bool operator ==(Object other) => other is UnsupportedNameType;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'unsupported TLS server-name type';
}

final class OutputTooSmall extends ServerNameError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'output is too small for the TLS server-name extension';
}

final class MalformedServerAcknowledgement extends ServerNameError {
  const MalformedServerAcknowledgement();

  @override
  bool operator ==(Object other) => other is MalformedServerAcknowledgement;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'malformed TLS server-name acknowledgement';
}

bool _isAsciiAlphanumeric(int unit) =>
    (unit >= 0x30 && unit <= 0x39) ||
    (unit >= 0x41 && unit <= 0x5a) ||
    (unit >= 0x61 && unit <= 0x7a);

bool _isAsciiDigit(int unit) => unit >= 0x30 && unit <= 0x39;

bool _isAsciiHexDigit(int unit) =>
    _isAsciiDigit(unit) ||
    (unit >= 0x41 && unit <= 0x46) ||
    (unit >= 0x61 && unit <= 0x66);

/// The reference measures `str::len` (UTF-8 bytes). Dart strings
/// holding lone surrogates have no UTF-8 form; `utf8.encode`
/// substitutes the replacement character there, which keeps the
/// length total and deterministic for inputs the reference
/// cannot express.
int _utf8Length(String name) => utf8.encode(name).length;

bool _hasBomPrefix(Uint8List bytes) {
  const bom = [0xef, 0xbb, 0xbf];
  if (bytes.length < bom.length) {
    return false;
  }
  for (var index = 0; index < bom.length; index++) {
    if (bytes[index] != bom[index]) {
      return false;
    }
  }
  return true;
}

/// Strict UTF-8 decoding that preserves a leading BOM.
///
/// `utf8.decode` strips a leading BOM; the reference `from_utf8`
/// keeps it (and rejects the name as non-ASCII downstream), so
/// the stripped byte is re-attached. Malformed input throws the
/// same [InvalidDnsNameKind.nonAscii] the reference reports.
String _decodeName(Uint8List bytes) {
  late final String text;
  try {
    text = utf8.decode(bytes, allowMalformed: false);
  } on FormatException {
    throw const InvalidDnsName(InvalidDnsNameKind.nonAscii);
  }
  if (!_hasBomPrefix(bytes) || text.startsWith('\ufeff')) {
    return text;
  }
  return '\ufeff$text';
}

bool _isIpv4NumberComponent(String component) {
  var digits = component;
  if (digits.startsWith('0x') || digits.startsWith('0X')) {
    digits = digits.substring(2);
    if (digits.isEmpty) {
      return false;
    }
    for (var index = 0; index < digits.length; index++) {
      if (!_isAsciiHexDigit(digits.codeUnitAt(index))) {
        return false;
      }
    }
    return true;
  }
  for (var index = 0; index < digits.length; index++) {
    if (!_isAsciiDigit(digits.codeUnitAt(index))) {
      return false;
    }
  }
  return true;
}

bool _isIpv4Literal(String name) {
  final components = name.split('.');
  var count = 0;
  for (final component in components) {
    count += 1;
    if (count > 4 || component.isEmpty || !_isIpv4NumberComponent(component)) {
      return false;
    }
  }
  // Splitting always yields at least one component, so this is
  // always true — transcribed from the reference's terminal
  // `count != 0`.
  return count != 0;
}

void _validateDnsName(String name) {
  if (name.isEmpty) {
    throw const InvalidDnsName(InvalidDnsNameKind.empty);
  }
  if (_utf8Length(name) > maxDnsNameLength) {
    throw const InvalidDnsName(InvalidDnsNameKind.tooLong);
  }
  var ascii = true;
  for (var index = 0; index < name.length && ascii; index++) {
    ascii = name.codeUnitAt(index) <= 0x7f;
  }
  if (!ascii) {
    throw const InvalidDnsName(InvalidDnsNameKind.nonAscii);
  }
  if (name.endsWith('.')) {
    throw const InvalidDnsName(InvalidDnsNameKind.trailingDot);
  }
  if (name.contains(':') || _isIpv4Literal(name)) {
    throw const InvalidDnsName(InvalidDnsNameKind.ipLiteral);
  }

  // ASCII is established, so code units are bytes below.
  for (final label in name.split('.')) {
    if (label.isEmpty) {
      throw const InvalidDnsName(InvalidDnsNameKind.emptyLabel);
    }
    if (label.length > maxDnsLabelLength) {
      throw const InvalidDnsName(InvalidDnsNameKind.labelTooLong);
    }
    if (label.startsWith('-')) {
      throw const InvalidDnsName(InvalidDnsNameKind.leadingHyphen);
    }
    if (label.endsWith('-')) {
      throw const InvalidDnsName(InvalidDnsNameKind.trailingHyphen);
    }
    for (var index = 0; index < label.length; index++) {
      final unit = label.codeUnitAt(index);
      if (!_isAsciiAlphanumeric(unit) && unit != 0x2d) {
        throw const InvalidDnsName(InvalidDnsNameKind.invalidCharacter);
      }
    }
  }
}

/// One validated, borrowed DNS hostname for a ClientHello SNI extension.
///
/// The name is ASCII, contains no trailing dot or wildcard, is
/// not an IP literal, and satisfies the package's bounded
/// DNS-label profile. Case is preserved because DNS hostname
/// comparison is case-insensitive but the wire format does not
/// require normalization.
final class TlsServerName {
  const TlsServerName._(this._dnsName);

  final String _dnsName;

  /// Validate one application-selected DNS hostname.
  factory TlsServerName(String dnsName) {
    _validateDnsName(dnsName);
    return TlsServerName._(dnsName);
  }

  /// Decode exact ClientHello `server_name` extension data.
  ///
  /// The admitted profile contains exactly one `host_name`
  /// entry. Future or unknown name types fail closed rather
  /// than becoming supported implicitly.
  factory TlsServerName.decodeClientHello(Uint8List extensionData) {
    if (extensionData.length < 5) {
      throw const MalformedClientExtension();
    }

    final listLength = (extensionData[0] << 8) | extensionData[1];
    final nameType = extensionData[2];
    final nameLength = (extensionData[3] << 8) | extensionData[4];
    final rest = Uint8List.sublistView(extensionData, 5);

    if (listLength == 0 || listLength != extensionData.length - 2) {
      throw const MalformedClientExtension();
    }
    if (nameType != hostNameType) {
      throw const UnsupportedNameType();
    }

    if (nameLength == 0 || nameLength != rest.length) {
      throw const MalformedClientExtension();
    }

    final dnsName = _decodeName(rest);
    _validateDnsName(dnsName);
    return TlsServerName._(dnsName);
  }

  /// Return the validated hostname exactly as supplied by the caller.
  String get asString => _dnsName;

  /// Return the complete encoded ClientHello extension-data length.
  int get encodedLength => 2 + 1 + 2 + _dnsName.length;

  /// Encode exact ClientHello extension data into caller-owned output.
  ///
  /// Complete capacity is checked before output is modified.
  /// Returns the number of bytes written.
  int encodeClientHello(Uint8List output) {
    final encodedLength = this.encodedLength;
    if (output.length < encodedLength) {
      throw const OutputTooSmall();
    }

    final listLength = 1 + 2 + _dnsName.length;
    output[0] = (listLength >> 8) & 0xff;
    output[1] = listLength & 0xff;
    output[2] = hostNameType;
    output[3] = (_dnsName.length >> 8) & 0xff;
    output[4] = _dnsName.length & 0xff;
    output.setRange(5, encodedLength, _dnsName.codeUnits);
    return encodedLength;
  }

  /// Validate an EncryptedExtensions `server_name` acknowledgement.
  ///
  /// RFC 6066 requires the server's extension data to be empty.
  /// Presence and message-context authorization remain the
  /// caller's responsibility.
  void validateServerAcknowledgement(Uint8List extensionData) {
    if (extensionData.isEmpty) {
      return;
    }
    throw const MalformedServerAcknowledgement();
  }

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the length and label count escape.
  ///
  /// Validated names are ASCII-only, so the string length is the
  /// byte length the reference reports.
  @override
  String toString() => 'TlsServerName { length: ${_dnsName.length}, '
      'label_count: ${_dnsName.split('.').length}, .. }';

  @override
  bool operator ==(Object other) =>
      other is TlsServerName && other._dnsName == _dnsName;

  @override
  int get hashCode => _dnsName.hashCode;
}
