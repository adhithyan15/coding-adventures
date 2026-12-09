/// Bounded allocation-free HTTP/1 request Host authority encoding.
///
/// The Dart lane of the Rust `http1-request-host-authority`
/// crate. It validates a caller-borrowed ASCII DNS name and
/// optional non-zero port, then writes one exact lowercase Host
/// field value into caller storage.
library;

import 'dart:typed_data';

/// Largest DNS name admitted by this deliberately narrow boundary.
const maxHttp1RequestHostNameBytes = 253;

/// Largest encoded authority: DNS name, colon, and five decimal port digits.
const maxHttp1RequestHostAuthorityBytes = 259;

/// Caller-owned resource limits for one Host field value.
final class Http1RequestHostAuthorityLimits {
  const Http1RequestHostAuthorityLimits._(
      this.maximumHostBytes, this.maximumAuthorityBytes);

  /// Validate hostname and complete-authority ceilings.
  ///
  /// Throws [InvalidLimits] when either ceiling is zero or
  /// exceeds its repository maximum (negatives are
  /// unrepresentable as the reference `usize` and rejected here
  /// the same way).
  factory Http1RequestHostAuthorityLimits(
      int maximumHostBytes, int maximumAuthorityBytes) {
    if (maximumHostBytes <= 0 ||
        maximumHostBytes > maxHttp1RequestHostNameBytes ||
        maximumAuthorityBytes <= 0 ||
        maximumAuthorityBytes > maxHttp1RequestHostAuthorityBytes) {
      throw const InvalidLimits();
    }
    return Http1RequestHostAuthorityLimits._(
        maximumHostBytes, maximumAuthorityBytes);
  }

  final int maximumHostBytes;
  final int maximumAuthorityBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1RequestHostAuthorityLimits &&
      other.maximumHostBytes == maximumHostBytes &&
      other.maximumAuthorityBytes == maximumAuthorityBytes;

  @override
  int get hashCode => Object.hash(maximumHostBytes, maximumAuthorityBytes);

  @override
  String toString() =>
      'Http1RequestHostAuthorityLimits { maximum_host_bytes: $maximumHostBytes, '
      'maximum_authority_bytes: $maximumAuthorityBytes }';
}

/// One validated borrowed DNS authority.
///
/// The host view borrows the caller input (never copied), like
/// the reference's borrows.
final class Http1RequestHostAuthority {
  const Http1RequestHostAuthority._({
    required this.host,
    required this.port,
    required this.encodedLength,
  });

  final Uint8List host;
  final int? port;
  final int encodedLength;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the host length, the port, and the encoded
  /// length escape.
  @override
  String toString() => 'Http1RequestHostAuthority { host: "[REDACTED]", '
      'host_length: ${host.length}, '
      'port: ${port == null ? 'None' : 'Some($port)'}, '
      'encoded_length: $encodedLength }';
}

/// Stable payload-free Host authority failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1RequestHostAuthorityError>`.
sealed class Http1RequestHostAuthorityError implements Exception {
  const Http1RequestHostAuthorityError();
}

final class InvalidLimits extends Http1RequestHostAuthorityError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP/1 request Host authority limits';
}

final class EmptyHost extends Http1RequestHostAuthorityError {
  const EmptyHost();

  @override
  bool operator ==(Object other) => other is EmptyHost;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP/1 request Host DNS name is empty';
}

final class HostTooLong extends Http1RequestHostAuthorityError {
  const HostTooLong();

  @override
  bool operator ==(Object other) => other is HostTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP/1 request Host DNS name exceeds its byte limit';
}

final class EmptyLabel extends Http1RequestHostAuthorityError {
  const EmptyLabel();

  @override
  bool operator ==(Object other) => other is EmptyLabel;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'HTTP/1 request Host DNS name contains an empty label';
}

final class LabelTooLong extends Http1RequestHostAuthorityError {
  const LabelTooLong();

  @override
  bool operator ==(Object other) => other is LabelTooLong;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'HTTP/1 request Host DNS label exceeds 63 bytes';
}

final class InvalidLabel extends Http1RequestHostAuthorityError {
  const InvalidLabel();

  @override
  bool operator ==(Object other) => other is InvalidLabel;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'invalid HTTP/1 request Host DNS label';
}

final class IpLiteral extends Http1RequestHostAuthorityError {
  const IpLiteral();

  @override
  bool operator ==(Object other) => other is IpLiteral;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'HTTP/1 request Host authority is an IP literal';
}

final class ZeroPort extends Http1RequestHostAuthorityError {
  const ZeroPort();

  @override
  bool operator ==(Object other) => other is ZeroPort;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'HTTP/1 request Host authority port is zero';
}

final class AuthorityTooLong extends Http1RequestHostAuthorityError {
  const AuthorityTooLong();

  @override
  bool operator ==(Object other) => other is AuthorityTooLong;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'HTTP/1 request Host authority exceeds its byte limit';
}

final class OutputTooSmall extends Http1RequestHostAuthorityError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'HTTP/1 request Host authority output is too small';
}

bool _isAsciiAlphanumeric(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a);

bool _isAsciiDigit(int byte) => byte >= 0x30 && byte <= 0x39;

