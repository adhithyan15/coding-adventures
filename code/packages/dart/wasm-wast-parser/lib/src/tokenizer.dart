/// Tokenizer — turns `.wast`/`.wat` source text into a flat token stream.
///
/// WAT's lexical grammar is small: parenthesized S-expressions, whitespace,
/// two comment forms, and two token shapes (bare atoms, and quoted strings).
/// Everything downstream (module forms, folded instructions, script
/// directives) is built on top of this flat stream — the tokenizer itself
/// knows nothing about WASM semantics.
///
/// ```text
/// (module
///   (func $add (param i32 i32) (result i32)
///     local.get 0
///     local.get 1
///     i32.add))
///
/// tokens: LParen "module" LParen "func" "$add" LParen "param" "i32" "i32"
///         RParen LParen "result" "i32" RParen "local.get" "0" "local.get"
///         "1" "i32.add" RParen RParen
/// ```
///
/// ## The two comment forms
///
/// - `;; ...` runs to end of line.
/// - `(; ... ;)` is a **nestable** block comment — `(; a (; b ;) c ;)` is one
///   comment, not `(; a (; b ;)` followed by stray text `c ;)`. A tokenizer
///   that doesn't track nesting depth breaks on the first real-world file
///   that comments out a block containing another comment.
///
/// ## Why strings are their own token kind, not atoms
///
/// A string literal can contain any byte via escapes (including bytes that
/// aren't valid UTF-8 — used by `assert_malformed` cases to embed
/// intentionally-broken module bytes), and can contain the delimiter
/// characters (spaces, parens, `;`) that would otherwise end an atom. So a
/// [WastToken.str] carries fully escape-decoded raw bytes, distinct from
/// [WastToken.atom], which is always valid UTF-8 by construction (WAT's own
/// `idchar` grammar excludes bytes above 0x7E and excludes `"`, `(`, `)`,
/// `;`, and whitespace).
library;

import 'dart:convert';
import 'dart:typed_data';

import 'errors.dart';

sealed class WastToken {
  const WastToken();
}

final class LParen extends WastToken {
  const LParen();

  @override
  bool operator ==(Object other) => other is LParen;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'LParen';
}

final class RParen extends WastToken {
  const RParen();

  @override
  bool operator ==(Object other) => other is RParen;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'RParen';
}

/// A bare, unquoted token — a keyword (`module`, `func`, `i32.add`), a
/// numeric literal (`42`, `-0x1.8p3`, `nan:0x1`), or an identifier
/// (`$foo`). Always valid UTF-8; WAT's own grammar restricts atom
/// characters to a fixed ASCII set.
final class Atom extends WastToken {
  const Atom(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is Atom && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'Atom($value)';
}

/// A quoted string literal, fully escape-decoded to raw bytes. May
/// contain arbitrary bytes (including invalid UTF-8, for
/// `assert_malformed` cases) or valid UTF-8 text (import/export names,
/// `(module quote "...")` bodies).
final class Str extends WastToken {
  const Str(this.bytes);

  final Uint8List bytes;

  @override
  bool operator ==(Object other) =>
      other is Str && _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hashAll(bytes);

  @override
  String toString() => 'Str($bytes)';
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

final class SpannedToken {
  const SpannedToken(this.token, this.pos);

  final WastToken token;

  /// Byte offset into the source where this token starts — carried
  /// through to error messages, not used for anything semantic.
  final int pos;

  @override
  bool operator ==(Object other) =>
      other is SpannedToken && other.token == token && other.pos == pos;

  @override
  int get hashCode => Object.hash(token, pos);

