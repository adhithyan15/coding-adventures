library;

// SPDX-License-Identifier: Apache-2.0
//
// Strict bounded Network UPS Tools read-only protocol framing.
//
// Encodes `LIST VAR` requests and decodes the correlated
// `BEGIN LIST VAR` … `END LIST VAR` responses with fixed
// byte, variable, and name budgets.
//
// Fidelity notes: failures throw [NutProtocolError] (the
// reference returns `Result`; Dart has no `Result`). All
// byte counts and byte-wise checks run over UTF-8 bytes,
// never UTF-16 units. `String.toString` renders the
// reference `Display` (raw payloads); [NutProtocolError.debugName]
// renders the derived `Debug` (`{:?}` string escapes, with
// the lane-46 unassigned-Cn boundary). Dart's UTF-8 decoder
// strips a leading BOM while Rust's preserves it, so a
// leading BOM is detected and re-attached before decoding.
// The quote parser's control-character arm is provably dead
// (every line is screened for controls before parsing) and is
// omitted with proof; quote, escape, and byte-limit errors
// keep their exact precedence.

import 'dart:convert';

/// Crate version.
const version = '0.1.0';

/// Default NUT port.
const defaultPort = 3493;

/// Largest accepted response line, in bytes.
const maxLineBytes = 4096;

/// Largest accepted response, in bytes.
const maxResponseBytes = 65536;

/// Largest accepted variable count.
const maxVariables = 64;

/// Largest accepted name, in bytes.
const maxNameBytes = 128;

/// Largest decoded value, in bytes.
const maxValueBytes = 1024;

/// Strict bounded NUT protocol failure.
sealed class NutProtocolError implements Exception {
  const NutProtocolError._();

  /// A name fails token validation ([field] names the field).
  factory NutProtocolError.invalidName(String field) => NutInvalidName._(field);

  /// The response exceeds the byte limit.
  static const responseTooLarge = NutResponseTooLarge();

  /// A response line exceeds the byte limit.
  static const lineTooLong = NutLineTooLong();

  /// The response is not valid UTF-8.
  static const invalidUtf8 = NutInvalidUtf8();

  /// A malformed response with details.
  factory NutProtocolError.malformed(String message) => NutMalformed._(message);

  /// A server error line.
  factory NutProtocolError.serverError(String message) =>
      NutServerError._(message);

  /// A UPS name mismatch.
  factory NutProtocolError.upsMismatch({
    required String expected,
    required String actual,
  }) =>
      NutUpsMismatch._(expected, actual);

  /// A duplicate variable name.
  factory NutProtocolError.duplicateVariable(String name) =>
      NutDuplicateVariable._(name);

  /// Too many variables.
  static const tooManyVariables = NutTooManyVariables();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// A name fails token validation.
final class NutInvalidName extends NutProtocolError {
  const NutInvalidName._(this.field) : super._();

  /// The field name (`UPS name` or `variable name`).
  final String field;

  @override
  bool operator ==(Object other) =>
      other is NutInvalidName && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String get debugName => 'InvalidName { field: ${_q(field)} }';

  @override
  String toString() => 'invalid NUT $field';
}

/// The response exceeds the byte limit.
final class NutResponseTooLarge extends NutProtocolError {
  const NutResponseTooLarge() : super._();

  @override
  bool operator ==(Object other) => other is NutResponseTooLarge;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'ResponseTooLarge';

  @override
  String toString() => 'NUT response exceeds the byte limit';
}

/// A response line exceeds the byte limit.
final class NutLineTooLong extends NutProtocolError {
  const NutLineTooLong() : super._();

  @override
  bool operator ==(Object other) => other is NutLineTooLong;

  @override
  int get hashCode => 2;

  @override
  String get debugName => 'LineTooLong';

  @override
  String toString() => 'NUT response line exceeds the byte limit';
}

/// The response is not valid UTF-8.
final class NutInvalidUtf8 extends NutProtocolError {
  const NutInvalidUtf8() : super._();

