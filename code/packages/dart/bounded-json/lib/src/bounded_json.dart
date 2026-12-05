/// Bounded RFC 8259 parsing and serialization for hostile inputs.
library;

import 'dart:convert';
import 'dart:typed_data';

/// Default maximum number of nested arrays and objects.
const int defaultMaxDepth = 128;

// ─── Value model ────────────────────────────────────────────────────────

/// One JSON number after exact lexical validation.
sealed class JsonNumber {
  const JsonNumber();
}

/// Integer representable as an `int` (64-bit, like `i64`).
final class IntegerNumber extends JsonNumber {
  const IntegerNumber(this.value);

  /// The value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is IntegerNumber && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Finite number requiring an exponent or fractional representation.
final class FloatNumber extends JsonNumber {
  const FloatNumber(this.value);

  /// The value.
  final double value;

  @override
  bool operator ==(Object other) =>
      other is FloatNumber && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// One parsed JSON value.
sealed class JsonValue {
  const JsonValue();
}

/// Source-ordered object members; duplicate names retained.
final class ObjectValue extends JsonValue {
  ObjectValue(List<(String, JsonValue)> members)
      : members = List<(String, JsonValue)>.of(members);

  /// The members in source order.
  final List<(String, JsonValue)> members;

  @override
  bool operator ==(Object other) =>
      other is ObjectValue && _membersEqual(other.members, members);

  @override
  int get hashCode =>
      Object.hashAll([for (final m in members) Object.hash(m.$1, m.$2)]);
}

/// Ordered array members.
final class ArrayValue extends JsonValue {
  ArrayValue(List<JsonValue> values) : values = List<JsonValue>.of(values);

  /// The members in order.
  final List<JsonValue> values;

  @override
  bool operator ==(Object other) =>
      other is ArrayValue && _valuesEqual(other.values, values);

  @override
  int get hashCode => Object.hashAll(values);
}

/// Decoded Unicode string.
final class StringValue extends JsonValue {
  const StringValue(this.value);

  /// The value.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is StringValue && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Exact integer or finite floating-point number.
final class NumberValue extends JsonValue {
  const NumberValue(this.number);

  /// The number.
  final JsonNumber number;

  @override
  bool operator ==(Object other) =>
      other is NumberValue && other.number == number;

  @override
  int get hashCode => number.hashCode;
}

/// Boolean value.
final class BoolValue extends JsonValue {
  const BoolValue(this.value);

  /// The value.
  final bool value;

  @override
  bool operator ==(Object other) => other is BoolValue && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Null value.
final class NullValue extends JsonValue {
  const NullValue();

  @override
  bool operator ==(Object other) => other is NullValue;

