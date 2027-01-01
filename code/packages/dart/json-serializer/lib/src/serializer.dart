import 'package:coding_adventures_json_value/coding_adventures_json_value.dart'
    show
        JsonArray,
        JsonBool,
        JsonNull,
        JsonNumber,
        JsonObject,
        JsonString,
        JsonValue,
        jsonValueFromNative;

import 'config.dart';
import 'constants.dart';
import 'errors.dart';

final class _BoundedWriter {
  final StringBuffer _buffer = StringBuffer();
  int _bytes = 0;
  int _nodes = 0;

  void visitNode() {
    _nodes++;
    if (_nodes > maxVisitedNodes) {
      throw const JsonSerializerException.outputTooLarge();
    }
  }

  void _addBytes(int count) {
    _bytes += count;
    if (_bytes > maxOutputBytes) {
      throw const JsonSerializerException.outputTooLarge();
    }
  }

  void writeAscii(String s) {
    _addBytes(s.length);
    _buffer.write(s);
  }

  void writeChar(int codeUnit, int byteWidth) {
    _addBytes(byteWidth);
    _buffer.writeCharCode(codeUnit);
  }

  void writeIndent(SerializerConfig cfg, int depth) {
    final count = depth * cfg.indentSize;
    if (count > 0) {
      _addBytes(count);
      _buffer.write(cfg.indentChar * count);
    }
  }

  String finish() => _buffer.toString();
}

void _writeNumber(JsonNumber number, _BoundedWriter writer) {
  if (number.isInteger) {
    writer.writeAscii(number.value.toString());
    return;
  }
  final d = number.doubleValue;
  if (!d.isFinite) {
    throw const JsonSerializerException.nonFiniteNumber();
  }
  writer.writeAscii(d.toString().replaceAll('E', 'e'));
}

void _writeString(String value, _BoundedWriter writer) {
  writer.writeChar(0x22, 1);
  for (var i = 0; i < value.length; i++) {
    final cu = value.codeUnitAt(i);
    switch (cu) {
      case 0x22:
        writer.writeAscii(r'\"');
      case 0x5C:
        writer.writeAscii(r'\\');
      case 0x08:
        writer.writeAscii(r'\b');
      case 0x0C:
        writer.writeAscii(r'\f');
      case 0x0A:
        writer.writeAscii(r'\n');
      case 0x0D:
        writer.writeAscii(r'\r');
      case 0x09:
        writer.writeAscii(r'\t');
      default:
        if (cu < controlCharLimit) {
          final hi = hexDigits[(cu >> 4) & 0xF];
          final lo = hexDigits[cu & 0xF];
          writer.writeAscii('$unicodeEscapePrefix$hi$lo');
        } else if (cu <= utf8OneByteMax) {
          writer.writeChar(cu, 1);
        } else if (cu <= utf8TwoByteMax) {
          writer.writeChar(cu, utf8TwoByteWidth);
        } else if (cu >= highSurrogateMin && cu <= highSurrogateMax) {
          if (i + 1 >= value.length) {
            throw const JsonSerializerException.invalidString();
          }
          final next = value.codeUnitAt(i + 1);
          if (next < lowSurrogateMin || next > lowSurrogateMax) {
            throw const JsonSerializerException.invalidString();
          }
          i++;
          writer.writeChar(cu, utf8FourByteWidth);
          writer._buffer.writeCharCode(next);
        } else if (cu >= lowSurrogateMin && cu <= lowSurrogateMax) {
          throw const JsonSerializerException.invalidString();
        } else {
          writer.writeChar(cu, utf8ThreeByteWidth);
        }
    }
  }
  writer.writeChar(0x22, 1);
}

