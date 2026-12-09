/// Bounded allocation-free HTTP/1 fixed request-body length binding.
///
/// The Dart lane of the Rust `http1-fixed-request-body` crate.
/// It retains one caller-borrowed, potentially sensitive
/// request body under an explicit ceiling and encodes its exact
/// byte length as canonical shortest decimal into caller-owned
/// storage.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';

/// Largest request body admitted by this deliberately narrow boundary.
const maxHttp1FixedRequestBodyBytes = 1024 * 1024;

/// Largest decimal length value emitted for the package body ceiling.
const maxHttp1FixedRequestContentLengthBytes = 7;

/// Caller-owned resource limit for one fixed request body.
final class Http1FixedRequestBodyLimits {
  const Http1FixedRequestBodyLimits._(this.maximumBodyBytes);

  /// Validate the maximum body ceiling. Zero admits only an empty
  /// body. Negative ceilings are unrepresentable as the reference
  /// `usize` and throw [ArgumentError].
  factory Http1FixedRequestBodyLimits(int maximumBodyBytes) {
    if (maximumBodyBytes < 0) {
      throw ArgumentError.value(
          maximumBodyBytes, 'maximumBodyBytes', 'must not be negative');
    }
    if (maximumBodyBytes > maxHttp1FixedRequestBodyBytes) {
      throw const InvalidLimits();
    }
    return Http1FixedRequestBodyLimits._(maximumBodyBytes);
  }

  final int maximumBodyBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1FixedRequestBodyLimits &&
      other.maximumBodyBytes == maximumBodyBytes;

  @override
  int get hashCode => maximumBodyBytes.hashCode;

  @override
  String toString() =>
      'Http1FixedRequestBodyLimits { maximum_body_bytes: $maximumBodyBytes }';
}

/// Non-copyable evidence binding one borrowed body to its exact length.
///
/// The body view borrows the caller input (never copied), like
/// the reference's borrows.
final class Http1FixedRequestBody {
  const Http1FixedRequestBody._({
    required this.body,
    required this.contentLengthValueLength,
  });

  /// Return the exact body whose length was validated.
  final Uint8List body;

  /// Return the canonical decimal value's encoded byte length.
  final int contentLengthValueLength;

  /// Return the exact request body length in bytes.
  int get contentLength => body.length;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths escape.
  @override
  String toString() => 'Http1FixedRequestBody { body: "[REDACTED]", '
      'body_length: ${body.length}, content_length_value_length: '
      '$contentLengthValueLength }';
}

/// Non-copyable evidence binding one exact body to one exact validated field.
final class Http1FixedRequestContentLengthField {
  const Http1FixedRequestContentLengthField._({
    required this.body,
    required this.field,
  });

  /// Return the exact fixed request body retained by this binding.
  final Http1FixedRequestBody body;

  /// Return the exact validated Content-Length field retained by this binding.
  final Http1RequestHeaderField field;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths escape.
  @override
  String toString() =>
      'Http1FixedRequestContentLengthField { body: "[REDACTED]", '
      'body_length: ${body.contentLength}, field_name: "[REDACTED]", '
      'field_name_length: ${field.name.length}, field_value: "[REDACTED]", '
      'field_value_length: ${field.value.length} }';
}

/// Stable payload-free fixed request-body failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1FixedRequestBodyError>`.
sealed class Http1FixedRequestBodyError implements Exception {
  const Http1FixedRequestBodyError();
}

final class InvalidLimits extends Http1FixedRequestBodyError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP/1 fixed request-body limits';
}

final class BodyTooLong extends Http1FixedRequestBodyError {
  const BodyTooLong();

  @override
  bool operator ==(Object other) => other is BodyTooLong;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP/1 fixed request body exceeds its byte limit';
}

final class OutputTooSmall extends Http1FixedRequestBodyError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 2;

  @override
  String toString() =>
      'HTTP/1 fixed request content-length output is too small';
}

/// Stable payload-free fixed request Content-Length binding failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1FixedRequestContentLengthFieldError>`.
sealed class Http1FixedRequestContentLengthFieldError implements Exception {
  const Http1FixedRequestContentLengthFieldError();
}

final class NotContentLength extends Http1FixedRequestContentLengthFieldError {
  const NotContentLength();

  @override
  bool operator ==(Object other) => other is NotContentLength;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'HTTP/1 fixed request-body field is not Content-Length';
}

final class ContentLengthMismatch
    extends Http1FixedRequestContentLengthFieldError {
  const ContentLengthMismatch();

  @override
  bool operator ==(Object other) => other is ContentLengthMismatch;

  @override
  int get hashCode => 1;

  @override
  String toString() =>
      'HTTP/1 fixed request-body Content-Length does not match the exact body length';
}

int _decimalLength(int value) {
  if (value <= 9) {
    return 1;
  }
  if (value <= 99) {
    return 2;
  }
  if (value <= 999) {
    return 3;
  }
  if (value <= 9999) {
    return 4;
  }
  if (value <= 99999) {
    return 5;
  }
  if (value <= 999999) {
    return 6;
  }
  return 7;
}

bool _equalsIgnoreAsciiCase(Uint8List name, String expected) {
  if (name.length != expected.length) {
    return false;
  }
  for (var index = 0; index < name.length; index++) {
    var a = name[index];
    var b = expected.codeUnitAt(index);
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

/// Bind one borrowed body to its exact byte length under caller limits.
Http1FixedRequestBody validateHttp1FixedRequestBody(
  Uint8List body,
  Http1FixedRequestBodyLimits limits,
) {
  if (body.length > limits.maximumBodyBytes) {
    throw const BodyTooLong();
  }
  return Http1FixedRequestBody._(
    body: body,
    contentLengthValueLength: _decimalLength(body.length),
  );
}

/// Bind one exact fixed body to one exact validated Content-Length field.
///
/// The field name is matched with HTTP ASCII case-insensitivity.
/// Its value must be the canonical shortest-decimal encoding of
/// the retained body's exact byte length.
Http1FixedRequestContentLengthField bindHttp1FixedRequestContentLengthField(
  Http1FixedRequestBody body,
  Http1RequestHeaderField field,
) {
  if (!_equalsIgnoreAsciiCase(field.name, 'Content-Length')) {
    throw const NotContentLength();
  }

  final encodedLength = body.contentLengthValueLength;
  if (field.value.length != encodedLength) {
    throw const ContentLengthMismatch();
  }
  // The expected bytes are the canonical shortest decimal: equal
  // lengths (checked above) plus byte equality is exactly the
  // reference's write-then-compare.
  final expected = '${body.contentLength}'.codeUnits;
  for (var index = 0; index < encodedLength; index++) {
    if (field.value[index] != expected[index]) {
      throw const ContentLengthMismatch();
    }
  }

  return Http1FixedRequestContentLengthField._(body: body, field: field);
}

/// Encode the exact body length as canonical shortest decimal.
///
/// The output remains unchanged when its capacity is insufficient.
/// Returns a view of the exact encoded prefix.
Uint8List encodeHttp1FixedRequestContentLength(
  Http1FixedRequestBody body,
  Uint8List output,
) {
  final encodedLength = body.contentLengthValueLength;
  if (output.length < encodedLength) {
    throw const OutputTooSmall();
  }
  final digits = '${body.contentLength}'.codeUnits;
  output.setRange(0, encodedLength, digits);
  return Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
}
