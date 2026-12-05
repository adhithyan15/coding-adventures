/// Cursor-based scanner over source text plus the GFM character
/// classification helpers. The cursor is a UTF-8 byte index, exactly like
/// the reference (callers save/restore `pos` for lookahead).
library;

import 'dart:convert';

import 'lowercase.dart';
import 'unicode_tables.dart';

/// Cursor-based scanner. `pos` counts UTF-8 bytes; all character reads
/// decode at the cursor.
final class Scanner {
  Scanner(String source)
      : source = source,
        _bytes = utf8.encode(source),
        pos = 0;

  Scanner.at(String source, int start)
      : source = source,
        _bytes = utf8.encode(source),
        pos = start;

  final String source;
  final List<int> _bytes;
  int pos;

  /// True when all input is consumed.
  bool done() => pos >= _bytes.length;

  /// Bytes remaining.
  int remaining() => _bytes.length - pos;

  /// Length in bytes of the UTF-8 sequence starting at [at]. Throws a
  /// [StateError] (mirroring the reference slicing panic) off a boundary.
  int _charLenAt(int at) {
    // PROOF (unreachable): every caller bounds-checks first.
    if (at >= _bytes.length) return 0; // coverage:ignore-line
    final b = _bytes[at];
    if (b < 0x80) return 1;
    if (b >= 0xC2 && b < 0xE0) return 2;
    if (b >= 0xE0 && b < 0xF0) return 3;
    if (b >= 0xF0 && b < 0xF5) return 4;
    throw StateError('scanner position is not a character boundary');
  }

  int _decodeAt(int at) =>
      utf8.decode(_bytes.sublist(at, at + _charLenAt(at))).runes.single;

  /// The character [offset] chars ahead as a string, or `''` past the end.
  String peek(int offset) {
    var at = pos;
    for (var i = 0; i < offset; i++) {
      if (at >= _bytes.length) return '';
      at += _charLenAt(at);
    }
    if (at >= _bytes.length) return '';
    final len = _charLenAt(at);
    return utf8.decode(_bytes.sublist(at, at + len));
  }

  /// The character [offset] chars ahead as a rune, or 0 past the end.
  int peekChar(int offset) {
    final s = peek(offset);
    return s.isEmpty ? 0 : s.runes.single;
  }

  /// Up to [n] bytes ahead without advancing.
  String peekSlice(int n) {
    final end = pos + n < _bytes.length ? pos + n : _bytes.length;
    return utf8.decode(_bytes.sublist(pos, end));
  }

  /// Advances one character, returning its rune (0 at end of input).
  int advance() {
    if (pos >= _bytes.length) return 0;
    final rune = _decodeAt(pos);
    pos += _charLenAt(pos);
    return rune;
  }

  /// Advances [n] bytes, clamped to the input length.
  void skip(int n) {
    pos = pos + n < _bytes.length ? pos + n : _bytes.length;
  }

  /// Advances past [s] when the bytes match exactly, else holds position.
  bool matchStr(String s) {
    if (pos > 0 && pos < _bytes.length) {
      _charLenAt(pos); // throws off-boundary, like the reference slice
    }
    final want = utf8.encode(s);
    if (pos + want.length > _bytes.length) return false;
    for (var i = 0; i < want.length; i++) {
      if (_bytes[pos + i] != want[i]) return false;
    }
    pos += want.length;
    return true;
  }

  /// Consumes while [pred] holds, returning the consumed text.
  String consumeWhile(bool Function(int rune) pred) {
    final start = pos;
    while (pos < _bytes.length) {
      if (!pred(_decodeAt(pos))) break;
      pos += _charLenAt(pos);
    }
    return utf8.decode(_bytes.sublist(start, pos));
  }

  /// Consumes to (not including) the next newline.
  String consumeLine() {
    final start = pos;
    while (pos < _bytes.length && _bytes[pos] != 0x0A) {
      pos += 1;
    }
    return utf8.decode(_bytes.sublist(start, pos));
  }

  /// The rest of the input without advancing.
  String rest() => utf8.decode(_bytes.sublist(pos));

  /// Source from [start] to the cursor.
  String sliceFrom(int start) => utf8.decode(_bytes.sublist(start, pos));

  /// Source bytes [start] to [end], decoded.
  String slice(int start, int end) => utf8.decode(_bytes.sublist(start, end));

  /// Skips ASCII spaces/tabs, returning bytes skipped.
  int skipSpaces() {
    final start = pos;
    while (pos < _bytes.length) {
      final b = _bytes[pos];
      if (b == 0x20 || b == 0x09) {
        pos += 1;
      } else {
        break;
      }
    }
    return pos - start;
  }

  /// Counts leading spaces/tabs as a virtual column (no advance).
  int countIndent() {
    var indent = 0;
    var i = pos;
    while (i < _bytes.length) {
      final b = _bytes[i];
      if (b == 0x20) {
        indent += 1;
        i += 1;
      } else if (b == 0x09) {
        indent += 4 - (indent % 4);
        i += 1;
      } else {
        break;
      }
    }
    return indent;
  }

