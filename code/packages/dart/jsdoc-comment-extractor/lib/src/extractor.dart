/// JSDoc comment extractor.
///
/// The Dart lane of the Rust `jsdoc-comment-extractor` crate.
/// Scans **raw JavaScript source** for `/** ... */` block
/// comments, strips the enclosing markers plus per-line `* `
/// continuation prefixes, and returns each comment as a
/// [BlockComment] ready to feed into the `jsdoc-lexer` /
/// `jsdoc-parser` pipeline.
///
/// v1 scope (mirroring the reference): raw-source scan only (no
/// AST), byte anchors only, and no string-literal awareness — a
/// `/** ... */` inside a string is reported as a real comment.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';

/// One JSDoc block comment extracted from a JavaScript source string.
final class BlockComment {
  const BlockComment(
      {required this.span, required this.inner, required this.anchorByte});

  /// The half-open `[start, end)` byte range of the comment
  /// **including** the surrounding `/**` and `*/` markers.
  final Span span;

  /// The cleaned interior text — markers stripped, per-line `* `
  /// continuation prefixes removed, leading/trailing whitespace
  /// trimmed. Ready to feed into `jsdoc-lexer`.
  final String inner;

  /// Byte offset of the comment's opening `/`. Same as
  /// `span.start`, surfaced as its own field.
  final int anchorByte;

  @override
  bool operator ==(Object other) =>
      other is BlockComment &&
      other.span == span &&
      other.inner == inner &&
      other.anchorByte == anchorByte;

  @override
  int get hashCode => Object.hash(span, inner, anchorByte);
}

/// Scan [source] for `/** ... */` JSDoc block comments.
///
/// Returns each found comment in source order with markers
/// stripped and continuation prefixes removed. Comments that
/// aren't valid JSDoc (single `*` block comments like
/// `/* ... */`) are ignored — JSDoc specifically requires `/**`
/// (double-asterisk opener).
List<BlockComment> extractBlockComments(String source) {
  // The reference takes `&str` (valid Unicode scalar values);
  // Dart strings may hold lone surrogates, which `utf8.encode`
  // would silently substitute (shifting every byte offset), so
  // they are rejected up front instead.
  if (_hasLoneSurrogates(source)) {
    throw ArgumentError.value(
        source, 'source', 'must not contain lone surrogates');
  }
  final bytes = utf8.encode(source);
  final out = <BlockComment>[];
  var i = 0;

  while (i + 4 <= bytes.length) {
    // Look for a `/**` opener that isn't `/***...` continuing (a
    // single triple-star is still valid JSDoc; `/****` is
    // technically also accepted by most tools, treat it the same).
    if (bytes[i] == 0x2F && bytes[i + 1] == 0x2A && bytes[i + 2] == 0x2A) {
      // Reject the `/**/` empty comment — that's a `/*` `*/` empty
      // block comment, not JSDoc. The byte after `/**` must NOT be
      // `/`.
      if (i + 3 < bytes.length && bytes[i + 3] == 0x2F) {
        // `/**/ ` — empty non-JSDoc comment. Skip just the `/*`.
        i += 2;
        continue;
      }

      // Find the closing `*/`. We need at least three more bytes
      // after the opener for there to be content + closer.
      final bodyStart = i + 3;
      var j = bodyStart;
      var closeAt = -1;
      while (j + 1 < bytes.length) {
        if (bytes[j] == 0x2A && bytes[j + 1] == 0x2F) {
          closeAt = j;
          break;
        }
        j += 1;
      }

      if (closeAt >= 0) {
        // Both cut points sit next to ASCII markers, so they are
        // UTF-8 character boundaries exactly like the reference's
        // `&str` slicing.
        final rawInner = _decodeBytes(bytes, bodyStart, closeAt);
        final inner = cleanInner(rawInner);
        final endAfterMarker = closeAt + 2; // past `*/`
        // The reference casts offsets `as u32`; masking keeps the
        // (untestable, >4 GiB) wrap identical.
        out.add(BlockComment(
          span: Span(i & 0xFFFFFFFF, endAfterMarker & 0xFFFFFFFF),
          inner: inner,
          anchorByte: i & 0xFFFFFFFF,
        ));
        i = endAfterMarker;
        continue;
      } else {
        // Unterminated /** ... — stop scanning. A real
        // pipeline would surface this as a lexer error; this
        // crate just bails.
        break;
      }
    }
    i += 1;
  }

  return out;
}