void _writeCompact(JsonValue value, int depth, _BoundedWriter writer) {
  if (depth > maxNestingDepth) {
    throw const JsonSerializerException.nestingTooDeep();
  }
  writer.visitNode();
  switch (value) {
    case JsonNull():
      writer.writeAscii(literalNull);
    case JsonBool(:final value):
      writer.writeAscii(value ? literalTrue : literalFalse);
    case JsonNumber():
      _writeNumber(value, writer);
    case JsonString(:final value):
      _writeString(value, writer);
    case JsonArray(:final elements):
      if (elements.isEmpty) {
        writer.writeAscii(literalEmptyArray);
        return;
      }
      writer.writeChar(0x5B, 1);
      for (var i = 0; i < elements.length; i++) {
        if (i > 0) writer.writeChar(0x2C, 1);
        _writeCompact(elements[i], depth + 1, writer);
      }
      writer.writeChar(0x5D, 1);
    case JsonObject(:final pairs):
      if (pairs.isEmpty) {
        writer.writeAscii(literalEmptyObject);
        return;
      }
      writer.writeChar(0x7B, 1);
      var first = true;
      for (final entry in pairs.entries) {
        if (!first) writer.writeChar(0x2C, 1);
        first = false;
        _writeString(entry.key, writer);
        writer.writeChar(0x3A, 1);
        _writeCompact(entry.value, depth + 1, writer);
      }
      writer.writeChar(0x7D, 1);
  }
}

void _writePretty(
  JsonValue value,
  SerializerConfig cfg,
  int depth,
  _BoundedWriter writer,
) {
  if (depth > maxNestingDepth) {
    throw const JsonSerializerException.nestingTooDeep();
  }
  switch (value) {
    case JsonArray(:final elements) when elements.isNotEmpty:
      writer.visitNode();
      writer.writeAscii('[\n');
      for (var i = 0; i < elements.length; i++) {
        if (i > 0) writer.writeAscii(',\n');
        writer.writeIndent(cfg, depth + 1);
        _writePretty(elements[i], cfg, depth + 1, writer);
      }
      writer.writeChar(0x0A, 1);
      writer.writeIndent(cfg, depth);
      writer.writeChar(0x5D, 1);
    case JsonObject(:final pairs) when pairs.isNotEmpty:
      writer.visitNode();
      writer.writeAscii('{\n');
      final keys = pairs.keys.toList(growable: false);
      if (cfg.sortKeys) {
        keys.sort();
      }
      for (var i = 0; i < keys.length; i++) {
        if (i > 0) writer.writeAscii(',\n');
        final key = keys[i];
        writer.writeIndent(cfg, depth + 1);
        _writeString(key, writer);
        writer.writeAscii(': ');
        _writePretty(pairs[key]!, cfg, depth + 1, writer);
      }
      writer.writeChar(0x0A, 1);
      writer.writeIndent(cfg, depth);
      writer.writeChar(0x7D, 1);
    default:
      _writeCompact(value, depth, writer);
  }
}

/// Serializes [value] to compact RFC 8259 JSON text.
String serialize(JsonValue value) {
  final writer = _BoundedWriter();
  try {
    _writeCompact(value, 0, writer);
  } on StackOverflowError {
    throw const JsonSerializerException.nestingTooDeep();
  }
  return writer.finish();
}

/// Serializes [value] to pretty RFC 8259 JSON text using [config].
String serializePretty(
  JsonValue value, [
  SerializerConfig config = SerializerConfig.defaults,
]) {
  final writer = _BoundedWriter();
  try {
    _writePretty(value, config, 0, writer);
  } on StackOverflowError {
    throw const JsonSerializerException.nestingTooDeep();
  }
  if (config.trailingNewline) {
    writer.writeAscii(lineFeed);
  }
  return writer.finish();
}

/// Converts a native Dart object to compact RFC 8259 JSON text.
String stringify(Object? value) => serialize(jsonValueFromNative(value));

/// Converts a native Dart object to pretty RFC 8259 JSON text.
String stringifyPretty(
  Object? value, [
  SerializerConfig config = SerializerConfig.defaults,
]) =>
    serializePretty(jsonValueFromNative(value), config);