bool _isAsciiHexDigit(int byte) =>
    _isAsciiDigit(byte) ||
    (byte >= 0x41 && byte <= 0x46) ||
    (byte >= 0x61 && byte <= 0x66);

List<int> _labelBounds(Uint8List host) {
  final bounds = <int>[];
  var start = 0;
  for (var index = 0; index <= host.length; index++) {
    if (index == host.length || host[index] == 0x2e) {
      bounds.add(start);
      bounds.add(index);
      start = index + 1;
    }
  }
  return bounds;
}

void _validateDnsName(Uint8List host) {
  final bounds = _labelBounds(host);
  for (var cursor = 0; cursor < bounds.length; cursor += 2) {
    final start = bounds[cursor];
    final end = bounds[cursor + 1];
    if (end == start) {
      throw const EmptyLabel();
    }
    if (end - start > 63) {
      throw const LabelTooLong();
    }
    var valid = _isAsciiAlphanumeric(host[start]) &&
        _isAsciiAlphanumeric(host[end - 1]);
    for (var index = start; valid && index < end; index++) {
      final byte = host[index];
      valid = _isAsciiAlphanumeric(byte) || byte == 0x2d;
    }
    if (!valid) {
      throw const InvalidLabel();
    }
  }
}

bool _isNumericAddressComponent(Uint8List host, int start, int end) {
  var digits = start;
  if (end - start >= 2 &&
      host[start] == 0x30 &&
      (host[start + 1] == 0x78 || host[start + 1] == 0x58)) {
    digits = start + 2;
    if (digits == end) {
      return false;
    }
    for (var index = digits; index < end; index++) {
      if (!_isAsciiHexDigit(host[index])) {
        return false;
      }
    }
    return true;
  }
  // NOTE: no empty check here. DNS validation already ran, so
  // every component is non-empty; only the `0x`-with-no-digits
  // shape above can still be empty, and it returns there. An
  // `isEmpty` guard would be a provably-dead arm (the lane-59/60
  // precedent).
  for (var index = digits; index < end; index++) {
    if (!_isAsciiDigit(host[index])) {
      return false;
    }
  }
  return true;
}

bool _isNumericAddressLiteral(Uint8List host) {
  final bounds = _labelBounds(host);
  var componentCount = 0;
  for (var cursor = 0; cursor < bounds.length; cursor += 2) {
    componentCount += 1;
    if (componentCount > 4 ||
        !_isNumericAddressComponent(host, bounds[cursor], bounds[cursor + 1])) {
      return false;
    }
  }
  // Splitting always yields at least one component, so this is
  // always true — transcribed from the reference's terminal
  // `component_count != 0`.
  return componentCount != 0;
}

int _decimalLength(int port) {
  if (port <= 9) {
    return 1;
  }
  if (port <= 99) {
    return 2;
  }
  if (port <= 999) {
    return 3;
  }
  if (port <= 9999) {
    return 4;
  }
  return 5;
}

/// Validate one borrowed ASCII DNS name and optional explicit port.
///
/// Ports outside `0..65535` are unrepresentable as the reference
/// `u16` and throw [ArgumentError]; port zero itself throws
/// [ZeroPort], like the reference.
Http1RequestHostAuthority validateHttp1RequestHostAuthority(
  Uint8List host,
  int? port,
  Http1RequestHostAuthorityLimits limits,
) {
  if (port != null && (port < 0 || port > 65535)) {
    throw ArgumentError.value(
        port, 'port', 'must be a u16 port number or null');
  }
  if (host.isEmpty) {
    throw const EmptyHost();
  }
  if (host.length > limits.maximumHostBytes) {
    throw const HostTooLong();
  }
  _validateDnsName(host);
  if (_isNumericAddressLiteral(host)) {
    throw const IpLiteral();
  }
  if (port == 0) {
    throw const ZeroPort();
  }

  // NOTE: the reference's `checked_add` cannot overflow here: the
  // host already passed its 253-byte ceiling and the port suffix
  // is at most 1 + 5 bytes, so the sum is at most 259 — the
  // overflow arm is removed as provably dead (the lane-59/60
  // precedent) and only the caller authority-limit comparison
  // remains.
  final encodedLength =
      host.length + (port == null ? 0 : 1 + _decimalLength(port));
  if (encodedLength > limits.maximumAuthorityBytes) {
    throw const AuthorityTooLong();
  }

  return Http1RequestHostAuthority._(
    host: host,
    port: port,
    encodedLength: encodedLength,
  );
}

/// Encode one validated authority into caller-owned storage.
///
/// The output remains unchanged when its capacity is insufficient.
/// Returns a view of the exact encoded prefix.
Uint8List encodeHttp1RequestHostAuthority(
  Http1RequestHostAuthority authority,
  Uint8List output,
) {
  final encodedLength = authority.encodedLength;
  if (output.length < encodedLength) {
    throw const OutputTooSmall();
  }

  for (var index = 0; index < authority.host.length; index++) {
    final byte = authority.host[index];
    output[index] = byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte;
  }
  var offset = authority.host.length;
  final port = authority.port;
  if (port != null) {
    output[offset] = 0x3a;
    offset += 1;
    final digits = '$port'.codeUnits;
    output.setRange(offset, offset + digits.length, digits);
  }
  return Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
}
