/// Pure RFC 1459 message parsing and serialization.
library;

import 'dart:convert';
import 'dart:typed_data';

import '_escape_table.dart';

// ─── Data model ─────────────────────────────────────────────────────────

/// A single parsed IRC protocol message: prefix, command, params.
///
/// The trailing param's leading `:` is already stripped.
class Message {
  /// A message with [prefix], [command], and [params] (copied).
  Message({this.prefix, required this.command, required List<String> params})
      : params = List<String>.of(params);

  /// Who sent it (`null` for client-originated messages).
  String? prefix;

  /// What kind of message (always uppercase from [parse]).
  String command;

  /// The arguments.
  final List<String> params;

  @override
  bool operator ==(Object other) =>
      other is Message &&
      other.prefix == prefix &&
      other.command == command &&
      _stringsEqual(other.params, params);

  @override
  int get hashCode => Object.hash(prefix, command, Object.hashAll(params));
}

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ─── Error type ─────────────────────────────────────────────────────────

/// Error thrown when a raw IRC line cannot be parsed.
///
/// No equality (the reference derives `Debug` only, not `PartialEq`).
class ParseError implements Exception {
  /// An error with detail [message].
  const ParseError(this.message);

  /// The detail message.
  final String message;

  @override
  String toString() => 'IRC parse error: $message';
}

/// RFC 1459 allows at most 15 parameters in a single message.
const int _maxParams = 15;

// ─── Rust-compatible helpers ────────────────────────────────────────────

/// Whether [rune] is Rust `White_Space` (what `str::trim` uses).
///
/// (Duplicated from the assembler lane to keep this crate dep-free
/// like the reference.)
bool _isRustWhitespace(int rune) {
  if (rune == 0x09 ||
      rune == 0x0A ||
      rune == 0x0B ||
      rune == 0x0C ||
      rune == 0x0D ||
      rune == 0x20 ||
      rune == 0x85 ||
      rune == 0xA0 ||
      rune == 0x1680 ||
      rune == 0x2028 ||
      rune == 0x2029 ||
      rune == 0x202F ||
      rune == 0x205F ||
      rune == 0x3000) {
    return true;
  }
  return rune >= 0x2000 && rune <= 0x200A;
}

/// Whether [s] is empty or all Rust whitespace.
bool _isBlank(String s) {
  if (s.isEmpty) return true;
  for (final rune in s.runes) {
    if (!_isRustWhitespace(rune)) return false;
  }
  return true;
}

/// Renders [s] like Rust's `{:?}` for strings (used in error texts).
String _debugStr(String s) {
  final sb = StringBuffer('"');
  for (final rune in s.runes) {
    switch (rune) {
      case 0x09:
        sb.write(r'\t');
      case 0x0A:
        sb.write(r'\n');
      case 0x0D:
        sb.write(r'\r');
      case 0x22:
        sb.write(r'\"');
      case 0x5C:
        sb.write(r'\\');
      case 0x00:
        sb.write(r'\0');
      default:
        if (isRustEscaped(rune)) {
          sb.write('\\u{${rune.toRadixString(16)}}');
        } else {
          sb.writeCharCode(rune);
        }
    }
  }
  sb.write('"');
  return sb.toString();
}

// ─── Parsing ────────────────────────────────────────────────────────────

/// Parses a single IRC message line into a [Message].
///
/// [line] must already have its trailing `\r\n` stripped. Throws
/// [ParseError] when the line is empty, whitespace-only, or has no
/// command token.
Message parse(String line) {
  // Stage 0: reject empty / whitespace-only input.
  if (_isBlank(line)) {
    throw ParseError('empty or whitespace-only line: ${_debugStr(line)}');
  }

  var rest = line;

  // Stage 1: optional prefix (a leading colon signals one).
  String? prefix;
  if (rest.startsWith(':')) {
    final spacePos = rest.indexOf(' ');
    if (spacePos < 0) {
      throw ParseError('line has prefix but no command: ${_debugStr(line)}');
    }
    prefix = rest.substring(1, spacePos);
    rest = rest.substring(spacePos + 1);
  }

  // Stage 2: command -- first space-delimited token, uppercased.
  final String commandRaw;
  final String remainder;
  final spacePos = rest.indexOf(' ');
  if (spacePos < 0) {
    commandRaw = rest;
    remainder = '';
  } else {
    commandRaw = rest.substring(0, spacePos);
    remainder = rest.substring(spacePos + 1);
  }

  final command = commandRaw.toUpperCase();
  if (command.isEmpty) {
    throw ParseError('could not extract command from line: ${_debugStr(line)}');
  }
  rest = remainder;

  // Stage 3: parameters. A token beginning with `:` absorbs the rest
  // of the line (trailing param) with the `:` stripped.
  final params = <String>[];

  while (rest.isNotEmpty) {
    if (rest.startsWith(':')) {
      // Trailing param -- absorbs the rest of the line.
      params.add(rest.substring(1));
      break;
    }

    final pos = rest.indexOf(' ');
    if (pos < 0) {
      params.add(rest);
      break;
    }
    params.add(rest.substring(0, pos));
    rest = rest.substring(pos + 1);

    if (params.length == _maxParams) {
      break;
    }
  }

  return Message(prefix: prefix, command: command, params: params);
}

// ─── Serialization ──────────────────────────────────────────────────────

/// Serializes [msg] to IRC wire format (CRLF terminated bytes).
Uint8List serialize(Message msg) {
  final parts = <String>[];

  // Prefix: if present, prepend with ":".
  final prefix = msg.prefix;
  if (prefix != null) {
    parts.add(':$prefix');
  }

  // Command.
  parts.add(msg.command);

  // Parameters: the last param gets a ":" prefix if it contains
  // spaces, is empty, or starts with ":".
  final n = msg.params.length;
  for (var i = 0; i < n; i++) {
    final param = msg.params[i];
    final isLast = i == n - 1;
    if (isLast &&
        (param.contains(' ') || param.isEmpty || param.startsWith(':'))) {
      parts.add(':$param');
    } else {
      parts.add(param);
    }
  }

  // Join with spaces and append CRLF.
  return Uint8List.fromList(utf8.encode('${parts.join(' ')}\r\n'));
}
