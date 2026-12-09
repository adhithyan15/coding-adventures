/// Bounded allocation-free HTTP/1 request-header field encoding.
///
/// The Dart lane of the Rust `http1-request-header-field`
/// crate. It validates one caller-borrowed token field name and
/// a deliberately narrow ASCII field value under explicit
/// limits, then writes one exact field line into caller-owned
/// storage. Values are treated as potentially sensitive.
library;

import 'dart:typed_data';

/// Largest field name accepted by this deliberately narrow encoder.
const maxHttp1RequestHeaderNameBytes = 256;

/// Largest field value accepted by this deliberately narrow encoder.
const maxHttp1RequestHeaderValueBytes = 8 * 1024;

/// Largest complete field line, including separator and CRLF.
const maxHttp1RequestHeaderLineBytes = 8 * 1024;

/// Caller-owned resource limits for one request-header field line.
final class Http1RequestHeaderFieldLimits {
  const Http1RequestHeaderFieldLimits._(
      this.maximumNameBytes, this.maximumValueBytes, this.maximumLineBytes);

  /// Validate field-name, field-value, and complete-line ceilings.
  ///
  /// Throws [InvalidLimits] when the name maximum is not in
  /// `1..=maxHttp1RequestHeaderNameBytes`, the value maximum
  /// exceeds `maxHttp1RequestHeaderValueBytes`, or the line
  /// maximum is not in `1..=maxHttp1RequestHeaderLineBytes`
  /// (the reference rejects zero there; negatives are
  /// unrepresentable as the reference `usize` and rejected here
  /// the same way). A zero value maximum is valid, like the
  /// reference; a negative one throws [ArgumentError].
  factory Http1RequestHeaderFieldLimits(
      int maximumNameBytes, int maximumValueBytes, int maximumLineBytes) {
    if (maximumNameBytes <= 0 ||
        maximumNameBytes > maxHttp1RequestHeaderNameBytes ||
        maximumValueBytes > maxHttp1RequestHeaderValueBytes ||
        maximumLineBytes <= 0 ||
        maximumLineBytes > maxHttp1RequestHeaderLineBytes) {
      throw const InvalidLimits();
    }
    if (maximumValueBytes < 0) {
      throw ArgumentError.value(
          maximumValueBytes, 'maximumValueBytes', 'must not be negative');
    }
    return Http1RequestHeaderFieldLimits._(
        maximumNameBytes, maximumValueBytes, maximumLineBytes);
  }

  final int maximumNameBytes;
  final int maximumValueBytes;
  final int maximumLineBytes;

  @override
  bool operator ==(Object other) =>
      other is Http1RequestHeaderFieldLimits &&
      other.maximumNameBytes == maximumNameBytes &&
      other.maximumValueBytes == maximumValueBytes &&
      other.maximumLineBytes == maximumLineBytes;

  @override
  int get hashCode =>
      Object.hash(maximumNameBytes, maximumValueBytes, maximumLineBytes);

  @override
  String toString() =>
      'Http1RequestHeaderFieldLimits { maximum_name_bytes: $maximumNameBytes, '
      'maximum_value_bytes: $maximumValueBytes, '
      'maximum_line_bytes: $maximumLineBytes }';
}

/// One validated borrowed request-header field.
///
/// Both views borrow the caller inputs (never copied), like the
/// reference's borrows.
final class Http1RequestHeaderField {
  const Http1RequestHeaderField._({
    required this.name,
    required this.value,
    required this.encodedLength,
  });

  final Uint8List name;
  final Uint8List value;
  final int encodedLength;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: only the lengths escape.
  @override
  String toString() => 'Http1RequestHeaderField { name: "[REDACTED]", '
      'name_length: ${name.length}, value: "[REDACTED]", '
      'value_length: ${value.length}, encoded_length: $encodedLength }';
}

/// Stable payload-free request-header field failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1RequestHeaderFieldError>`.
sealed class Http1RequestHeaderFieldError implements Exception {
  const Http1RequestHeaderFieldError();
}

final class InvalidLimits extends Http1RequestHeaderFieldError {
  const InvalidLimits();

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'invalid HTTP/1 request-header field limits';
}

final class EmptyName extends Http1RequestHeaderFieldError {
  const EmptyName();

  @override
  bool operator ==(Object other) => other is EmptyName;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'HTTP/1 request-header field name is empty';
}

final class NameTooLong extends Http1RequestHeaderFieldError {
  const NameTooLong();