  /// Advances past exactly [n] virtual spaces of indentation. The tab width
  /// keys off the byte cursor, exactly like the reference.
  void skipIndent(int n) {
    var remaining = n;
    while (remaining > 0 && pos < _bytes.length) {
      final b = _bytes[pos];
      if (b == 0x20) {
        pos += 1;
        remaining -= 1;
      } else if (b == 0x09) {
        final tabWidth = 4 - (pos % 4);
        if (tabWidth <= remaining) {
          pos += 1;
          remaining -= tabWidth;
        } else {
          break;
        }
      } else {
        break;
      }
    }
  }

  /// The byte at `pos + offset`, or 0 past the end.
  int byteAt(int offset) =>
      pos + offset < _bytes.length ? _bytes[pos + offset] : 0;

  /// Whether the cursor sits on byte [b].
  bool startsWithByte(int b) => pos < _bytes.length && _bytes[pos] == b;
}

/// ASCII punctuation per GFM.
bool isAsciiPunctuation(int rune) =>
    (rune >= 0x21 && rune <= 0x2F) ||
    (rune >= 0x3A && rune <= 0x40) ||
    (rune >= 0x5B && rune <= 0x60) ||
    (rune >= 0x7B && rune <= 0x7E);

/// GFM delimiter-flanking punctuation: ASCII punctuation or General
/// Categories Pc/Pd/Pe/Pf/Pi/Po/Ps/Sm/Sc/Sk/So (cmark behavior).
bool isUnicodePunctuation(int rune) {
  if (rune == 0) return false;
  if (isAsciiPunctuation(rune)) return true;
  return isPunctuationSymbol(rune);
}

/// ASCII whitespace: space, tab, LF, CR, FF.
bool isAsciiWhitespace(int rune) =>
    rune == 0x20 ||
    rune == 0x09 ||
    rune == 0x0A ||
    rune == 0x0D ||
    rune == 0x0C;

/// Unicode whitespace: the ASCII set plus the exact hardcoded extras.
bool isUnicodeWhitespace(int rune) {
  if (rune == 0) return false;
  if (isAsciiWhitespace(rune)) return true;
  return rune == 0x00A0 ||
      rune == 0x1680 ||
      (rune >= 0x2000 && rune <= 0x200A) ||
      rune == 0x202F ||
      rune == 0x205F ||
      rune == 0x3000 ||
      rune == 0xFEFF;
}

/// ASCII digit.
bool isDigit(int rune) => rune >= 0x30 && rune <= 0x39;

/// The Unicode White_Space property (Rust `char::is_whitespace`), probed:
/// 0009-000D, 0020, 0085, 00A0, 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000.
bool _isWhiteSpace(int rune) =>
    (rune >= 0x09 && rune <= 0x0D) ||
    rune == 0x20 ||
    rune == 0x85 ||
    rune == 0xA0 ||
    rune == 0x1680 ||
    (rune >= 0x2000 && rune <= 0x200A) ||
    rune == 0x2028 ||
    rune == 0x2029 ||
    rune == 0x202F ||
    rune == 0x205F ||
    rune == 0x3000;

/// Normalizes a link label: trims White_Space, collapses inner runs to one
/// space, Rust-lowercases, then folds ß to ss.
String normalizeLinkLabel(String label) {
  final runes = label.runes.toList();
  var start = 0;
  var end = runes.length;
  while (start < end && _isWhiteSpace(runes[start])) {
    start += 1;
  }
  while (end > start && _isWhiteSpace(runes[end - 1])) {
    end -= 1;
  }
  final words = <String>[];
  final current = StringBuffer();
  for (var i = start; i < end; i++) {
    if (_isWhiteSpace(runes[i])) {
      if (current.isNotEmpty) {
        words.add(current.toString());
        current.clear();
      }
    } else {
      current.writeCharCode(runes[i]);
    }
  }
  if (current.isNotEmpty) words.add(current.toString());
  return toLowerRust(words.join(' ')).replaceAll('ß', 'ss');
}

/// Percent-encodes URL characters outside the allowed set (uppercase hex of
/// each UTF-8 byte); everything else passes through verbatim.
String normalizeUrl(String url) {
  bool allowed(int rune) =>
      (rune >= 0x61 && rune <= 0x7A) ||
      (rune >= 0x41 && rune <= 0x5A) ||
      (rune >= 0x30 && rune <= 0x39) ||
      rune == 0x2D ||
      rune == 0x5F ||
      rune == 0x2E ||
      rune == 0x7E ||
      rune == 0x3A ||
      rune == 0x2F ||
      rune == 0x3F ||
      rune == 0x23 ||
      rune == 0x40 ||
      rune == 0x21 ||
      rune == 0x24 ||
      rune == 0x26 ||
      rune == 0x27 ||
      rune == 0x28 ||
      rune == 0x29 ||
      rune == 0x2A ||
      rune == 0x2B ||
      rune == 0x2C ||
      rune == 0x3B ||
      rune == 0x3D ||
      rune == 0x25;
  final out = StringBuffer();
  for (final rune in url.runes) {
    if (allowed(rune)) {
      out.writeCharCode(rune);
    } else {
      for (final byte in utf8.encode(String.fromCharCode(rune))) {
        out.write('%${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}');
      }
    }
  }
  return out.toString();
}