  @override
  int get hashCode => 0x1A2B;
}

bool _membersEqual(List<(String, JsonValue)> a, List<(String, JsonValue)> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i].$1 != b[i].$1 || a[i].$2 != b[i].$2) return false;
  }
  return true;
}

bool _valuesEqual(List<JsonValue> a, List<JsonValue> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ─── Serialization ──────────────────────────────────────────────────────

/// Closed serialization failure class.
enum JsonSerializeErrorKind {
  /// An array or object exceeded the caller's nesting bound.
  depthLimit('DepthLimit'),

  /// A floating-point value was NaN or infinite and has no JSON form.
  nonFiniteNumber('NonFiniteNumber');

  const JsonSerializeErrorKind(this.label);

  /// The reference `{:?}` spelling.
  final String label;
}

/// Input-free JSON serialization error.
final class JsonSerializeError implements Exception {
  const JsonSerializeError(this._kind);

  final JsonSerializeErrorKind _kind;

  /// The closed failure class.
  JsonSerializeErrorKind get kind => _kind;

  @override
  bool operator ==(Object other) =>
      other is JsonSerializeError && other._kind == _kind;

  @override
  int get hashCode => _kind.hashCode;

  @override
  String toString() => 'json serialization ${_kind.label}';
}

/// Serialize one JSON value with [defaultMaxDepth].
String serialize(JsonValue value) =>
    serializeWithDepthLimit(value, defaultMaxDepth);

/// Serialize one JSON value while rejecting arrays/objects deeper
/// than [maxDepth].
///
/// `maxDepth == 0` permits scalar roots and rejects every container.
/// Object order and duplicate member names are preserved exactly.
/// Throws [JsonSerializeError] on depth or non-finite numbers.
String serializeWithDepthLimit(JsonValue value, int maxDepth) {
  final output = StringBuffer();
  _writeValue(value, 0, maxDepth, output);
  return output.toString();
}

void _writeValue(
    JsonValue value, int depth, int maxDepth, StringBuffer output) {
  switch (value) {
    case ObjectValue(:final members):
      _enterSerializedContainer(depth, maxDepth);
      output.write('{');
      for (var index = 0; index < members.length; index++) {
        if (index != 0) {
          output.write(',');
        }
        _writeString(members[index].$1, output);
        output.write(':');
        _writeValue(members[index].$2, depth + 1, maxDepth, output);
      }
      output.write('}');
    case ArrayValue(:final values):
      _enterSerializedContainer(depth, maxDepth);
      output.write('[');
      for (var index = 0; index < values.length; index++) {
        if (index != 0) {
          output.write(',');
        }
        _writeValue(values[index], depth + 1, maxDepth, output);
      }
      output.write(']');
    case StringValue(:final value):
      _writeString(value, output);
    case NumberValue(:final number):
      switch (number) {
        case IntegerNumber(:final value):
          output.write('$value');
        case FloatNumber(:final value):
          if (!value.isFinite) {
            throw const JsonSerializeError(
                JsonSerializeErrorKind.nonFiniteNumber);
          }
          var rendered = _rustFloatDisplay(value);
          var hasMark = false;
          for (final unit in rendered.codeUnits) {
            if (unit == 0x2E || unit == 0x65 || unit == 0x45) {
              hasMark = true;
              break;
            }
          }
          if (!hasMark) {
            rendered += '.0';
          }
          output.write(rendered);
      }
    case BoolValue(:final value):
      output.write(value ? 'true' : 'false');
    case NullValue():
      output.write('null');
  }
}

void _enterSerializedContainer(int depth, int maxDepth) {
  if (depth >= maxDepth) {
    throw const JsonSerializeError(JsonSerializeErrorKind.depthLimit);
  }
}

void _writeString(String value, StringBuffer output) {
  const hex = '0123456789abcdef';
  output.write('"');
  for (final rune in value.runes) {
    switch (rune) {
      case 0x22:
        output.write('\\"');
      case 0x5C:
        output.write('\\\\');
      case 0x08:
        output.write(r'\b');
      case 0x0C:
        output.write(r'\f');
      case 0x0A:
        output.write(r'\n');
      case 0x0D:
        output.write(r'\r');
      case 0x09:
        output.write(r'\t');
      default:
        if (rune <= 0x1F) {
          output.write('\\u00');
          output.write(hex[(rune >> 4) & 0xF]);
          output.write(hex[rune & 0xF]);
        } else {
          output.writeCharCode(rune);
        }
    }
  }
  output.write('"');
}

/// Renders [x] like Rust's `{}` for `f64`: shortest round-trip digits
/// in plain (never scientific) notation.
///
/// (Duplicated from the virtual-machine lane to keep this crate
/// dep-free like the reference.)
String _rustFloatDisplay(double x) {
  if (x.isNaN) return 'NaN';
  if (x.isInfinite) return x.isNegative ? '-inf' : 'inf';
  var s = x.toString();
  var sign = '';
  if (s.startsWith('-')) {
    sign = '-';
    s = s.substring(1);
  }
  var mantissa = s;
  var exp = 0;
  final eIndex = s.indexOf('e');
  if (eIndex >= 0) {
    mantissa = s.substring(0, eIndex);
    exp = int.parse(s.substring(eIndex + 1));
  }
  final dot = mantissa.indexOf('.');
  final String digits;
  final int fracLen;
  if (dot >= 0) {
    digits = mantissa.substring(0, dot) + mantissa.substring(dot + 1);
    fracLen = mantissa.length - dot - 1;
  } else {
    digits = mantissa;
    fracLen = 0;
  }
  if (digits.codeUnits.every((c) => c == 0x30)) return '${sign}0';
  final shift = exp - fracLen;
  if (shift >= 0) return '$sign$digits${'0' * shift}';
  final point = digits.length + shift;
  if (point > 0) {
    var frac = digits.substring(point);
    while (frac.endsWith('0')) {
      frac = frac.substring(0, frac.length - 1);
    }
    if (frac.isEmpty) return '$sign${digits.substring(0, point)}';
    return '$sign${digits.substring(0, point)}.$frac';
  }
  return '${sign}0.${'0' * -point}$digits';
}

// ─── Parse errors ───────────────────────────────────────────────────────

/// Closed parse failure class.
enum JsonErrorKind {
  /// Input ended before the current value was complete.
  unexpectedEnd('UnexpectedEnd'),

  /// The next byte was not valid in the current grammar position.
  unexpectedToken('UnexpectedToken'),

  /// A string contained an invalid escape, control byte, or surrogate.
  invalidString('InvalidString'),

  /// A number violated RFC 8259 grammar or exceeded representation.
  invalidNumber('InvalidNumber'),

  /// Array/object nesting exceeded the caller's bound.
  depthLimit('DepthLimit'),

  /// Non-whitespace input remained after the first value.
  trailingData('TrailingData');

  const JsonErrorKind(this.label);

  /// The reference `{:?}` spelling.
  final String label;
}

/// Input-free parse error with a byte offset and closed class.
final class JsonError implements Exception {
  const JsonError(this._kind, this._offset);

  final JsonErrorKind _kind;
  final int _offset;

  /// The closed failure class.
  JsonErrorKind get kind => _kind;

  /// The byte offset at which parsing stopped.
  int get offset => _offset;

  @override
  bool operator ==(Object other) =>
      other is JsonError && other._kind == _kind && other._offset == _offset;

  @override
  int get hashCode => Object.hash(_kind, _offset);

  @override
  String toString() => 'json parse ${_kind.label} at byte $_offset';
}

// ─── Parsing ────────────────────────────────────────────────────────────

/// Parse one JSON value with [defaultMaxDepth].
///
/// Throws [JsonError] (never copying source text) on any failure.
JsonValue parse(String input) => parseWithDepthLimit(input, defaultMaxDepth);

/// Parse one JSON value while rejecting arrays/objects deeper than
/// [maxDepth].
///
/// `maxDepth == 0` permits scalar roots and rejects every container.
JsonValue parseWithDepthLimit(String input, int maxDepth) {
  final parser = _Parser(input, maxDepth);
  parser.skipWhitespace();
  final value = parser.parseValue(0);
  parser.skipWhitespace();
  if (parser.position != parser.bytes.length) {
    throw parser.error(JsonErrorKind.trailingData);
  }
  return value;
}

class _Parser {
  _Parser(String input, this.maxDepth)
      : bytes = Uint8List.fromList(utf8.encode(input)),
        position = 0;

  final Uint8List bytes;
  int position;
  final int maxDepth;

  JsonValue parseValue(int depth) {
    skipWhitespace();
    final byte = peek();
    if (byte == 0x7B) {
      return parseObject(depth);
    }
    if (byte == 0x5B) {
      return parseArray(depth);
    }
    if (byte == 0x22) {
      return StringValue(parseString());
    }
    if (byte == 0x74) {
      consumeLiteral([0x74, 0x72, 0x75, 0x65]); // true
      return const BoolValue(true);
    }
    if (byte == 0x66) {
      consumeLiteral([0x66, 0x61, 0x6C, 0x73, 0x65]); // false
      return const BoolValue(false);
    }
    if (byte == 0x6E) {
      consumeLiteral([0x6E, 0x75, 0x6C, 0x6C]); // null
      return const NullValue();
    }
    if (byte == 0x2D || (byte != null && byte >= 0x30 && byte <= 0x39)) {
      return NumberValue(parseNumber());
    }
    if (byte == null) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    throw error(JsonErrorKind.unexpectedToken);
  }

  JsonValue parseObject(int depth) {
    enterContainer(depth);
    position += 1;
    skipWhitespace();
    final members = <(String, JsonValue)>[];
    if (consumeIf(0x7D)) {
      return ObjectValue(members);
    }
    while (true) {
      if (peek() != 0x22) {
        throw error(endOr(JsonErrorKind.unexpectedToken));
      }
      final name = parseString();
      skipWhitespace();
      expect(0x3A);
      position += 1;
      final value = parseValue(depth + 1);
      members.add((name, value));
      skipWhitespace();
      if (consumeIf(0x7D)) {
        break;
      }
      expect(0x2C);
      position += 1;
      skipWhitespace();
    }
    return ObjectValue(members);
  }

  JsonValue parseArray(int depth) {
    enterContainer(depth);
    position += 1;
    skipWhitespace();
    final values = <JsonValue>[];
    if (consumeIf(0x5D)) {
      return ArrayValue(values);
    }
    while (true) {
      values.add(parseValue(depth + 1));
      skipWhitespace();
      if (consumeIf(0x5D)) {
        break;
      }
      expect(0x2C);
      position += 1;
      skipWhitespace();
    }
    return ArrayValue(values);
  }

  void enterContainer(int depth) {
    if (depth >= maxDepth) {
      throw error(JsonErrorKind.depthLimit);
    }
  }

  String parseString() {
    expect(0x22);
    position += 1;
    final output = StringBuffer();
    var segmentStart = position;
    while (true) {
      final byte = peek();
      if (byte == null) {
        throw error(JsonErrorKind.unexpectedEnd);
      }
      if (byte == 0x22) {
        output.write(utf8.decode(bytes.sublist(segmentStart, position)));
        position += 1;
        return output.toString();
      }
      if (byte == 0x5C) {
        output.write(utf8.decode(bytes.sublist(segmentStart, position)));
        position += 1;
        parseEscape(output);
        segmentStart = position;
      } else if (byte <= 0x1F) {
        throw error(JsonErrorKind.invalidString);
      } else {
        position += 1;
      }
    }
  }

  void parseEscape(StringBuffer output) {
    final byte = peek();
    if (byte == null) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    position += 1;
    switch (byte) {
      case 0x22:
        output.write('"');
      case 0x5C:
        output.write('\\');
      case 0x2F:
        output.write('/');
      case 0x62:
        output.writeCharCode(0x08);
      case 0x66:
        output.writeCharCode(0x0C);
      case 0x6E:
        output.write('\n');
      case 0x72:
        output.write('\r');
      case 0x74:
        output.write('\t');
      case 0x75:
        final high = parseHexQuad();
        final int codePoint;
        if (high >= 0xD800 && high <= 0xDBFF) {
          if (position + 1 >= bytes.length ||
              bytes[position] != 0x5C ||
              bytes[position + 1] != 0x75) {
            throw error(JsonErrorKind.invalidString);
          }
          position += 2;
          final low = parseHexQuad();
          if (low < 0xDC00 || low > 0xDFFF) {
            throw error(JsonErrorKind.invalidString);
          }
          codePoint = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
        } else if (high >= 0xDC00 && high <= 0xDFFF) {
          throw error(JsonErrorKind.invalidString);
        } else {
          codePoint = high;
        }
        // Reachable code points exclude surrogates (rejected above)
        // and exceed nothing (max 0x10FFFF), so this never throws.
        output.writeCharCode(codePoint);
      default:
        throw error(JsonErrorKind.invalidString);
    }
  }

  int parseHexQuad() {
    // checked_add(4): only fails past maxInt64 (unreachable input
    // sizes); a wrapped sum reads as out-of-range below, except the
    // wrap itself must report InvalidString like the reference.
    final end = position + 4;
    // Unreachable: needs a position within 4 of maxInt64 (the input
    // would be ~2^63 bytes); the reference's checked_add guard is
    // dead for the same reason.
    // coverage:ignore-start
    if (end < position) {
      throw error(JsonErrorKind.invalidString);
    }
    // coverage:ignore-end
    if (end > bytes.length) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    var value = 0;
    for (var i = position; i < end; i++) {
      final digit = _hexValue(bytes[i]);
      if (digit == null) {
        throw error(JsonErrorKind.invalidString);
      }
      final next = value * 16 + digit;
      // checked_mul: 4 hex digits always fit; kept explicit.
      value = next;
    }
    position = end;
    return value;
  }

  JsonNumber parseNumber() {
    final start = position;
    if (consumeIf(0x2D) && peek() == null) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    final first = peek();
    if (first == 0x30) {
      position += 1;
      final second = peek();
      if (second != null && second >= 0x30 && second <= 0x39) {
        throw error(JsonErrorKind.invalidNumber);
      }
    } else if (first != null && first >= 0x31 && first <= 0x39) {
      consumeDigits();
    } else if (first == null) {
      // Unreachable: parse_value only routes here on '-' or a digit,
      // and a trailing '-' is rejected above -- the reference arm is
      // dead for the same reason.
      // coverage:ignore-start
      throw error(JsonErrorKind.unexpectedEnd);
      // coverage:ignore-end
    } else {
      throw error(JsonErrorKind.invalidNumber);
    }
    var fractional = false;
    if (consumeIf(0x2E)) {
      fractional = true;
      final next = peek();
      if (next == null || next < 0x30 || next > 0x39) {
        throw error(endOr(JsonErrorKind.invalidNumber));
      }
      consumeDigits();
    }
    final exp = peek();
    if (exp == 0x65 || exp == 0x45) {
      fractional = true;
      position += 1;
      final sign = peek();
      if (sign == 0x2B || sign == 0x2D) {
        position += 1;
      }
      final next = peek();
      if (next == null || next < 0x30 || next > 0x39) {
        throw error(endOr(JsonErrorKind.invalidNumber));
      }
      consumeDigits();
    }
    // The slice holds only validated number bytes, so these parses
    // agree with Rust exactly (overflow/null both mean InvalidNumber).
    final source = utf8.decode(bytes.sublist(start, position));
    if (fractional) {
      final value = double.tryParse(source);
      if (value == null || !value.isFinite) {
        throw error(JsonErrorKind.invalidNumber);
      }
      return FloatNumber(value);
    }
    final value = int.tryParse(source);
    if (value == null) {
      throw error(JsonErrorKind.invalidNumber);
    }
    return IntegerNumber(value);
  }

  void consumeDigits() {
    while (true) {
      final byte = peek();
      if (byte == null || byte < 0x30 || byte > 0x39) {
        return;
      }
      position += 1;
    }
  }

  void consumeLiteral(List<int> literal) {
    final end = position + literal.length;
    // Unreachable: needs a position within 5 of maxInt64; the
    // reference's checked_add guard is dead for the same reason.
    // coverage:ignore-start
    if (end < position) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    // coverage:ignore-end
    if (end > bytes.length) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    for (var i = 0; i < literal.length; i++) {
      if (bytes[position + i] != literal[i]) {
        throw error(JsonErrorKind.unexpectedToken);
      }
    }
    position = end;
  }

  void skipWhitespace() {
    while (true) {
      final byte = peek();
      if (byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0D) {
        position += 1;
      } else {
        return;
      }
    }
  }

  void expect(int expected) {
    final found = peek();
    if (found == null) {
      throw error(JsonErrorKind.unexpectedEnd);
    }
    if (found != expected) {
      throw error(JsonErrorKind.unexpectedToken);
    }
  }

  bool consumeIf(int expected) {
    if (peek() == expected) {
      position += 1;
      return true;
    }
    return false;
  }

  int? peek() => position < bytes.length ? bytes[position] : null;

  JsonErrorKind endOr(JsonErrorKind other) =>
      position == bytes.length ? JsonErrorKind.unexpectedEnd : other;

  JsonError error(JsonErrorKind kind) => JsonError(kind, position);
}

int? _hexValue(int byte) {
  if (byte >= 0x30 && byte <= 0x39) return byte - 0x30;
  if (byte >= 0x61 && byte <= 0x66) return byte - 0x61 + 10;
  if (byte >= 0x41 && byte <= 0x46) return byte - 0x41 + 10;
  return null;
}