  @override
  bool operator ==(Object other) => other is NameTooLong;

  @override
  int get hashCode => 2;

  @override
  String toString() =>
      'HTTP/1 request-header field name exceeds its byte limit';
}

final class InvalidName extends Http1RequestHeaderFieldError {
  const InvalidName();

  @override
  bool operator ==(Object other) => other is InvalidName;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'invalid HTTP/1 request-header field name';
}

final class ValueTooLong extends Http1RequestHeaderFieldError {
  const ValueTooLong();

  @override
  bool operator ==(Object other) => other is ValueTooLong;

  @override
  int get hashCode => 4;

  @override
  String toString() =>
      'HTTP/1 request-header field value exceeds its byte limit';
}

final class InvalidValue extends Http1RequestHeaderFieldError {
  const InvalidValue();

  @override
  bool operator ==(Object other) => other is InvalidValue;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'invalid HTTP/1 request-header field value';
}

final class ValueHasOuterWhitespace extends Http1RequestHeaderFieldError {
  const ValueHasOuterWhitespace();

  @override
  bool operator ==(Object other) => other is ValueHasOuterWhitespace;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'HTTP/1 request-header field value has outer whitespace';
}

final class LineTooLong extends Http1RequestHeaderFieldError {
  const LineTooLong();

  @override
  bool operator ==(Object other) => other is LineTooLong;

  @override
  int get hashCode => 7;

  @override
  String toString() =>
      'HTTP/1 request-header field line exceeds its byte limit';
}

final class OutputTooSmall extends Http1RequestHeaderFieldError {
  const OutputTooSmall();

  @override
  bool operator ==(Object other) => other is OutputTooSmall;

  @override
  int get hashCode => 8;

  @override
  String toString() => 'HTTP/1 request-header field output is too small';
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

bool _isFieldValueByte(int byte) =>
    byte == 0x09 || (byte >= 0x20 && byte <= 0x7e);

/// Validate one borrowed request-header field name and value.
Http1RequestHeaderField validateHttp1RequestHeaderField(
  Uint8List name,
  Uint8List value,
  Http1RequestHeaderFieldLimits limits,
) {
  if (name.isEmpty) {
    throw const EmptyName();
  }
  if (name.length > limits.maximumNameBytes) {
    throw const NameTooLong();
  }
  for (var index = 0; index < name.length; index++) {
    if (!_isTokenByte(name[index])) {
      throw const InvalidName();
    }
  }
  if (value.length > limits.maximumValueBytes) {
    throw const ValueTooLong();
  }
  for (var index = 0; index < value.length; index++) {
    if (!_isFieldValueByte(value[index])) {
      throw const InvalidValue();
    }
  }
  if (value.isNotEmpty &&
      (value.first == 0x20 ||
          value.first == 0x09 ||
          value.last == 0x20 ||
          value.last == 0x09)) {
    throw const ValueHasOuterWhitespace();
  }

  // NOTE: the reference's `checked_add` chain cannot overflow
  // here: the name (at most 256 bytes) and value (at most 8192
  // bytes) already passed their ceiling checks, so the sum plus
  // the 4 separator/CRLF bytes is at most 8452 — the overflow
  // arm is removed as provably dead (the lane-59/60 precedent)
  // and only the caller line-limit comparison remains.
  final encodedLength = name.length + value.length + 4;
  if (encodedLength > limits.maximumLineBytes) {
    throw const LineTooLong();
  }

  return Http1RequestHeaderField._(
    name: name,
    value: value,
    encodedLength: encodedLength,
  );
}

/// Encode one previously validated request-header field into caller storage.
///
/// The output remains unchanged when its capacity is insufficient.
/// Returns a view of the exact encoded prefix.
Uint8List encodeHttp1RequestHeaderField(
  Http1RequestHeaderField field,
  Uint8List output,
) {
  final encodedLength = field.encodedLength;
  if (output.length < encodedLength) {
    throw const OutputTooSmall();
  }

  var offset = 0;
  output.setRange(offset, offset + field.name.length, field.name);
  offset += field.name.length;
  output[offset] = 0x3a;
  output[offset + 1] = 0x20;
  offset += 2;
  output.setRange(offset, offset + field.value.length, field.value);
  offset += field.value.length;
  output[offset] = 0x0d;
  output[offset + 1] = 0x0a;
  offset += 2;
  assert(offset == encodedLength);
  return Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
}