  @override
  bool operator ==(Object other) => other is NutInvalidUtf8;

  @override
  int get hashCode => 3;

  @override
  String get debugName => 'InvalidUtf8';

  @override
  String toString() => 'NUT response is not valid UTF-8';
}

/// A malformed response with details.
final class NutMalformed extends NutProtocolError {
  const NutMalformed._(this.message) : super._();

  /// The details.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is NutMalformed && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String get debugName => 'Malformed(${_q(message)})';

  @override
  String toString() => 'malformed NUT response: $message';
}

/// A server error line.
final class NutServerError extends NutProtocolError {
  const NutServerError._(this.message) : super._();

  /// The server message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is NutServerError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String get debugName => 'ServerError(${_q(message)})';

  @override
  String toString() => 'NUT server error: $message';
}

/// A UPS name mismatch.
final class NutUpsMismatch extends NutProtocolError {
  const NutUpsMismatch._(this.expected, this.actual) : super._();

  /// The expected name.
  final String expected;

  /// The actual name.
  final String actual;

  @override
  bool operator ==(Object other) =>
      other is NutUpsMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String get debugName =>
      'UpsMismatch { expected: ${_q(expected)}, actual: ${_q(actual)} }';

  @override
  String toString() =>
      'NUT UPS name mismatch: expected `$expected`, got `$actual`';
}

/// A duplicate variable name.
final class NutDuplicateVariable extends NutProtocolError {
  const NutDuplicateVariable._(this.name) : super._();

  /// The duplicated name.
  final String name;

  @override
  bool operator ==(Object other) =>
      other is NutDuplicateVariable && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String get debugName => 'DuplicateVariable(${_q(name)})';

  @override
  String toString() => 'duplicate NUT variable `$name`';
}

/// Too many variables.
final class NutTooManyVariables extends NutProtocolError {
  const NutTooManyVariables() : super._();

  @override
  bool operator ==(Object other) => other is NutTooManyVariables;

  @override
  int get hashCode => 8;

  @override
  String get debugName => 'TooManyVariables';

  @override
  String toString() => 'NUT response has too many variables';
}

/// A correlated variable.
final class NutVariable {
  const NutVariable({required this.name, required this.value});

  /// The variable name.
  final String name;

  /// The decoded value.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is NutVariable && other.name == name && other.value == value;

  @override
  int get hashCode => Object.hash(name, value);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'NutVariable { name: ${_q(name)}, value: ${_q(value)} }';
}

/// A decoded variable listing.
final class ListVarResponse {
  const ListVarResponse({required this.upsName, required this.variables});

  /// The correlated UPS name.
  final String upsName;

  /// The variables in response order.
  final List<NutVariable> variables;

  @override
  bool operator ==(Object other) =>
      other is ListVarResponse &&
      other.upsName == upsName &&
      _variablesEqual(other.variables, variables);

