// SPDX-License-Identifier: Apache-2.0
//
// Bounded allocation-free `application/x-www-form-urlencoded`
// serialization: ordered borrowed UTF-8 name/value pairs are
// validated under explicit ceilings, then serialized into
// caller-owned storage.

import 'dart:convert';
import 'dart:typed_data';

/// Largest number of fields admitted by this deliberately narrow encoder.
const int maxFormUrlencodedFields = 64;

/// Largest UTF-8 byte length admitted for one name or value.
const int maxFormUrlencodedComponentBytes = 16 * 1024;

/// Largest complete encoded form body admitted by this encoder.
const int maxFormUrlencodedOutputBytes = 64 * 1024;

/// Stable payload-free form serialization failures.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
enum FormUrlEncodedError implements Exception {
  invalidLimits,
  tooManyFields,
  nameTooLong,
  valueTooLong,
  outputTooLong,
  outputTooSmall;

  /// The reference `Display` message.
  String get message => switch (this) {
        FormUrlEncodedError.invalidLimits => 'invalid form-urlencoded limits',
        FormUrlEncodedError.tooManyFields =>
          'form-urlencoded field count exceeds its limit',
        FormUrlEncodedError.nameTooLong =>
          'form-urlencoded field name exceeds its byte limit',
        FormUrlEncodedError.valueTooLong =>
          'form-urlencoded field value exceeds its byte limit',
        FormUrlEncodedError.outputTooLong =>
          'form-urlencoded output exceeds its byte limit',
        FormUrlEncodedError.outputTooSmall =>
          'form-urlencoded output buffer is too small',
      };

  @override
  String toString() => message;
}

/// One borrowed form field. The rendering redacts both components.
final class FormUrlEncodedField {
  /// Borrow a name/value pair.
  const FormUrlEncodedField(this.name, this.value);

  /// The field name.
  final String name;

  /// The field value.
  final String value;

  @override
  String toString() => 'FormUrlEncodedField { name: "[REDACTED]", name_length: '
      '${utf8.encode(name).length}, value: "[REDACTED]", value_length: '
      '${utf8.encode(value).length} }';
}

/// Caller-owned resource limits for one encoded form.
final class FormUrlEncodedLimits {
  const FormUrlEncodedLimits._(
    this.maximumFields,
    this.maximumComponentBytes,
    this.maximumOutputBytes,
  );

  /// Validate field-count, component, and output ceilings. Zero
  /// values are valid and admit only inputs whose corresponding
  /// size is zero. Negative values are unrepresentable as the
  /// reference `usize` inputs, so they join the invalid channel.
  factory FormUrlEncodedLimits(
    int maximumFields,
    int maximumComponentBytes,
    int maximumOutputBytes,
  ) {
    if (maximumFields < 0 ||
        maximumFields > maxFormUrlencodedFields ||
        maximumComponentBytes < 0 ||
        maximumComponentBytes > maxFormUrlencodedComponentBytes ||
        maximumOutputBytes < 0 ||
        maximumOutputBytes > maxFormUrlencodedOutputBytes) {
      throw FormUrlEncodedError.invalidLimits;
    }
    return FormUrlEncodedLimits._(
      maximumFields,
      maximumComponentBytes,
      maximumOutputBytes,
    );
  }

  /// The field-count ceiling.
  final int maximumFields;

  /// The per-component UTF-8 byte ceiling.
  final int maximumComponentBytes;

  /// The encoded-output byte ceiling.
  final int maximumOutputBytes;

  @override
  bool operator ==(Object other) =>
      other is FormUrlEncodedLimits &&
      other.maximumFields == maximumFields &&
      other.maximumComponentBytes == maximumComponentBytes &&
      other.maximumOutputBytes == maximumOutputBytes;

  @override
  int get hashCode =>
      Object.hash(maximumFields, maximumComponentBytes, maximumOutputBytes);

  @override
  String toString() => 'FormUrlEncodedLimits { maximum_fields: $maximumFields, '
      'maximum_component_bytes: $maximumComponentBytes, '
      'maximum_output_bytes: $maximumOutputBytes }';
}

/// Validated ordered form evidence.
final class FormUrlEncoded {
  FormUrlEncoded._(List<FormUrlEncodedField> fields, this.encodedLength)
      : _fields = List.unmodifiable(fields);