/// Clean a block comment's raw interior.
///
/// Strips per-line `* ` (or `*`) continuation prefixes left over
/// from the convention of starting each JSDoc continuation line
/// with ` * `. Also trims leading/trailing whitespace on the
/// result so the lexer doesn't see decorative padding.
///
/// Empty lines are preserved (without their prefix) so
/// multi-paragraph comments keep their paragraph breaks.
String cleanInner(String raw) {
  // Continuation prefixes only apply to lines AFTER the first one:
  // the first line is the content immediately following the
  // opening `/**` (or `/***`), where any `*` is actual body, not
  // a column-aligned line marker.
  final out = StringBuffer();
  var first = true;
  for (final line in raw.split('\n')) {
    if (first) {
      out.write(line);
      first = false;
    } else {
      out.write('\n');
      out.write(stripContinuationPrefix(line));
    }
  }
  return rustTrim(out.toString());
}

/// Strip the leading `* ` continuation marker (and any whitespace
/// before it) from a single comment line.
///
/// Examples:
///   ` * @param {string} x` → `@param {string} x`
///   `\t  *@type {number}` → `@type {number}`
///   `   *`                → `` (empty)
///   `no asterisk`         → `no asterisk` (untouched)
String stripContinuationPrefix(String line) {
  final trimmedLeading = rustTrimStart(line);
  if (trimmedLeading.startsWith('*')) {
    final rest = trimmedLeading.substring(1);
    // Eat one optional space after the asterisk to drop the `* `
    // form's space. Leave any further whitespace intact.
    return rest.startsWith(' ') ? rest.substring(1) : rest;
  } else {
    return line;
  }
}

/// Whether [rune] has Rust's `White_Space` property
/// (`char::is_whitespace`), the set `trim`/`trim_start` strip.
///
/// Spelled explicitly because Dart's own trimming differs on two
/// members: Dart strips U+FEFF (not whitespace) and keeps NEL
/// U+0085 (whitespace). Probe-verified over every scalar (see the
/// whitespace property test).
bool isRustWhitespace(int rune) => switch (rune) {
      0x09 ||
      0x0A ||
      0x0B ||
      0x0C ||
      0x0D ||
      0x20 ||
      0x85 ||
      0xA0 ||
      0x1680 ||
      0x2028 ||
      0x2029 ||
      0x202F ||
      0x205F ||
      0x3000 =>
        true,
      >= 0x2000 && <= 0x200A => true,
      _ => false,
    };

/// Rust's `str::trim_start`: drop leading `White_Space` scalars.
String rustTrimStart(String s) {
  final runes = s.runes.toList();
  var start = 0;
  while (start < runes.length && isRustWhitespace(runes[start])) {
    start++;
  }
  return String.fromCharCodes(runes, start);
}

/// Decode a byte slice that starts at a character boundary.
///
/// Dart's `utf8.decode` strips a leading BOM (U+FEFF); the
/// reference keeps it (BOM is data, not whitespace), so a
/// stripped BOM is re-attached. Probe the `EF BB BF` bytes
/// directly — never guess from the decoded text.
String _decodeBytes(List<int> bytes, int start, int end) {
  final slice = bytes.sublist(start, end);
  var text = utf8.decode(slice);
  // Count leading BOM triplets in the bytes vs leading U+FEFF in
  // the text; re-attach the difference (stacked BOMs survive).
  var byteBoms = 0;
  while (byteBoms * 3 + 2 < slice.length &&
      slice[byteBoms * 3] == 0xEF &&
      slice[byteBoms * 3 + 1] == 0xBB &&
      slice[byteBoms * 3 + 2] == 0xBF) {
    byteBoms++;
  }
  var textBoms = 0;
  while (textBoms < text.length && text.codeUnitAt(textBoms) == 0xFEFF) {
    textBoms++;
  }
  for (var i = textBoms; i < byteBoms; i++) {
    text = '\uFEFF$text';
  }
  return text;
}

bool _hasLoneSurrogates(String s) {
  final units = s.codeUnits;
  for (var i = 0; i < units.length; i++) {
    final u = units[i];
    if (u >= 0xD800 && u <= 0xDBFF) {
      if (i + 1 >= units.length) {
        return true;
      }
      final v = units[i + 1];
      if (v < 0xDC00 || v > 0xDFFF) {
        return true;
      }
      i++;
    } else if (u >= 0xDC00 && u <= 0xDFFF) {
      return true;
    }
  }
  return false;
}

/// Rust's `str::trim`: drop leading and trailing `White_Space` scalars.
String rustTrim(String s) {
  final runes = s.runes.toList();
  var start = 0;
  var end = runes.length;
  while (start < end && isRustWhitespace(runes[start])) {
    start++;
  }
  while (end > start && isRustWhitespace(runes[end - 1])) {
    end--;
  }
  return String.fromCharCodes(runes, start, end);
}
