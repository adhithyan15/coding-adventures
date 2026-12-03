/// Strict TFV v1 parser and canonical encoder (TF01 §2, §8.1).
///
/// TFV (Typed Field Values) is a line-oriented transport format that every
/// language can parse in ~200 lines without JSON or third-party dependencies.
/// Every accepted record line is canonical: re-encoding the parsed records
/// reproduces each input record line byte-for-byte.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'types.dart';
import 'verdict.dart';

/// Required first line of every TFV v1 file.
const String tfvHeader = 'tfv 1';

/// Maximum container nesting depth (`L` and `M`); depth 1 is outermost.
const int tfvMaxDepth = 64;

/// Maximum decimal digits permitted in an `I<int>` token (sign excluded).
const int tfvMaxIntDigits = 1000;

final RegExp _recordIdPattern = RegExp(r'^[A-Za-z0-9._/-]+$');
final RegExp _fieldNamePattern = RegExp(r'^[a-z][a-z0-9_]*$');
final RegExp _countPattern = RegExp(r'^(0|[1-9][0-9]*)$');
final RegExp _lowerHexPattern = RegExp(r'^[0-9a-f]*$');

/// Exception thrown when a TFV document violates any §2 / §8.1 grammar rule.
class TfvError implements Exception {
  /// 1-based source line number where the violation was detected.
  final int line;

  /// Human-readable reason.
  final String message;

  /// Creates a TFV parse error at 1-based [line].
  const TfvError(this.line, this.message);

  @override
  String toString() => 'TfvError(line $line: $message)';
}

Never _reject(int line, String message) {
  throw TfvError(line, message);
}

bool _isCanonicalInt(String body) {
  if (body == '-0' || body.isEmpty) return false;
  final digits = body.startsWith('-') ? body.substring(1) : body;
  return digits.length <= tfvMaxIntDigits && _countPattern.hasMatch(digits);
}

int _parseCount(String body, int line) {
  if (!_countPattern.hasMatch(body)) {
    _reject(line, 'malformed count ${jsonEncode(body)}');
  }
  final parsed = int.tryParse(body);
  if (parsed == null || parsed < 0) {
    _reject(line, 'count too large');
  }
  return parsed;
}

Uint8List _decodeHex(String hex) {
  final bytes = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < hex.length; i += 2) {
    bytes[i ~/ 2] = int.parse(hex.substring(i, i + 2), radix: 16);
  }
  return bytes;
}

(TfvValue, int) _parseValue(
  List<String> tokens,
  int pos,
  int line,
  int depth,
) {
  if (pos >= tokens.length) {
    _reject(line, 'value missing');
  }
  final token = tokens[pos];
  final tag = token[0];
  final body = token.substring(1);
  final next = pos + 1;

  switch (tag) {
    case 'N':
      if (body.isNotEmpty) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (const TfvNull(), next);

    case 'T':
      if (body.isNotEmpty) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (const TfvBool(true), next);

    case 'F':
      if (body.isNotEmpty) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (const TfvBool(false), next);

    case 'I':
      if (!_isCanonicalInt(body)) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (TfvInt(BigInt.parse(body)), next);

    case 'D':
      if (body.length != 16 || !_lowerHexPattern.hasMatch(body)) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (TfvF64(BigInt.parse(body, radix: 16)), next);

    case 'X':
      if (!body.length.isEven || !_lowerHexPattern.hasMatch(body)) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      return (TfvBytes(_decodeHex(body)), next);

    case 'S':
      if (!body.length.isEven || !_lowerHexPattern.hasMatch(body)) {
        _reject(line, 'malformed token ${jsonEncode(token)}');
      }
      final bytes = _decodeHex(body);
      try {
        final text = utf8.decode(bytes, allowMalformed: false);
        return (TfvText(text), next);
      } on FormatException {
        _reject(line, 'text is not valid UTF-8');
      }

    case 'L':
      if (depth >= tfvMaxDepth) {
        _reject(line, 'lists and maps nest at most $tfvMaxDepth deep');
      }
      final count = _parseCount(body, line);
      final items = <TfvValue>[];
      var cursor = next;
      for (var i = 0; i < count; i++) {
        final (item, after) = _parseValue(tokens, cursor, line, depth + 1);
        items.add(item);
        cursor = after;
      }
      return (TfvList(items), cursor);

    case 'M':
      if (depth >= tfvMaxDepth) {
        _reject(line, 'lists and maps nest at most $tfvMaxDepth deep');
      }
      final count = _parseCount(body, line);
      final entries = <(TfvValue, TfvValue)>[];
      var cursor = next;
      for (var i = 0; i < count; i++) {
        final (key, afterKey) = _parseValue(tokens, cursor, line, depth + 1);
        final (val, afterVal) = _parseValue(tokens, afterKey, line, depth + 1);
        for (final (seenKey, _) in entries) {
          if (valuesEqual(seenKey, key)) {
            _reject(line, 'map has two deep-equal keys');
          }
        }
        entries.add((key, val));
        cursor = afterVal;
      }
      return (TfvMap(entries), cursor);

    default:
      _reject(line, 'malformed token ${jsonEncode(token)}');
  }
}