  final List<FormUrlEncodedField> _fields;

  /// The validated fields, in order. The list is a pinned copy:
  /// later caller mutation of the validated sequence is not visible.
  List<FormUrlEncodedField> get fields => _fields;

  /// The exact encoded size in bytes.
  final int encodedLength;

  @override
  String toString() => 'FormUrlEncoded { fields: "[REDACTED]", field_count: '
      '${_fields.length}, encoded_length: $encodedLength }';
}

/// Validate an ordered borrowed sequence and calculate its exact
/// encoded size.
FormUrlEncoded validateFormUrlencoded(
  List<FormUrlEncodedField> fields,
  FormUrlEncodedLimits limits,
) {
  if (fields.length > limits.maximumFields) {
    throw FormUrlEncodedError.tooManyFields;
  }
  // The reference threads `checked_add` through this
  // accumulation; every addend here is provably tiny (at most
  // 64 fields, each component at most 16 KiB wide with at most
  // 3 encoded bytes per byte, so the running total stays below
  // 2^23), so plain addition cannot overflow a 64-bit int.
  var encodedLength = 0;
  for (var index = 0; index < fields.length; index++) {
    final field = fields[index];
    final nameBytes = utf8.encode(field.name);
    final valueBytes = utf8.encode(field.value);
    if (nameBytes.length > limits.maximumComponentBytes) {
      throw FormUrlEncodedError.nameTooLong;
    }
    if (valueBytes.length > limits.maximumComponentBytes) {
      throw FormUrlEncodedError.valueTooLong;
    }
    if (index != 0) {
      encodedLength += 1;
    }
    encodedLength += _encodedComponentLength(nameBytes) +
        1 +
        _encodedComponentLength(valueBytes);
    if (encodedLength > limits.maximumOutputBytes) {
      throw FormUrlEncodedError.outputTooLong;
    }
  }
  return FormUrlEncoded._(fields, encodedLength);
}

/// Serialize validated form evidence into caller-owned storage.
///
/// Returns a view of the written prefix. The output remains
/// unchanged when its capacity is insufficient.
Uint8List encodeFormUrlencoded(FormUrlEncoded form, Uint8List output) {
  final encodedLength = form.encodedLength;
  if (output.length < encodedLength) {
    throw FormUrlEncodedError.outputTooSmall;
  }
  var offset = 0;
  final fields = form.fields;
  for (var index = 0; index < fields.length; index++) {
    if (index != 0) {
      output[offset] = 0x26; // '&'
      offset += 1;
    }
    offset = _encodeComponent(utf8.encode(fields[index].name), output, offset);
    output[offset] = 0x3d; // '='
    offset += 1;
    offset = _encodeComponent(utf8.encode(fields[index].value), output, offset);
  }
  assert(offset == encodedLength);
  return Uint8List.view(output.buffer, output.offsetInBytes, encodedLength);
}

int _encodedComponentLength(Uint8List bytes) {
  var length = 0;
  for (final byte in bytes) {
    length += _isUnescaped(byte) || byte == 0x20 ? 1 : 3;
  }
  return length;
}

int _encodeComponent(Uint8List bytes, Uint8List output, int offset) {
  for (final byte in bytes) {
    if (_isUnescaped(byte)) {
      output[offset] = byte;
      offset += 1;
    } else if (byte == 0x20) {
      output[offset] = 0x2b; // '+'
      offset += 1;
    } else {
      output[offset] = 0x25; // '%'
      output[offset + 1] = _hexDigits[byte >> 4];
      output[offset + 2] = _hexDigits[byte & 0x0f];
      offset += 3;
    }
  }
  return offset;
}

const _hexDigits = <int>[
  0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, // 0-7
  0x38, 0x39, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, // 8-9A-F
];

bool _isUnescaped(int byte) =>
    byte >= 0x30 && byte <= 0x39 || // 0-9
    byte >= 0x41 && byte <= 0x5a || // A-Z
    byte >= 0x61 && byte <= 0x7a || // a-z
    byte == 0x2a || // '*'
    byte == 0x2d || // '-'
    byte == 0x2e || // '.'
    byte == 0x5f; // '_'