  @override
  String toString() => 'SpannedToken($token @ $pos)';
}

/// An `idchar` per the WAT grammar: the characters a bare atom may contain.
/// Letters, digits, and this fixed punctuation set — notably excludes `"`,
/// `(`, `)`, `;`, and whitespace, which is what lets the tokenizer find atom
/// boundaries without a symbol table.
bool isIdChar(int byte) {
  if ((byte >= 0x30 && byte <= 0x39) ||
      (byte >= 0x41 && byte <= 0x5A) ||
      (byte >= 0x61 && byte <= 0x7A)) {
    return true;
  }
  switch (byte) {
    case 0x21: // !
    case 0x23: // #
    case 0x24: // $
    case 0x25: // %
    case 0x26: // &
    case 0x27: // '
    case 0x2A: // *
    case 0x2B: // +
    case 0x2D: // -
    case 0x2E: // .
    case 0x2F: // /
    case 0x3A: // :
    case 0x3C: // <
    case 0x3D: // =
    case 0x3E: // >
    case 0x3F: // ?
    case 0x40: // @
    case 0x5C: // \
    case 0x5E: // ^
    case 0x5F: // _
    case 0x60: // `
    case 0x7C: // |
    case 0x7E: // ~
      return true;
    default:
      return false;
  }
}

List<SpannedToken> tokenize(String src) {
  // A lone surrogate has no UTF-8 bytes (`utf8.encode` would silently
  // substitute U+FFFD); fail closed at its byte offset instead. The
  // reference takes a `&str`, so this input is unrepresentable there —
  // no behavior to mirror.
  for (var i = 0; i < src.length; i++) {
    final unit = src.codeUnitAt(i);
    if (unit & 0xf800 != 0xd800) continue;
    if (unit <= 0xdbff &&
        i + 1 < src.length &&
        src.codeUnitAt(i + 1) & 0xfc00 == 0xdc00) {
      i++; // well-formed surrogate pair
      continue;
    }
    throw InvalidUtf8(utf8.encode(src.substring(0, i)).length);
  }
  final List<int> bytes = utf8.encode(src);
  var i = 0;
  final out = <SpannedToken>[];

  int? byteAt(int index) => index < bytes.length ? bytes[index] : null;

  while (i < bytes.length) {
    final c = bytes[i];

    // Whitespace (space, tab, newline, CR).
    if (c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0D) {
      i += 1;
      continue;
    }

    // Line comment: `;;` to end of line. A line ends at LF, at CR, or at
    // CRLF (the CR is the terminator; the following LF is then consumed
    // as ordinary whitespace on the next iteration).
    if (c == 0x3B /* ; */ && byteAt(i + 1) == 0x3B) {
      i = _skipLineComment(bytes, i);
      continue;
    }

    // Nestable block comment: `(; ... ;)`.
    if (c == 0x28 /* ( */ && byteAt(i + 1) == 0x3B) {
      i = _skipBlockComment(bytes, i);
      continue;
    }

    // Annotation: `(@id ...)`. No real WAT keyword ever starts a list
    // with an atom beginning `@`, so this is unambiguous -- and it
    // needs its OWN scan, not the ordinary atom tokenizer below,
    // because an annotation's BODY (everything after its id) allows
    // characters the ordinary `idchar`-based atom scanner rejects
    // outright (`,`, `[`, `]`, `{`, `}`, ...) -- see
    // `_scanAnnotationBody`'s own doc comment. Tokenized as ordinary
    // `LParen`, an id `Atom` (and, for a `(@"id" ...)` form, a `Str`
    // right after it), then `RParen` -- everything in between is
    // scanned and discarded here, emitting no tokens for it at all.
    if (c == 0x28 /* ( */ && byteAt(i + 1) == 0x40 /* @ */) {
      final parenPos = i;
      out.add(SpannedToken(const LParen(), parenPos));
      i += 1; // now at '@'
      final atomStart = i;
      var atomEnd = i;
      while (atomEnd < bytes.length && isIdChar(bytes[atomEnd])) {
        atomEnd += 1;
      }
      // `atomEnd > atomStart` always holds: '@' itself is an
      // idchar (see `isIdChar`), so the run is at least `"@"`.
      final atomText =
          String.fromCharCodes(bytes.sublist(atomStart, atomEnd));
      out.add(SpannedToken(Atom(atomText), atomStart));
      i = atomEnd;
      // A bare `@` immediately (no whitespace) followed by a quoted
      // string: that string IS the id (`(@"a" ...)`), per the real
      // annotation grammar -- consumed as an ordinary `Str` token
      // before the permissive body scan takes over.
      if (atomText == '@' && byteAt(i) == 0x22 /* " */) {
        final strStart = i;
        final scanned = _scanString(bytes, i);
        out.add(SpannedToken(Str(scanned.$1), strStart));
        i = scanned.$2;
      }
      i = _scanAnnotationBody(bytes, i);
      out.add(SpannedToken(const RParen(), i));
      i += 1;
      continue;
    }

    if (c == 0x28 /* ( */) {
      out.add(SpannedToken(const LParen(), i));
      i += 1;
      continue;
    }
    if (c == 0x29 /* ) */) {
      out.add(SpannedToken(const RParen(), i));
      i += 1;
      continue;
    }

    if (c == 0x22 /* " */) {
      final start = i;
      final scanned = _scanString(bytes, i);
      out.add(SpannedToken(Str(scanned.$1), start));
      i = scanned.$2;
      continue;
    }

    // Bare atom: a maximal run of idchars.
    final start = i;
    var end = i;
    while (end < bytes.length && isIdChar(bytes[end])) {
      end += 1;
    }
    if (end == start) {
      throw UnexpectedByte(i, bytes[i]);
    }
    final atom = String.fromCharCodes(bytes.sublist(start, end));
    out.add(SpannedToken(Atom(atom), start));
    i = end;
  }

  return out;
}

/// Skip a `;;`-to-end-of-line comment starting at `bytes[i] == ';'` (with
/// `bytes[i + 1] == ';'` already confirmed by the caller). Returns the
/// index of the line terminator (LF or CR), not consumed -- the caller's
/// own whitespace handling picks it up on the next iteration.
int _skipLineComment(List<int> bytes, int i) {
  var j = i + 2; // past `;;`
  while (j < bytes.length && bytes[j] != 0x0A && bytes[j] != 0x0D) {
    j += 1;
  }
  return j;
}

/// Skip a nestable `(; ... ;)` block comment starting at
/// `bytes[start] == '('` (with `bytes[start + 1] == ';'` already
/// confirmed by the caller). Returns the index just past the closing
/// `;)`.
int _skipBlockComment(List<int> bytes, int start) {
  var i = start + 2; // past `(;`
  var depth = 1;
  while (depth > 0) {
    if (i + 1 >= bytes.length) {
      throw UnterminatedBlockComment(start);
    }
    if (bytes[i] == 0x28 /* ( */ && bytes[i + 1] == 0x3B /* ; */) {
      depth += 1;
      i += 2;
    } else if (bytes[i] == 0x3B /* ; */ && bytes[i + 1] == 0x29 /* ) */) {
      depth -= 1;
      i += 2;
    } else {
      i += 1;
    }
  }
  return i;
}

bool _isHexDigit(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x46) ||
    (byte >= 0x61 && byte <= 0x66);

int _hexValue(int byte) {
  if (byte >= 0x30 && byte <= 0x39) return byte - 0x30;
  if (byte >= 0x41 && byte <= 0x46) return byte - 0x41 + 10;
  return byte - 0x61 + 10;
}

/// Scan a `"..."` string literal starting at `bytes[start] == '"'`,
/// decoding escapes as it goes. Returns the decoded bytes and the index
/// just past the closing quote.
///
/// Escapes: `\n \t \\ \' \"`, `\u{XXXX}` (a Unicode scalar,
/// UTF-8-encoded), and raw `\XX` (two hex digits — an arbitrary byte,
/// used by `assert_malformed` fixtures to embed invalid UTF-8 or
/// invalid module bytes directly).
(Uint8List, int) _scanString(List<int> bytes, int start) {
  var i = start + 1; // skip opening quote
  final out = <int>[];
  while (true) {
    if (i >= bytes.length) {
      throw UnterminatedString(start);
    }
    final b = bytes[i];
    if (b == 0x22 /* " */) {
      i += 1;
      return (Uint8List.fromList(out), i);
    }
    if (b == 0x5C /* \ */) {
      i += 1;
      if (i >= bytes.length) {
        throw UnterminatedString(start);
      }
      final e = bytes[i];
      if (e == 0x6E /* n */) {
        out.add(0x0A);
        i += 1;
      } else if (e == 0x74 /* t */) {
        out.add(0x09);
        i += 1;
      } else if (e == 0x5C /* \ */) {
        out.add(0x5C);
        i += 1;
      } else if (e == 0x27 /* ' */) {
        out.add(0x27);
        i += 1;
      } else if (e == 0x22 /* " */) {
        out.add(0x22);
        i += 1;
      } else if (e == 0x75 /* u */ &&
          i + 1 < bytes.length &&
          bytes[i + 1] == 0x7B /* { */) {
        final hexStart = i + 2;
        var j = hexStart;
        while (j < bytes.length && bytes[j] != 0x7D /* } */) {
          j += 1;
        }
        if (j >= bytes.length) {
          throw InvalidEscape(i - 1);
        }
        final code = _parseUnicodeHex(bytes, hexStart, j, i - 1);
        out.addAll(utf8.encode(String.fromCharCode(code)));
        i = j + 1;
      } else if (_isHexDigit(e)) {
        // Raw \XX hex-byte escape — exactly two hex digits.
        if (i + 1 >= bytes.length || !_isHexDigit(bytes[i + 1])) {
          throw InvalidEscape(i - 1);
        }
        out.add(_hexValue(e) * 16 + _hexValue(bytes[i + 1]));
        i += 2;
      } else {
        throw InvalidEscape(i - 1);
      }
      continue;
    }
    // A raw (unescaped) control character or DEL is malformed.
    // Every other raw byte, including any multi-byte UTF-8
    // sequence's lead/continuation bytes (0x80+), is unrestricted.
    if (b < 0x20 || b == 0x7F) {
      throw IllegalStringCharacter(i, b);
    }
    out.add(b);
    i += 1;
  }
}

/// Parse the hex digits of a `\u{...}` escape, mirroring
/// `u32::from_str_radix` + `char::from_u32` exactly: empty fails, a
/// leading `-` fails (a leading `+` is tolerated), overflow past
/// u32 fails, and surrogates / values past U+10FFFF fail.
int _parseUnicodeHex(List<int> bytes, int start, int end, int errPos) {
  if (end <= start) throw InvalidEscape(errPos);
  var digits = String.fromCharCodes(bytes.sublist(start, end));
  if (digits.startsWith('-')) throw InvalidEscape(errPos);
  if (digits.startsWith('+')) digits = digits.substring(1);
  if (digits.isEmpty) throw InvalidEscape(errPos);
  for (final unit in digits.codeUnits) {
    if (!_isHexDigit(unit)) throw InvalidEscape(errPos);
  }
  final code = int.parse(digits, radix: 16);
  if (code > 0xFFFFFFFF) throw InvalidEscape(errPos);
  if (code > 0x10FFFF) throw InvalidEscape(errPos);
  if (code >= 0xD800 && code <= 0xDFFF) throw InvalidEscape(errPos);
  return code;
}

/// Permissively scans an annotation's **body** — everything between its
/// id and its own matching close paren — without trying to form ordinary
/// `idchar` atoms from it.
///
/// This scan only tracks the three things that still matter
/// structurally: paren balance (the FIRST unmatched `)` is this
/// annotation's own close paren), comments (skipped whole, so a paren
/// inside one never affects depth tracking), and strings (scanned and
/// validated normally). Every other raw byte is allowed EXCEPT: a
/// control character other than tab/LF/CR, DEL (`0x7F`), or any byte
/// `>= 0x80`.
///
/// Returns the index of the matching close paren (NOT consumed — the
/// caller pushes the `RParen` token for it).
int _scanAnnotationBody(List<int> bytes, int i) {
  var depth = 0;
  while (true) {
    if (i >= bytes.length) throw const UnexpectedEof();
    final b = bytes[i];
    if (b == 0x3B /* ; */ &&
        i + 1 < bytes.length &&
        bytes[i + 1] == 0x3B) {
      i = _skipLineComment(bytes, i);
      continue;
    }
    if (b == 0x28 /* ( */ &&
        i + 1 < bytes.length &&
        bytes[i + 1] == 0x3B) {
      i = _skipBlockComment(bytes, i);
      continue;
    }
    if (b == 0x22 /* " */) {
      final scanned = _scanString(bytes, i);
      i = scanned.$2;
      continue;
    }
    if (b == 0x28 /* ( */) {
      depth += 1;
      i += 1;
      continue;
    }
    if (b == 0x29 /* ) */) {
      if (depth == 0) return i;
      depth -= 1;
      i += 1;
      continue;
    }
    if ((b < 0x20 && b != 0x09 && b != 0x0A && b != 0x0D) ||
        b == 0x7F ||
        b >= 0x80) {
      throw UnexpectedByte(i, b);
    }
    i += 1;
  }
}