TfvRecord _parseRecord(String lineText, int lineNumber) {
  if (lineText.contains('\r')) {
    _reject(lineNumber, 'carriage return in record line');
  }
  final tokens = lineText.split(' ');
  for (final token in tokens) {
    if (token.isEmpty) {
      _reject(lineNumber, 'empty token (double, leading, or trailing space)');
    }
  }
  if (tokens.length < 2 || !_recordIdPattern.hasMatch(tokens[0])) {
    _reject(lineNumber, 'bad record id');
  }
  if (!tokens[1].startsWith('R')) {
    _reject(lineNumber, 'expected R<count>');
  }
  final count = _parseCount(tokens[1].substring(1), lineNumber);

  var cursor = 2;
  final fields = <String, TfvValue>{};
  for (var i = 0; i < count; i++) {
    if (cursor >= tokens.length) {
      _reject(lineNumber, 'record ends early');
    }
    final keyToken = tokens[cursor];
    if (!keyToken.startsWith('K') ||
        !_fieldNamePattern.hasMatch(keyToken.substring(1))) {
      _reject(lineNumber, 'expected K<field>, got ${jsonEncode(keyToken)}');
    }
    final fieldName = keyToken.substring(1);
    if (fields.containsKey(fieldName)) {
      _reject(lineNumber, 'duplicate field ${jsonEncode(fieldName)}');
    }
    final (value, nextPos) = _parseValue(tokens, cursor + 1, lineNumber, 0);
    fields[fieldName] = value;
    cursor = nextPos;
  }

  if (cursor != tokens.length) {
    _reject(lineNumber, 'trailing tokens');
  }
  return TfvRecord(tokens[0], fields);
}

/// Parses a complete TFV v1 document string into [TfvRecord]s (TF01 §2, §8.1).
///
/// Throws [TfvError] if the header is missing or malformed, if any record line
/// violates the TFV grammar, or if duplicate record IDs appear.
List<TfvRecord> parseTfvFile(String text) {
  final lines = text.split('\n');
  if (lines.isNotEmpty && lines.last.isEmpty) {
    lines.removeLast();
  }
  if (lines.isEmpty || lines[0] != tfvHeader) {
    _reject(1, "first line must be exactly 'tfv 1'");
  }

  final records = <TfvRecord>[];
  final seenIds = <String>{};

  for (var i = 1; i < lines.length; i++) {
    final lineNumber = i + 1;
    final lineText = lines[i];
    if (lineText.isEmpty || lineText.startsWith('#')) {
      continue;
    }
    final record = _parseRecord(lineText, lineNumber);
    if (!seenIds.add(record.id)) {
      _reject(lineNumber, 'duplicate record id ${jsonEncode(record.id)}');
    }
    records.add(record);
  }

  return records;
}

/// Encodes a single [TfvRecord] as a canonical TFV v1 line (no trailing `\n`).
String encodeTfvRecord(TfvRecord record) {
  final buf = StringBuffer('${record.id} R${record.fields.length}');
  for (final entry in record.fields.entries) {
    buf.write(' K${entry.key} ');
    buf.write(encodeValue(entry.value));
  }
  return buf.toString();
}

/// Encodes a list of [TfvRecord]s into a complete canonical TFV v1 document.
String encodeTfvFile(List<TfvRecord> records) {
  final buf = StringBuffer('$tfvHeader\n');
  for (final record in records) {
    buf.write(encodeTfvRecord(record));
    buf.write('\n');
  }
  return buf.toString();
}
