/// Bounded allocation-free HTTP/1 request-line validation and encoding.
///
/// The Dart lane of the Rust `http1-request-line` crate. It
/// accepts caller-borrowed method and origin-form target bytes,
/// validates them under explicit caller limits, and writes one
/// exact HTTP/1.0 or HTTP/1.1 request line into caller-owned
/// storage.
library;

import 'dart:typed_data';

/// Largest method accepted by this deliberately narrow encoder.
const maxHttp1RequestMethodBytes = 32;

/// Largest origin-form target accepted by this deliberately narrow encoder.
const maxHttp1RequestTargetBytes = 8 * 1024;

/// Largest complete request line, including spaces, version, and CRLF.
const maxHttp1RequestLineBytes = 8 * 1024;

/// HTTP versions admitted by this request-line encoder.
enum Http1RequestVersion { http10, http11 }

List<int> _versionBytes(Http1RequestVersion version) => switch (version) {
      Http1RequestVersion.http10 => 'HTTP/1.0'.codeUnits,
      Http1RequestVersion.http11 => 'HTTP/1.1'.codeUnits,
    };

String _versionDebug(Http1RequestVersion version) => switch (version) {
      Http1RequestVersion.http10 => 'Http10',
      Http1RequestVersion.http11 => 'Http11',
    };

/// Caller-owned resource limits for one request line.
final class Http1RequestLineLimits {
  const Http1RequestLineLimits._(
      this.maximumMethodBytes, this.maximumTargetBytes, this.maximumLineBytes);

  /// Validate method, target, and complete-line ceilings.
  ///
  /// Throws [InvalidLimits] when any ceiling is zero or exceeds
  /// its repository maximum (negatives are unrepresentable as
  /// the reference `usize` and rejected here the same way).
  factory Http1RequestLineLimits(
      int maximumMethodBytes, int maximumTargetBytes, int maximumLineBytes) {
    if (maximumMethodBytes <= 0 ||
        maximumMethodBytes > maxHttp1RequestMethodBytes ||
        maximumTargetBytes <= 0 ||
        maximumTargetBytes > maxHttp1RequestTargetBytes ||
        maximumLineBytes <= 0 ||
        maximumLineBytes > maxHttp1RequestLineBytes) {
      throw const InvalidLimits();
    }
    return Http1RequestLineLimits._(
        maximumMethodBytes, maximumTargetBytes, maximumLineBytes);
  }

  final int maximumMethodBytes;
  final int maximumTargetBytes;
  final int maximumLineBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1RequestLineLimits &&
      other.maximumMethodBytes == maximumMethodBytes &&
      other.maximumTargetBytes == maximumTargetBytes &&
      other.maximumLineBytes == maximumLineBytes;

  @override
  int get hashCode =>
      Object.hash(maximumMethodBytes, maximumTargetBytes, maximumLineBytes);

  @override
  String toString() =>
      'Http1RequestLineLimits { maximum_method_bytes: $maximumMethodBytes, '
      'maximum_target_bytes: $maximumTargetBytes, '
      'maximum_line_bytes: $maximumLineBytes }';
}

/// One validated borrowed request line.
///
/// Both views borrow the caller inputs (never copied), like the
/// reference's borrows.
final class Http1RequestLine {
  const Http1RequestLine._({
    required this.method,
    required this.target,
    required this.version,
    required this.encodedLength,
  });

  final Uint8List method;
  final Uint8List target;
  final Http1RequestVersion version;
  final int encodedLength;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths and version escape.
  @override
  String toString() => 'Http1RequestLine { method: "[REDACTED]", '
      'method_length: ${method.length}, target: "[REDACTED]", '
      'target_length: ${target.length}, version: ${_versionDebug(version)}, '
      'encoded_length: $encodedLength }';
}

/// Stable payload-free request-line failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1RequestLineError>`.
sealed class Http1RequestLineError implements Exception {
  const Http1RequestLineError();
}

final class InvalidLimits extends Http1RequestLineError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP/1 request-line limits';
}

final class EmptyMethod extends Http1RequestLineError {
  const EmptyMethod();

  @override
  bool operator ==(Object other) => other is EmptyMethod;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP/1 request method is empty';
}

final class MethodTooLong extends Http1RequestLineError {
  const MethodTooLong();

  @override
  bool operator ==(Object other) => other is MethodTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP/1 request method exceeds its byte limit';
}

final class InvalidMethod extends Http1RequestLineError {
  const InvalidMethod();

  @override
  bool operator ==(Object other) => other is InvalidMethod;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'invalid HTTP/1 request method';
}

final class EmptyTarget extends Http1RequestLineError {
  const EmptyTarget();

  @override
  bool operator ==(Object other) => other is EmptyTarget;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'HTTP/1 request target is empty';
}

final class TargetTooLong extends Http1RequestLineError {
  const TargetTooLong();