  @override
  int get hashCode => Object.hash(upsName, Object.hashAll(variables));

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'ListVarResponse { ups_name: ${_q(upsName)}, '
      'variables: [${variables.map((v) => v.toString()).join(', ')}] }';
}

bool _variablesEqual(List<NutVariable> a, List<NutVariable> b) {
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

/// Validate a UPS name token.
void validateUpsName(String value) {
  _validateToken(value, 'UPS name');
}

/// Validate a variable name token.
void validateVariableName(String value) {
  _validateToken(value, 'variable name');
}

/// Encode a `LIST VAR` request.
List<int> encodeListVarRequest(String upsName) {
  validateUpsName(upsName);
  return 'LIST VAR $upsName\n'.codeUnits;
}

/// Render the expected list terminator line (without newline).
String listVarEndLine(String upsName) {
  validateUpsName(upsName);
  return 'END LIST VAR $upsName';
}

/// Decode a correlated variable listing.
ListVarResponse decodeListVarResponse(
  List<int> bytes,
  String expectedUpsName,
) {
  validateUpsName(expectedUpsName);
  if (bytes.length > maxResponseBytes) {
    throw NutProtocolError.responseTooLarge;
  }
  final String text;
  try {
    text = _decodeUtf8(bytes);
  } on FormatException {
    throw NutProtocolError.invalidUtf8;
  }
  if (!text.endsWith('\n')) {
    throw NutProtocolError.malformed('response must end with a newline');
  }
  // `split_terminator` drops the single empty tail after the final newline.
  final raw = text.split('\n');
  raw.removeLast();
  final lines = [
    for (final line in raw)
      line.endsWith('\r') ? line.substring(0, line.length - 1) : line,
  ];
  // Proof: text is non-empty and ends with '\n', so the
  // split yields at least two parts and one survives the tail
  // drop — the reference's missing-header arm is unreachable.
  final first = lines.first;
  _checkLine(first);
  if (first.startsWith('ERR ')) {
    throw NutProtocolError.serverError(first.substring(4));
  }
  if (!first.startsWith('BEGIN LIST VAR ')) {
    throw NutProtocolError.malformed('expected BEGIN LIST VAR header');
  }
  _requireUps(expectedUpsName, first.substring('BEGIN LIST VAR '.length));

  final variables = <NutVariable>[];
  final names = <String>{};
  var ended = false;
  for (final line in lines.skip(1)) {
    _checkLine(line);
    if (ended) {
      throw NutProtocolError.malformed('records follow the list terminator');
    }
    if (line.startsWith('END LIST VAR ')) {
      _requireUps(expectedUpsName, line.substring('END LIST VAR '.length));
      ended = true;
      continue;
    }
    if (line.startsWith('ERR ')) {
      throw NutProtocolError.serverError(line.substring(4));
    }
    if (variables.length == maxVariables) {
      throw NutProtocolError.tooManyVariables;
    }
    if (!line.startsWith('VAR ')) {
      throw NutProtocolError.malformed(
        'expected VAR record or list terminator',
      );
    }
    final remainder = line.substring(4);
    final space = remainder.indexOf(' ');
    if (space == -1) {
      throw NutProtocolError.malformed('record has too few fields');
    }
    final upsName = remainder.substring(0, space);
    final rest = remainder.substring(space + 1);
    if (upsName.isEmpty || rest.isEmpty || rest.startsWith(' ')) {
      throw NutProtocolError.malformed(
        'record fields must use one separating space',
      );
    }
    _requireUps(expectedUpsName, upsName);
    final space2 = rest.indexOf(' ');
    if (space2 == -1) {
      throw NutProtocolError.malformed('record has too few fields');
    }
    final name = rest.substring(0, space2);
    final encodedValue = rest.substring(space2 + 1);
    // Proof: `name` cannot be empty here — reaching this point
    // means `rest` holds a space past index 0 (leading-space
    // and spaceless inputs return above) — so only the value
    // halves are checked, exactly like the reference outcome.
    if (encodedValue.isEmpty || encodedValue.startsWith(' ')) {
      throw NutProtocolError.malformed(
        'record fields must use one separating space',
      );
    }
    validateVariableName(name);
    if (!names.add(name)) {
      throw NutProtocolError.duplicateVariable(name);
    }
    variables.add(NutVariable(name: name, value: _decodeQuoted(encodedValue)));
  }
  if (!ended) {
    throw NutProtocolError.malformed('missing END LIST VAR terminator');
  }
  return ListVarResponse(upsName: expectedUpsName, variables: variables);
}

/// Decode UTF-8 exactly like `str::from_utf8`, including a preserved
/// leading BOM (which Dart's decoder would otherwise strip).
String _decodeUtf8(List<int> bytes) {
  if (bytes.length >= 3 &&
      bytes[0] == 0xef &&
      bytes[1] == 0xbb &&
      bytes[2] == 0xbf) {
    return '\uFEFF${utf8.decode(bytes.sublist(3), allowMalformed: false)}';
  }
  return utf8.decode(bytes, allowMalformed: false);
}

void _validateToken(String value, String field) {
  final bytes = utf8.encode(value);
  if (value.isEmpty || bytes.length > maxNameBytes || !_isTokenBytes(bytes)) {
    throw NutProtocolError.invalidName(field);
  }
}

bool _isTokenBytes(List<int> bytes) {
  for (final byte in bytes) {
    final alnum = (byte >= 0x30 && byte <= 0x39) ||
        (byte >= 0x41 && byte <= 0x5a) ||
        (byte >= 0x61 && byte <= 0x7a);
    if (!alnum && byte != 0x2e && byte != 0x5f && byte != 0x2d) {
      return false;
    }
  }
  return true;
}

void _requireUps(String expected, String actual) {
  validateUpsName(actual);
  if (expected != actual) {
    throw NutProtocolError.upsMismatch(expected: expected, actual: actual);
  }
}

String _decodeQuoted(String value) {
  if (utf8.encode(value).length < 2 ||
      !value.startsWith('"') ||
      !value.endsWith('"')) {
    throw NutProtocolError.malformed('variable value must be quoted');
  }
  final inner = value.substring(1, value.length - 1);
  final decoded = StringBuffer();
  var decodedBytes = 0;
  var escaped = false;
  for (final rune in inner.runes) {
    final character = String.fromCharCode(rune);
    if (escaped) {
      if (character != '"' && character != r'\') {
        throw NutProtocolError.malformed('unsupported quoted-string escape');
      }
      decoded.write(character);
      decodedBytes += 1; // Both escapes decode to one ASCII byte.
      escaped = false;
    } else if (character == r'\') {
      escaped = true;
    } else if (character == '"') {
      // Proof: the reference also rejects control characters
      // here, but every line is screened for controls before
      // parsing, so this value provably contains none — only
      // the unescaped-quote arm is reachable.
      throw NutProtocolError.malformed(
        'unescaped quote or control character in value',
      );
    } else {
      decoded.write(character);
      decodedBytes += utf8.encode(character).length;
    }
    if (decodedBytes > maxValueBytes) {
      throw NutProtocolError.malformed('variable value exceeds the byte limit');
    }
  }
  if (escaped) {
    throw NutProtocolError.malformed('unterminated quoted-string escape');
  }
  return decoded.toString();
}

void _checkLine(String line) {
  if (line.isEmpty) {
    throw NutProtocolError.malformed('empty response line');
  }
  if (utf8.encode(line).length > maxLineBytes) {
    throw NutProtocolError.lineTooLong;
  }
  for (final rune in line.runes) {
    if (rune < 0x20 || (rune >= 0x7f && rune <= 0x9f)) {
      throw NutProtocolError.malformed(
        'response line contains a control character',
      );
    }
  }
}

/// Quote [s] like Rust's `{:?}` Debug format for strings.
String _q(String s) => '"${_debugEscape(s)}"';

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Short forms (`\"`, `\\`, `\n`, `\r`, `\t`, `\0`), then
/// `\u{hex}` for every other non-printable scalar: C0, DEL, C1,
/// spaces other than U+0020, line/paragraph separators, format
/// controls, private use, and noncharacters. Adapted from the
/// probe-verified lane-46 table.
///
/// Known boundary (shared with lane 46): unassigned (Cn)
/// scalars print raw here while Rust escapes them — matching
/// that needs Rust's exact Unicode tables. Differentials keep
/// display strings away from Cn scalars.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Non-printable scalars above U+009F, as inclusive ranges: Zs
/// sans space, Zl, Zp, Cf, Co, and FDD0–FDEF (noncharacters
/// U+nFFFE/F are handled by the trailing rule).
bool _isUnprintable(int r) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (r >= range.$1 && r <= range.$2) {
      return true;
    }
  }
  return (r & 0xFFFF) >= 0xFFFE;
}
