import 'package:coding_adventures_json_value/coding_adventures_json_value.dart'
    show
        JsonArray,
        JsonBool,
        JsonNull,
        JsonNumber,
        JsonNumberKind,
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
    if (number.kind == JsonNumberKind.bigInteger &&
        number.bigIntValue.bitLength > maxBigIntBitLength) {
      throw const JsonSerializerException.outputTooLarge();
    }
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
  writer.writeChar(charDoubleQuote, 1);
  for (var i = 0; i < value.length; i++) {
    final cu = value.codeUnitAt(i);
    switch (cu) {
      case charDoubleQuote:
        writer.writeAscii(escapedQuote);
      case charBackslash:
        writer.writeAscii(escapedBackslash);
      case charBackspace:
        writer.writeAscii(escapedBackspace);
      case charFormFeed:
        writer.writeAscii(escapedFormFeed);
      case charLineFeed:
        writer.writeAscii(escapedNewline);
      case charCarriageReturn:
        writer.writeAscii(escapedCarriageReturn);
      case charTab:
        writer.writeAscii(escapedTab);
      default:
        if (cu < controlCharLimit) {
          final hi = hexDigits[(cu >> hexNibbleShift) & hexNibbleMask];
          final lo = hexDigits[cu & hexNibbleMask];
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
  writer.writeChar(charDoubleQuote, 1);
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
      writer.writeChar(charLeftBracket, 1);
      for (var i = 0; i < elements.length; i++) {
        if (i > 0) writer.writeChar(charComma, 1);
        _writeCompact(elements[i], depth + 1, writer);
      }
      writer.writeChar(charRightBracket, 1);
    case JsonObject(:final pairs):
      if (pairs.isEmpty) {
        writer.writeAscii(literalEmptyObject);
        return;
      }
      writer.writeChar(charLeftBrace, 1);
      var first = true;
      for (final entry in pairs.entries) {
        if (!first) writer.writeChar(charComma, 1);
        first = false;
        _writeString(entry.key, writer);
        writer.writeChar(charColon, 1);
        _writeCompact(entry.value, depth + 1, writer);
      }
      writer.writeChar(charRightBrace, 1);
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
      writer.writeAscii(prettyArrayOpen);
      for (var i = 0; i < elements.length; i++) {
        if (i > 0) writer.writeAscii(prettyCommaNewline);
        writer.writeIndent(cfg, depth + 1);
        _writePretty(elements[i], cfg, depth + 1, writer);
      }
      writer.writeChar(charLineFeed, 1);
      writer.writeIndent(cfg, depth);
      writer.writeChar(charRightBracket, 1);
    case JsonObject(:final pairs) when pairs.isNotEmpty:
      writer.visitNode();
      writer.writeAscii(prettyObjectOpen);
      final keys = pairs.keys.toList(growable: false);
      if (cfg.sortKeys) {
        keys.sort();
      }
      for (var i = 0; i < keys.length; i++) {
        if (i > 0) writer.writeAscii(prettyCommaNewline);
        final key = keys[i];
        writer.writeIndent(cfg, depth + 1);
        _writeString(key, writer);
        writer.writeAscii(prettyColonSpace);
        _writePretty(pairs[key]!, cfg, depth + 1, writer);
      }
      writer.writeChar(charLineFeed, 1);
      writer.writeIndent(cfg, depth);
      writer.writeChar(charRightBrace, 1);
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