  @override
  bool operator ==(Object other) => other is TargetTooLong;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'HTTP/1 request target exceeds its byte limit';
}

final class TargetNotOriginForm extends Http1RequestLineError {
  const TargetNotOriginForm();

  @override
  bool operator ==(Object other) => other is TargetNotOriginForm;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'HTTP/1 request target is not origin-form';
}

final class InvalidTarget extends Http1RequestLineError {
  const InvalidTarget();

  @override
  bool operator ==(Object other) => other is InvalidTarget;

  @override
  int get hashCode => 7;

  @override
  String toString() => 'invalid HTTP/1 request target';
}

final class LineTooLong extends Http1RequestLineError {
  const LineTooLong();

  @override
  bool operator ==(Object other) => other is LineTooLong;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'HTTP/1 request line exceeds its byte limit';
}

final class OutputTooSmall extends Http1RequestLineError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'HTTP/1 request-line output is too small';
}

bool _isTokenByte(int byte) =>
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

bool _isPcharByte(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a) ||
    byte == 0x2d ||
    byte == 0x2e ||
    byte == 0x5f ||
    byte == 0x7e ||
    byte == 0x21 ||
    byte == 0x24 ||
    byte == 0x26 ||
    byte == 0x27 ||
    byte == 0x28 ||
    byte == 0x29 ||
    byte == 0x2a ||
    byte == 0x2b ||
    byte == 0x2c ||
    byte == 0x3b ||
    byte == 0x3d ||
    byte == 0x3a ||
    byte == 0x40;

bool _isAsciiHexDigit(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x46) ||
    (byte >= 0x61 && byte <= 0x66);

bool _isOriginFormTarget(Uint8List target) {
  var index = 0;
  var inQuery = false;
  while (index < target.length) {
    final byte = target[index];
    if (byte == 0x25) {
      if (index + 2 >= target.length ||
          !_isAsciiHexDigit(target[index + 1]) ||
          !_isAsciiHexDigit(target[index + 2])) {
        return false;
      }
      index += 3;
      continue;
    }
    if (!inQuery && byte == 0x3f) {
      inQuery = true;
    } else if (!(_isPcharByte(byte) ||
        byte == 0x2f ||
        (inQuery && byte == 0x3f))) {
      return false;
    }
    index += 1;
  }
  return true;
}

/// Validate one borrowed method, origin-form target, and version.
Http1RequestLine validateHttp1RequestLine(
  Uint8List method,
  Uint8List target,
  Http1RequestVersion version,
  Http1RequestLineLimits limits,
) {
  if (method.isEmpty) {
    throw const EmptyMethod();
  }
  if (method.length > limits.maximumMethodBytes) {
    throw const MethodTooLong();
  }
  for (var index = 0; index < method.length; index++) {
    if (!_isTokenByte(method[index])) {
      throw const InvalidMethod();
    }
  }
  if (target.isEmpty) {
    throw const EmptyTarget();
  }
  if (target.length > limits.maximumTargetBytes) {
    throw const TargetTooLong();
  }
  if (target[0] != 0x2f) {
    throw const TargetNotOriginForm();
  }
  if (!_isOriginFormTarget(target)) {
    throw const InvalidTarget();
  }

  // NOTE: the reference's `checked_add` chain cannot overflow
  // here: the method (at most 32 bytes) and target (at most 8192
  // bytes) already passed their ceiling checks, so the sum plus
  // the 12 separator/version/CRLF bytes is at most 8236 — the
  // overflow arm is removed as provably dead (the lane-59/60
  // precedent) and only the caller line-limit comparison remains.
  final encodedLength = method.length + target.length + 12;
  if (encodedLength > limits.maximumLineBytes) {
    throw const LineTooLong();
  }

  return Http1RequestLine._(
    method: method,
    target: target,
    version: version,
    encodedLength: encodedLength,
  );
}

/// Encode one previously validated request line into caller-owned storage.
///
/// The output remains unchanged when its capacity is insufficient.
/// Returns a view of the exact encoded prefix.
Uint8List encodeHttp1RequestLine(
  Http1RequestLine requestLine,
  Uint8List output,
) {
  final encodedLength = requestLine.encodedLength;
  if (output.length < encodedLength) {
    throw const OutputTooSmall();
  }

  var offset = 0;
  output.setRange(
      offset, offset + requestLine.method.length, requestLine.method);
  offset += requestLine.method.length;
  output[offset] = 0x20;
  offset += 1;
  output.setRange(
      offset, offset + requestLine.target.length, requestLine.target);
  offset += requestLine.target.length;
  output[offset] = 0x20;
  offset += 1;
  final versionBytes = _versionBytes(requestLine.version);
  output.setRange(offset, offset + versionBytes.length, versionBytes);
  offset += versionBytes.length;
  output[offset] = 0x0d;
  output[offset + 1] = 0x0a;
  return Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
}
