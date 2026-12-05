/// Block-level parser: phase 1 of GFM parsing. Splits input into lines,
/// builds the structural skeleton with raw inline strings, and collects
/// link reference definitions.
library;

import 'dart:convert';

import 'alnum.dart';
import 'entities.dart';
import 'scanner.dart';

/// A resolved link reference definition.
final class LinkReference {
  const LinkReference({required this.destination, required this.title});

  final String destination;
  final String? title;

  @override
  bool operator ==(Object other) =>
      other is LinkReference &&
      other.destination == destination &&
      other.title == title;

  @override
  int get hashCode => Object.hash(destination, title);
}

/// Normalized link labels to reference data.
typedef LinkRefMap = Map<String, LinkReference>;

/// A parsed block node from phase 1. Headings and paragraphs carry raw
/// inline strings for phase 2; all other types are fully resolved.
sealed class FinalBlock {
  const FinalBlock();
}

final class HeadingBlock extends FinalBlock {
  const HeadingBlock({required this.level, required this.rawContent});

  final int level;
  final String rawContent;
}

final class ParagraphBlock extends FinalBlock {
  const ParagraphBlock({required this.rawContent});

  final String rawContent;
}

final class CodeBlock extends FinalBlock {
  const CodeBlock({required this.language, required this.value});

  final String? language;
  final String value;
}

final class BlockquoteBlock extends FinalBlock {
  const BlockquoteBlock({required this.children});

  final List<FinalBlock> children;
}

final class ListBlock extends FinalBlock {
  const ListBlock(
      {required this.ordered,
      required this.start,
      required this.tight,
      required this.items});

  final bool ordered;
  final int? start;
  final bool tight;
  final List<FinalBlock> items;
}

final class ListItemBlock extends FinalBlock {
  const ListItemBlock({required this.children});

  final List<FinalBlock> children;
}

final class HtmlBlock extends FinalBlock {
  const HtmlBlock({required this.value});

  final String value;
}

final class ThematicBreakBlock extends FinalBlock {
  const ThematicBreakBlock();
}

/// Internal arena node kinds.
sealed class _NodeKind {
  const _NodeKind();
}

final class _Document extends _NodeKind {
  const _Document();
}

final class _Blockquote extends _NodeKind {
  const _Blockquote();
}

final class _List extends _NodeKind {
  _List(
      {required this.ordered,
      required this.marker,
      required this.start,
      required this.tight,
      required this.hadBlankLine});

  final bool ordered;
  final int marker;
  final int start;
  bool tight;
  bool hadBlankLine;
}

final class _ListItem extends _NodeKind {
  _ListItem({required this.contentIndent, required this.hadBlankLine});

  final int contentIndent;
  bool hadBlankLine;
}

final class _Paragraph extends _NodeKind {
  _Paragraph({required List<String> lines}) : lines = List<String>.of(lines);

  final List<String> lines;
}

final class _FencedCode extends _NodeKind {
  _FencedCode(
      {required this.fenceChar,
      required this.fenceLen,
      required this.baseIndent,
      required this.infoString,
      required List<String> lines})
      : lines = List<String>.of(lines);

  final int fenceChar;
  final int fenceLen;
  final int baseIndent;
  final String infoString;
  final List<String> lines;
}

final class _IndentedCode extends _NodeKind {
  _IndentedCode({required List<String> lines}) : lines = List<String>.of(lines);

  final List<String> lines;
}

final class _HtmlBlock extends _NodeKind {
  _HtmlBlock({required this.htmlType, required List<String> lines})
      : lines = List<String>.of(lines);

  final int htmlType;
  final List<String> lines;
}

final class _Heading extends _NodeKind {
  _Heading({required this.level, required this.content});

  final int level;
  final String content;
}

final class _ThematicBreak extends _NodeKind {
  const _ThematicBreak();
}

final class _Node {
  _Node({required this.kind, required this.parent}) : children = <int>[];

  _NodeKind kind;
  final List<int> children;
  final int? parent;
}

final class _Arena {
  final List<_Node> nodes = [];

  int alloc(_NodeKind kind, int? parent) {
    final id = nodes.length;
    nodes.add(_Node(kind: kind, parent: parent));
    return id;
  }

  _Node get(int id) => nodes[id];

  void addChild(int parent, int child) {
    nodes[parent].children.add(child);
  }

  int? lastChild(int parent) =>
      nodes[parent].children.isEmpty ? null : nodes[parent].children.last;

  int? removeLastChild(int parent) => nodes[parent].children.isEmpty
      ? null
      : nodes[parent].children.removeLast();
}

enum _ParserMode { normal, fenced, html }

enum _KindTag { document, blockquote, list, listItem, other }

enum _LeafTag { paragraph, fencedCode, indentedCode, htmlBlock, other }

/// Rust `char::is_whitespace` (White_Space): 0009-000D, 0020, 0085, 00A0,
/// 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000. Probed.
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

String _trim(String s) => _trimEnd(_trimStart(s));

String _trimStart(String s) {
  var i = 0;
  final runes = s.runes.toList();
  while (i < runes.length && _isWhiteSpace(runes[i])) {
    i += 1;
  }
  return String.fromCharCodes(runes.sublist(i));
}

String _trimEnd(String s) {
  final runes = s.runes.toList();
  var end = runes.length;
  while (end > 0 && _isWhiteSpace(runes[end - 1])) {
    end -= 1;
  }
  return String.fromCharCodes(runes.sublist(0, end));
}

String _trimAsciiStart(String s) {
  var i = 0;
  while (i < s.length && (s.codeUnitAt(i) == 0x20 || s.codeUnitAt(i) == 0x09)) {
    i += 1;
  }
  return s.substring(i);
}

String _toAsciiLowerCase(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    out.writeCharCode(rune >= 0x41 && rune <= 0x5A ? rune + 0x20 : rune);
  }
  return out.toString();
}

const Set<String> _htmlBlock6Tags = {
  'address',
  'article',
  'aside',
  'base',
  'basefont',
  'blockquote',
  'body',
  'caption',
  'center',
  'col',
  'colgroup',
  'dd',
  'details',
  'dialog',
  'dir',
  'div',
  'dl',
  'dt',
  'fieldset',
  'figcaption',
  'figure',
  'footer',
  'form',
  'frame',
  'frameset',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'head',
  'header',
  'hr',
  'html',
  'iframe',
  'legend',
  'li',
  'link',
  'main',
  'menu',
  'menuitem',
  'meta',
  'nav',
  'noframes',
  'ol',
  'optgroup',
  'option',
  'p',
  'param',
  'search',
  'section',
  'summary',
  'table',
  'tbody',
  'td',
  'tfoot',
  'th',
  'thead',
  'title',
  'tr',
  'track',
  'ul',
};

int? _detectHtmlBlockType(String line) {
  final s = _trimStart(line);
  if (s.startsWith('<')) {
    final rest = s.substring(1);
    final tagEnd = _takeWhile(rest, isAlphanumeric);
    final tag = _toAsciiLowerCase(rest.substring(0, tagEnd));
    if (tag == 'script' ||
        tag == 'pre' ||
        tag == 'textarea' ||
        tag == 'style') {
      final after = rest.substring(tagEnd);
      if (after.isEmpty ||
          _isAsciiWhitespace(after.codeUnitAt(0)) ||
          after.codeUnitAt(0) == 0x3E) {
        return 1;
      }
    }
  }
  if (s.startsWith('<!--')) return 2;
  if (s.startsWith('<?')) return 3;
  if (s.startsWith('<!') &&
      s.length > 2 &&
      _isAsciiUppercase(s.codeUnitAt(2))) {
    return 4;
  }
  if (s.startsWith('<![CDATA[')) return 5;
  final tagName = _htmlTagName(s);
  if (tagName != null && _htmlBlock6Tags.contains(_toAsciiLowerCase(tagName))) {
    return 6;
  }
  if (_isType7Html(s)) return 7;
  return null;
}

bool _isAsciiWhitespace(int rune) =>
    rune == 0x20 ||
    rune == 0x09 ||
    rune == 0x0A ||
    rune == 0x0D ||
    rune == 0x0C;

bool _isAsciiUppercase(int rune) => rune >= 0x41 && rune <= 0x5A;

bool _isAsciiAlphabetic(int rune) =>
    (rune >= 0x41 && rune <= 0x5A) || (rune >= 0x61 && rune <= 0x7A);

bool _isAsciiAlphanumeric(int rune) =>
    _isAsciiAlphabetic(rune) || (rune >= 0x30 && rune <= 0x39);

String? _htmlTagName(String s) {
  if (!s.startsWith('<')) return null;
  final inner = s.startsWith('</') ? s.substring(2) : s.substring(1);
  final end = _takeWhile(inner, (rune) => isAlphanumeric(rune) || rune == 0x2D);
  if (end == 0) return null;
  final tag = inner.substring(0, end);
  final rest = inner.substring(end);
  if (rest.isEmpty ||
      _isAsciiWhitespace(rest.codeUnitAt(0)) ||
      rest.codeUnitAt(0) == 0x3E ||
      rest.codeUnitAt(0) == 0x2F) {
    return tag;
  }
  return null;
}

bool _isType7Html(String s) {
  final t = _trimEnd(s);
  if (t.startsWith('</')) {
    final inner = t.substring(2);
    if (inner.isEmpty || !_isAsciiAlphabetic(inner.codeUnitAt(0))) {
      return false;
    }
    var nameEnd = 0;
    while (nameEnd < inner.length &&
        (_isAsciiAlphanumeric(inner.codeUnitAt(nameEnd)) ||
            inner.codeUnitAt(nameEnd) == 0x2D)) {
      nameEnd += 1;
    }
    return _trimStart(inner.substring(nameEnd)) == '>';
  }
  if (!t.startsWith('<')) return false;
  final inner = t.substring(1);
  if (inner.isEmpty || !_isAsciiAlphabetic(inner.codeUnitAt(0))) {
    return false;
  }
  var nameEnd = 0;
  while (nameEnd < inner.length &&
      (_isAsciiAlphanumeric(inner.codeUnitAt(nameEnd)) ||
          inner.codeUnitAt(nameEnd) == 0x2D)) {
    nameEnd += 1;
  }
  var rest = _parseType7Attrs(inner.substring(nameEnd));
  rest = _trimStart(rest);
  return rest == '>' || rest == '/>';
}

String _parseType7Attrs(String s) {
  var pos = s;
  while (true) {
    final trimmed = _trimAsciiStart(pos);
    if (trimmed.length == pos.length) break;
    // PROOF (unreachable): input is trimEnd'ed, so a space-only remainder
    // cannot occur here.
    if (trimmed.isEmpty) break; // coverage:ignore-line
    final first = trimmed.codeUnitAt(0);
    if (!_isAsciiAlphabetic(first) && first != 0x5F && first != 0x3A) break;
    var nameEnd = 0;
    while (nameEnd < trimmed.length) {
      final c = trimmed.codeUnitAt(nameEnd);
      if (!(_isAsciiAlphanumeric(c) ||
          c == 0x5F ||
          c == 0x3A ||
          c == 0x2E ||
          c == 0x2D)) {
        break;
      }
      nameEnd += 1;
    }
    // PROOF (unreachable): the first char passed the name predicate.
    if (nameEnd == 0) break; // coverage:ignore-line
    final afterName = trimmed.substring(nameEnd);
    final afterEq = _trimStart(afterName);
    if (afterEq.startsWith('=')) {
      var value = _trimStart(afterEq.substring(1));
      if (value.startsWith('"')) {
        final close = _findEither(value.substring(1), 0x22, 0x0A);
        if (close < 0 || value.codeUnitAt(1 + close) != 0x22) break;
        pos = value.substring(1 + close + 1);
        continue;
      } else if (value.startsWith("'")) {
        final close = _findEither(value.substring(1), 0x27, 0x0A);
        if (close < 0 || value.codeUnitAt(1 + close) != 0x27) break;
        pos = value.substring(1 + close + 1);
        continue;
      } else {
        var unqEnd = 0;
        while (unqEnd < value.length) {
          final c = value.codeUnitAt(unqEnd);
          if (c == 0x20 ||
              c == 0x09 ||
              c == 0x22 ||
              c == 0x27 ||
              c == 0x3D ||
              c == 0x3C ||
              c == 0x3E ||
              c == 0x60) {
            break;
          }
          unqEnd += 1;
        }
        if (unqEnd == 0) break;
        pos = value.substring(unqEnd);
        continue;
      }
    } else {
      pos = afterName;
    }
  }
  return pos;
}

/// Index of the first [a] or [b] unit in [s], or -1.
int _findEither(String s, int a, int b) {
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c == a || c == b) return i;
  }
  return -1;
}

/// Unit length of the longest rune prefix of [s] satisfying [pred].
int _takeWhile(String s, bool Function(int rune) pred) {
  var end = 0;
  for (final rune in s.runes) {
    if (!pred(rune)) break;
    end += rune > 0xFFFF ? 2 : 1;
  }
  return end;
}

bool _htmlBlockEnds(String line, int htmlType) {
  switch (htmlType) {
    case 1:
      final l = _toAsciiLowerCase(line);
      return l.contains('</script>') ||
          l.contains('</pre>') ||
          l.contains('</textarea>') ||
          l.contains('</style>');
    case 2:
      return line.contains('-->') || line.contains('--!>');
    case 3:
      return line.contains('?>');
    case 4:
      return line.contains('>');
    case 5:
      return line.contains(']]>');
    case 6:
    case 7:
      return _trim(line).isEmpty;
    // PROOF (unreachable): html blocks are only created with types 1-7.
    // coverage:ignore-start
    default:
      return false;
    // coverage:ignore-end
  }
}

bool _isBlank(String line) {
  for (var i = 0; i < line.length; i++) {
    final b = line.codeUnitAt(i);
    if (b != 0x20 && b != 0x09 && b != 0x0D) return false;
  }
  return true;
}

int _indentOf(String line, int baseCol) {
  var col = baseCol;
  for (final rune in line.runes) {
    if (rune == 0x20) {
      col += 1;
    } else if (rune == 0x09) {
      col += 4 - (col % 4);
    } else {
      break;
    }
  }
  return col - baseCol;
}

/// Strips [n] columns of indentation, returning the rest and the new column.
/// A partially-consumed tab leaves virtual spaces behind.
(String, int) _stripIndent(String line, int n, int baseCol) {
  if (n == 0) return (line, baseCol);
  var remaining = n;
  var col = baseCol;
  var i = 0;
  while (remaining > 0 && i < line.length) {
    final b = line.codeUnitAt(i);
    if (b == 0x20) {
      i += 1;
      remaining -= 1;
      col += 1;
    } else if (b == 0x09) {
      final w = 4 - (col % 4);
      if (w <= remaining) {
        i += 1;
        remaining -= w;
        col += w;
      } else {
        final leftover = w - remaining;
        return ('${' ' * leftover}${line.substring(i + 1)}', col + remaining);
      }
    } else {
      break;
    }
  }
  return (line.substring(i), col);
}

int _virtualColAfter(String line, int charCount, int startCol) {
  var col = startCol;
  var i = 0;
  for (final rune in line.runes) {
    if (i >= charCount) break;
    col += rune == 0x09 ? 4 - (col % 4) : 1;
    i += 1;
  }
  return col;
}

(int, String)? _parseAtxHeading(String line) {
  var spaces = 0;
  while (spaces < line.length && line.codeUnitAt(spaces) == 0x20) {
    spaces += 1;
  }
  if (spaces > 3) return null;
  final rest = line.substring(spaces);
  var hashes = 0;
  while (hashes < rest.length && rest.codeUnitAt(hashes) == 0x23) {
    hashes += 1;
  }
  if (hashes == 0 || hashes > 6) return null;
  final after = rest.substring(hashes);
  if (after.isEmpty) return (hashes, '');
  final fc = after.runes.first;
  if (fc != 0x20 && fc != 0x09) return null;
  var content = _trimEnd(after);
  final contentTrim = _trimEnd(content);
  var trailingHashes = 0;
  for (var i = contentTrim.length - 1;
      i >= 0 && contentTrim.codeUnitAt(i) == 0x23;
      i--) {
    trailingHashes += 1;
  }
  if (trailingHashes > 0) {
    final beforeHashes =
        contentTrim.substring(0, contentTrim.length - trailingHashes);
    if (beforeHashes.isEmpty ||
        beforeHashes.endsWith(' ') ||
        beforeHashes.endsWith('\t')) {
      content = _trimEnd(beforeHashes);
    }
  }
  return (hashes, _trim(content));
}

/// Whether [s] starts with a fence character.
bool _startsWithFence(String s) => s.startsWith('`') || s.startsWith('~');

/// Whether [s] opens a blockquote marker reachable by the ASCII strip:
/// up to three spaces, then '>'.
bool _startsBlockquote(String s) {
  var i = 0;
  while (i < 3 && i < s.length && s.codeUnitAt(i) == 0x20) {
    i += 1;
  }
  return i < s.length && s.codeUnitAt(i) == 0x3E;
}

bool _isThematicBreak(String line) {
  var spaces = 0;
  while (spaces < line.length && line.codeUnitAt(spaces) == 0x20) {
    spaces += 1;
  }
  if (spaces > 3) return false;
  final rest = line.substring(spaces);
  // PROOF (unreachable): all-space lines are blank-gated at every call site.
  if (rest.isEmpty) return false; // coverage:ignore-line
  final marker = rest.runes.first;
  if (marker != 0x2A && marker != 0x2D && marker != 0x5F) return false;
  var count = 0;
  for (final ch in rest.runes) {
    if (ch == marker) {
      count += 1;
    } else if (ch != 0x20 && ch != 0x09) {
      return false;
    }
  }
  return count >= 3;
}

int? _isSetextUnderline(String line) {
  var spaces = 0;
  while (spaces < line.length && line.codeUnitAt(spaces) == 0x20) {
    spaces += 1;
  }
  // PROOF (unreachable): spaces>3 implies indent>=4, gated at every call site.
  if (spaces > 3) return null; // coverage:ignore-line
  final rest = _trimEnd(line.substring(spaces));
  if (rest.isEmpty) return null;
  if (rest.runes.every((c) => c == 0x3D)) return 1;
  if (rest.runes.every((c) => c == 0x2D)) return 2;
  return null;
}

/// A parsed list marker.
final class ListMarker {
  const ListMarker(
      {required this.ordered,
      required this.start,
      required this.marker,
      required this.markerLen,
      required this.spaceAfter,
      required this.indent});

  final bool ordered;
  final int start;
  final int marker;
  final int markerLen;
  final int spaceAfter;
  final int indent;
}

ListMarker? parseListMarker(String line) {
  var indent = 0;
  while (indent < line.length && line.codeUnitAt(indent) == 0x20) {
    indent += 1;
  }
  if (indent > 3) return null;
  final rest = line.substring(indent);
  if (rest.isEmpty) return null;
  final first = rest.runes.first;
  if (first == 0x2D || first == 0x2A || first == 0x2B) {
    final after = rest.substring(1);
    if (after.isEmpty) {
      return ListMarker(
          ordered: false,
          start: 1,
          marker: first,
          markerLen: indent + 1,
          spaceAfter: 0,
          indent: indent);
    }
    final nc = after.runes.first;
    if (nc == 0x20 || nc == 0x09) {
      var spaceAfter = 0;
      var spaceBytes = 0;
      if (nc == 0x09) {
        spaceAfter = 1;
        spaceBytes = 1;
      } else {
        while (
            spaceAfter < after.length && after.codeUnitAt(spaceAfter) == 0x20) {
          spaceAfter += 1;
        }
        spaceBytes = spaceAfter;
      }
      return ListMarker(
          ordered: false,
          start: 1,
          marker: first,
          markerLen: indent + 1 + spaceBytes,
          spaceAfter: spaceAfter,
          indent: indent);
    }
    return null;
  }
  var digLen = 0;
  while (digLen < rest.length) {
    final c = rest.codeUnitAt(digLen);
    if (c < 0x30 || c > 0x39) break;
    digLen += 1;
  }
  if (digLen == 0 || digLen > 9) return null;
  final afterDigs = rest.substring(digLen);
  if (afterDigs.isEmpty) return null;
  final delim = afterDigs.runes.first;
  if (delim != 0x2E && delim != 0x29) return null;
  final num = int.parse(rest.substring(0, digLen));
  final afterDelim = afterDigs.substring(1);
  if (afterDelim.isEmpty) {
    return ListMarker(
        ordered: true,
        start: num,
        marker: delim,
        markerLen: indent + digLen + 1,
        spaceAfter: 0,
        indent: indent);
  }
  final nc = afterDelim.runes.first;
  if (nc == 0x20 || nc == 0x09) {
    var spaceAfter = 0;
    var spaceBytes = 0;
    if (nc == 0x09) {
      spaceAfter = 1;
      spaceBytes = 1;
    } else {
      while (spaceAfter < afterDelim.length &&
          afterDelim.codeUnitAt(spaceAfter) == 0x20) {
        spaceAfter += 1;
      }
      spaceBytes = spaceAfter;
    }
    return ListMarker(
        ordered: true,
        start: num,
        marker: delim,
        markerLen: indent + digLen + 1 + spaceBytes,
        spaceAfter: spaceAfter,
        indent: indent);
  }
  return null;
}

final class _ParsedLinkDef {
  const _ParsedLinkDef(
      {required this.label,
      required this.destination,
      required this.title,
      required this.charsConsumed});

  final String label;
  final String destination;
  final String? title;
  final int charsConsumed;
}

String _applyBackslashEscapes(String s) {
  final out = StringBuffer();
  final runes = s.runes.toList();
  var i = 0;
  while (i < runes.length) {
    final ch = runes[i];
    if (ch == 0x5C &&
        i + 1 < runes.length &&
        isAsciiPunctuation(runes[i + 1])) {
      out.writeCharCode(runes[i + 1]);
      i += 2;
      continue;
    }
    out.writeCharCode(ch);
    i += 1;
  }
  return out.toString();
}

String _extractInfoString(String line) {
  final s = _trimStart(line);
  // PROOF (unreachable): callers guarantee fence characters are present.
  if (s.isEmpty) return ''; // coverage:ignore-line
  final fc = s.runes.first;
  var fenceEnd = 0;
  while (fenceEnd < s.length && s.codeUnitAt(fenceEnd) == fc) {
    fenceEnd += 1;
  }
  final after = _trim(s.substring(fenceEnd));
  var space = -1;
  var idx = 0;
  for (final rune in after.runes) {
    if (_isWhiteSpace(rune)) {
      space = idx;
      break;
    }
    idx += rune > 0xFFFF ? 2 : 1;
  }
  final firstWord = space < 0 ? after : after.substring(0, space);
  return decodeEntities(_applyBackslashEscapes(firstWord));
}

/// Parses `[label]: destination "title"` at the start of [text] (byte-exact:
/// backslash skips count bytes, slices decode at ASCII boundaries just like
/// the reference, whose transient mid-char positions never reach a slice).
_ParsedLinkDef? _parseLinkDefinition(String text) {
  final bytes = utf8.encode(text);
  String dec(int a, int b) => utf8.decode(bytes.sublist(a, b));
  var pos = 0;
  while (pos < 3 && pos < bytes.length && bytes[pos] == 0x20) {
    pos += 1;
  }
  if (pos >= bytes.length || bytes[pos] != 0x5B) return null;
  pos += 1;
  final labelStart = pos;
  while (true) {
    if (pos >= bytes.length) return null;
    final b = bytes[pos];
    if (b == 0x5D) break;
    if (b == 0x5B) return null;
    if (b == 0x5C) {
      pos += 2;
      if (pos > bytes.length) return null;
    } else {
      pos += 1;
    }
  }
  final rawLabel = dec(labelStart, pos);
  if (_trim(rawLabel).isEmpty) return null;
  final label = normalizeLinkLabel(rawLabel);
  pos += 1;
  if (pos >= bytes.length || bytes[pos] != 0x3A) return null;
  pos += 1;
  while (pos < bytes.length && (bytes[pos] == 0x20 || bytes[pos] == 0x09)) {
    pos += 1;
  }
  if (pos < bytes.length && bytes[pos] == 0x0A) {
    pos += 1;
    while (pos < bytes.length && (bytes[pos] == 0x20 || bytes[pos] == 0x09)) {
      pos += 1;
    }
  }
  if (pos >= bytes.length) return null;
  final String destination;
  if (bytes[pos] == 0x3C) {
    pos += 1;
    final ds = pos;
    while (true) {
      if (pos >= bytes.length) return null;
      final b = bytes[pos];
      if (b == 0x3E) break;
      if (b == 0x0A || b == 0x3C) return null;
      if (b == 0x5C) {
        pos += 2;
      } else {
        pos += 1;
      }
    }
    destination =
        normalizeUrl(decodeEntities(_applyBackslashEscapes(dec(ds, pos))));
    pos += 1;
  } else {
    final ds = pos;
    var depth = 0;
    while (true) {
      if (pos >= bytes.length) break;
      final b = bytes[pos];
      if (b == 0x28) {
        depth += 1;
        pos += 1;
      } else if (b == 0x29) {
        if (depth == 0) break;
        depth -= 1;
        pos += 1;
      } else if (b == 0x20 || b < 0x20) {
        // Space or any C0 control ends a bare destination.
        break;
      } else if (b == 0x5C) {
        pos += 2;
      } else {
        pos += 1;
      }
    }
    if (pos == ds) return null;
    destination =
        normalizeUrl(decodeEntities(_applyBackslashEscapes(dec(ds, pos))));
  }
  final beforeTitle = pos;
  String? title;
  var tpos = pos;
  while (tpos < bytes.length && (bytes[tpos] == 0x20 || bytes[tpos] == 0x09)) {
    tpos += 1;
  }
  final hadSpace = tpos > pos;
  var hadNewline = false;
  if (tpos < bytes.length && bytes[tpos] == 0x0A) {
    tpos += 1;
    hadNewline = true;
    while (
        tpos < bytes.length && (bytes[tpos] == 0x20 || bytes[tpos] == 0x09)) {
      tpos += 1;
    }
  }
  if ((hadSpace || hadNewline) && tpos < bytes.length) {
    final titleCh = bytes[tpos];
    final int? closeCh;
    if (titleCh == 0x22) {
      closeCh = 0x22;
    } else if (titleCh == 0x27) {
      closeCh = 0x27;
    } else if (titleCh == 0x28) {
      closeCh = 0x29;
    } else {
      closeCh = null;
    }
    if (closeCh != null) {
      tpos += 1;
      final ts = tpos;
      var esc = false;
      var ok = false;
      while (tpos < bytes.length) {
        final b = bytes[tpos];
        if (esc) {
          esc = false;
          tpos += 1;
          continue;
        }
        if (b == 0x5C) {
          esc = true;
          tpos += 1;
          continue;
        }
        if (b == closeCh) {
          tpos += 1;
          ok = true;
          break;
        }
        if (b == 0x0A && titleCh == 0x28) break;
        tpos += 1;
      }
      if (ok) {
        title = decodeEntities(_applyBackslashEscapes(dec(ts, tpos - 1)));
        pos = tpos;
      }
    }
  }
  while (pos < bytes.length && (bytes[pos] == 0x20 || bytes[pos] == 0x09)) {
    pos += 1;
  }
  if (pos < bytes.length && bytes[pos] == 0x0A) {
    pos += 1;
  } else if (pos < bytes.length) {
    if (title != null) {
      pos = beforeTitle;
      title = null;
      while (pos < bytes.length && (bytes[pos] == 0x20 || bytes[pos] == 0x09)) {
        pos += 1;
      }
      if (pos < bytes.length && bytes[pos] == 0x0A) {
        pos += 1;
      } else if (pos < bytes.length) {
        return null;
      }
    } else {
      return null;
    }
  }
  return _ParsedLinkDef(
      label: label, destination: destination, title: title, charsConsumed: pos);
}

final class BlockParser {
  BlockParser() {
    root = _arena.alloc(const _Document(), null);
    _openContainers.add(root);
    _lastBlankContainer = root;
  }

  final _Arena _arena = _Arena();
  late final int root;
  final List<int> _openContainers = [];
  int? _currentLeaf;
  final LinkRefMap linkRefs = {};
  _ParserMode _mode = _ParserMode.normal;
  bool _lastLineWasBlank = false;
  late int _lastBlankContainer;

  int _innerContainer() => _openContainers.last;

  int _allocNode(_NodeKind kind, int parent) => _arena.alloc(kind, parent);

  void _closeCurrentLeaf() {
    final leafId = _currentLeaf;
    _currentLeaf = null;
    if (leafId == null) return;
    final kind = _arena.get(leafId).kind;
    if (kind is _FencedCode || kind is _HtmlBlock) {
      _mode = _ParserMode.normal;
    }
    _finalizeLeaf(leafId);
  }

  void _closeParagraphOrIcb() {
    final leafId = _currentLeaf;
    if (leafId == null) return;
    final kind = _arena.get(leafId).kind;
    if (kind is _Paragraph || kind is _IndentedCode) {
      _currentLeaf = null;
      _finalizeLeaf(leafId);
    }
  }

  void _finalizeLeaf(int leafId) {
    final kind = _arena.get(leafId).kind;
    if (kind is _Paragraph) {
      _finalizeParagraphLines(leafId, List<String>.of(kind.lines));
    } else if (kind is _IndentedCode) {
      while (kind.lines.isNotEmpty && _trim(kind.lines.last).isEmpty) {
        kind.lines.removeLast();
      }
    }
  }

  void _finalizeParagraphLines(int nodeId, List<String> lines) {
    var text = lines.join('\n');
    _ParsedLinkDef? def;
    while ((def = _parseLinkDefinition(text)) != null) {
      if (!linkRefs.containsKey(def!.label)) {
        linkRefs[def.label] =
            LinkReference(destination: def.destination, title: def.title);
      }
      text = utf8.decode(utf8.encode(text).sublist(def.charsConsumed));
    }
    if (_trim(text).isEmpty) {
      final parent = _arena.get(nodeId).parent ?? root;
      _arena.removeLastChild(parent);
    } else {
      final remaining = text.split('\n');
      final kind = _arena.get(nodeId).kind;
      if (kind is _Paragraph) {
        kind.lines
          ..clear()
          ..addAll(remaining);
        if (kind.lines.isNotEmpty) {
          kind.lines[kind.lines.length - 1] = _trimEnd(kind.lines.last);
        }
      }
    }
  }

  void processLine(String rawLine) {
    final origBlank = _isBlank(rawLine);
    var lineContent = rawLine;
    var lineBaseCol = 0;

    // Container continuation pass.
    final newContainers = <int>[root];
    var lazyParagraphContinuation = false;
    final prevInner = _innerContainer();
    var containerIdx = 1;
    while (containerIdx < _openContainers.length) {
      final contId = _openContainers[containerIdx];
      final tag = _containerKindTag(contId);
      if (tag == _KindTag.blockquote) {
        var bqI = 0;
        var bqCol = lineBaseCol;
        final lb = lineContent;
        while (bqI < 3 && bqI < lb.length && lb.codeUnitAt(bqI) == 0x20) {
          bqI += 1;
          bqCol += 1;
        }
        if (bqI < lb.length && lb.codeUnitAt(bqI) == 0x3E) {
          bqI += 1;
          bqCol += 1;
          if (bqI < lb.length) {
            if (lb.codeUnitAt(bqI) == 0x20) {
              bqI += 1;
              bqCol += 1;
            } else if (lb.codeUnitAt(bqI) == 0x09) {
              final w = 4 - (bqCol % 4);
              bqI += 1;
              if (w > 1) {
                lineContent = '${' ' * (w - 1)}${lineContent.substring(bqI)}';
                lineBaseCol = bqCol + 1;
                newContainers.add(contId);
                containerIdx += 1;
                continue;
              }
              bqCol += w;
            }
          }
          lineContent = lineContent.substring(bqI);
          lineBaseCol = bqCol;
          newContainers.add(contId);
          containerIdx += 1;
        } else if (!origBlank &&
            _leafKindTagOrNull(_currentLeaf) == _LeafTag.paragraph &&
            !_isThematicBreak(lineContent) &&
            _parseAtxHeading(lineContent) == null &&
            !(_indentOf(lineContent, lineBaseCol) < 4 &&
                _startsWithFence(_trimStart(lineContent)))) {
          final lm = parseListMarker(lineContent);
          final lmBlank =
              lm != null && _isBlank(lineContent.substring(lm.markerLen));
          if (lm == null || lmBlank) {
            newContainers.add(contId);
            containerIdx += 1;
            lazyParagraphContinuation = true;
            break;
          }
          break;
        } else {
          break;
        }
      } else if (tag == _KindTag.list) {
        newContainers.add(contId);
        containerIdx += 1;
      } else if (tag == _KindTag.listItem) {
        final effectiveBlank = origBlank || _isBlank(lineContent);
        final ci = _listItemContentIndent(contId);
        final ind = _indentOf(lineContent, lineBaseCol);
        if (!effectiveBlank && ind >= ci) {
          final stripped = _stripIndent(lineContent, ci, lineBaseCol);
          lineContent = stripped.$1;
          lineBaseCol = stripped.$2;
          newContainers.add(contId);
          containerIdx += 1;
        } else if (effectiveBlank) {
          final hasContent =
              _arena.get(contId).children.isNotEmpty || _currentLeaf != null;
          if (hasContent) {
            newContainers.add(contId);
            containerIdx += 1;
          } else {
            break;
          }
        } else if (!origBlank &&
            _leafKindTagOrNull(_currentLeaf) == _LeafTag.paragraph &&
            !_isThematicBreak(lineContent) &&
            parseListMarker(lineContent) == null &&
            !(_indentOf(lineContent, lineBaseCol) < 4 &&
                _startsWithFence(_trimStart(lineContent))) &&
            _parseAtxHeading(lineContent) == null) {
          newContainers.add(contId);
          containerIdx += 1;
          lazyParagraphContinuation = true;
          break;
        } else {
          break;
        }
        // PROOF (unreachable): open containers below root are only ever
        // blockquotes, lists, and items (the only kinds ever pushed).
        // coverage:ignore-start
      } else {
        break;
      }
      // coverage:ignore-end
    }

    if (newContainers.length < _openContainers.length &&
        !lazyParagraphContinuation) {
      _closeCurrentLeaf();
    }
    _openContainers
      ..clear()
      ..addAll(newContainers);

    var blank = origBlank;
    if (!blank && _isBlank(lineContent)) blank = true;
    final currentInner = _innerContainer();

    // Fenced code continuation.
    if (_mode == _ParserMode.fenced) {
      final leafId = _currentLeaf;
      if (leafId != null) {
        // PROOF (unreachable): shrunk containers already cleared the leaf
        // above; equal length means an identical inner (prefix argument).
        // coverage:ignore-start
        if (currentInner != prevInner) {
          _mode = _ParserMode.normal;
          _currentLeaf = null;
        } else {
          // coverage:ignore-end
          final params = _fencedCodeParams(leafId);
          final stripped = _trimStart(lineContent);
          final ind = _indentOf(lineContent, lineBaseCol);
          final cchr = params.$1 == 0x60 ? 0x60 : 0x7E;
          var cnt = 0;
          while (cnt < stripped.length && stripped.codeUnitAt(cnt) == cchr) {
            cnt += 1;
          }
          final isClose = ind < 4 &&
              cnt >= params.$2 &&
              _trim(stripped.substring(cnt)).isEmpty &&
              !stripped.startsWith(params.$1 == 0x60 ? '~' : '`');
          if (isClose) {
            _mode = _ParserMode.normal;
            _currentLeaf = null;
          } else {
            final fline = _stripIndent(lineContent, params.$3, lineBaseCol).$1;
            final kind = _arena.get(leafId).kind;
            if (kind is _FencedCode) kind.lines.add(fline);
          }
          _lastLineWasBlank = origBlank;
          return;
        }
      }
    }

    // HTML block continuation.
    if (_mode == _ParserMode.html) {
      final leafId = _currentLeaf;
      if (leafId != null) {
        // PROOF (unreachable): same prefix argument as fenced above.
        // coverage:ignore-start
        if (currentInner != prevInner) {
          _mode = _ParserMode.normal;
          _currentLeaf = null;
        } else {
          // coverage:ignore-end
          final ht = _htmlBlockType(leafId);
          final kind = _arena.get(leafId).kind;
          if (kind is _HtmlBlock) kind.lines.add(lineContent);
          if (_htmlBlockEnds(lineContent, ht)) {
            _mode = _ParserMode.normal;
            _currentLeaf = null;
          }
          _lastLineWasBlank = origBlank;
          return;
        }
      }
    }

    // PROOF (unreachable): newContainers is always a prefix of the old
    // list, so equal length means an identical inner; a shorter list
    // already cleared the leaf above. Same defensive shape as reference.
    // coverage:ignore-start
    if (currentInner != prevInner &&
        _currentLeaf != null &&
        !lazyParagraphContinuation) {
      final leaf = _currentLeaf!;
      _currentLeaf = null;
      _finalizeLeaf(leaf);
    }
    // coverage:ignore-end

    // Lazy paragraph continuation.
    if (lazyParagraphContinuation) {
      final leafId = _currentLeaf;
      if (leafId != null) {
        final kind = _arena.get(leafId).kind;
        if (kind is _Paragraph) {
          kind.lines.add(lineContent);
          _lastLineWasBlank = false;
          return;
        }
      }
    }

    // Trim list containers that won't continue.
    while (true) {
      if (_openContainers.length <= 1) break;
      final inner = _innerContainer();
      if (_containerKindTag(inner) != _KindTag.list) break;
      if (blank) break;
      final params = _listParams(inner);
      final marker = parseListMarker(lineContent);
      final canContinue = marker != null &&
          marker.ordered == params.$1 &&
          marker.marker == params.$2 &&
          !_isThematicBreak(lineContent);
      if (canContinue) break;
      _openContainers.removeLast();
    }

    var inner = _innerContainer();

    // Blank line.
    if (blank) {
      final leafId = _currentLeaf;
      if (leafId != null) {
        final kind = _arena.get(leafId).kind;
        if (kind is _Paragraph) {
          _currentLeaf = null;
          _finalizeLeaf(leafId);
        } else if (kind is _IndentedCode) {
          final stripped = _stripIndent(rawLine, 4, 0).$1;
          kind.lines.add(stripped);
        }
      }
      _markBlankInContainers(inner);
      _lastLineWasBlank = true;
      _lastBlankContainer = inner;
      return;
    }

    // New block detection (loops for blockquote/list re-dispatch).
    while (true) {
      if (_lastLineWasBlank) {
        final lbk = _containerKindTag(_lastBlankContainer);
        if (lbk == _KindTag.list || lbk == _KindTag.listItem) {
          for (var i = _openContainers.length - 1; i >= 0; i--) {
            final cid = _openContainers[i];
            if (_containerKindTag(cid) == _KindTag.list) {
              final kind = _arena.get(cid).kind;
              if (kind is _List) {
                kind.tight = false;
              }
              break;
            }
          }
        }
        for (var i = _openContainers.length - 1; i >= 0; i--) {
          final cid = _openContainers[i];
          if (_containerKindTag(cid) == _KindTag.listItem) {
            final kind = _arena.get(cid).kind;
            if (kind is _ListItem) {
              kind.hadBlankLine = true;
            }
            break;
          }
        }
      }

      final ind = _indentOf(lineContent, lineBaseCol);

      // 1. Fenced code block.
      if (ind < 4) {
        final stripped = _trimStart(lineContent);
        if (stripped.startsWith('`') || stripped.startsWith('~')) {
          final fc = stripped.runes.first;
          var fl = 0;
          while (fl < stripped.length && stripped.codeUnitAt(fl) == fc) {
            fl += 1;
          }
          if (fl >= 3) {
            final infoAfter = stripped.substring(fl);
            if (fc != 0x60 || !infoAfter.contains('`')) {
              final info = _extractInfoString(lineContent);
              _closeParagraphOrIcb();
              final node = _allocNode(
                  _FencedCode(
                      fenceChar: fc,
                      fenceLen: fl,
                      baseIndent: ind,
                      infoString: info,
                      lines: []),
                  inner);
              _arena.addChild(inner, node);
              _currentLeaf = node;
              _mode = _ParserMode.fenced;
              _lastLineWasBlank = false;
              return;
            }
          }
        }
      }

      // 2. ATX heading.
      if (ind < 4) {
        final atx = _parseAtxHeading(lineContent);
        if (atx != null) {
          _closeParagraphOrIcb();
          final node =
              _allocNode(_Heading(level: atx.$1, content: atx.$2), inner);
          _arena.addChild(inner, node);
          _currentLeaf = null;
          _lastLineWasBlank = false;
          return;
        }
      }

      // 3. Thematic break (with setext check when a paragraph is open).
      if (ind < 4 && _isThematicBreak(lineContent)) {
        final leafId = _currentLeaf;
        if (leafId != null && _arena.get(leafId).kind is _Paragraph) {
          final level = _isSetextUnderline(lineContent);
          if (level != null) {
            final kind = _arena.get(leafId).kind as _Paragraph;
            _finalizeParagraphAsSetext(
                leafId, List<String>.of(kind.lines), level, inner);
            _currentLeaf = null;
            _lastLineWasBlank = false;
            return;
          }
        }
        _closeParagraphOrIcb();
        final node = _allocNode(const _ThematicBreak(), inner);
        _arena.addChild(inner, node);
        _lastLineWasBlank = false;
        return;
      }

      // 4. Setext heading (paragraph with real content only).
      if (ind < 4) {
        final level = _isSetextUnderline(lineContent);
        if (level != null) {
          final leafId = _currentLeaf;
          if (leafId != null && _arena.get(leafId).kind is _Paragraph) {
            final kind = _arena.get(leafId).kind as _Paragraph;
            var text = kind.lines.join('\n');
            _ParsedLinkDef? def;
            while ((def = _parseLinkDefinition(text)) != null) {
              text = utf8.decode(utf8.encode(text).sublist(def!.charsConsumed));
            }
            if (_trim(text).isNotEmpty) {
              _finalizeParagraphAsSetext(
                  leafId, List<String>.of(kind.lines), level, inner);
              _currentLeaf = null;
              _lastLineWasBlank = false;
              return;
            }
          }
        }
      }

      // 5. HTML block.
      if (ind < 4) {
        final leafId = _currentLeaf;
        final isInPara =
            leafId != null && _arena.get(leafId).kind is _Paragraph;
        final htmlType = _detectHtmlBlockType(lineContent);
        if (htmlType != null && (htmlType != 7 || !isInPara)) {
          _closeParagraphOrIcb();
          final alreadyClosed = _htmlBlockEnds(lineContent, htmlType);
          final node = _allocNode(
              _HtmlBlock(htmlType: htmlType, lines: [lineContent]), inner);
          _arena.addChild(inner, node);
          if (!alreadyClosed) {
            _currentLeaf = node;
            _mode = _ParserMode.html;
          }
          _lastLineWasBlank = false;
          return;
        }
      }

      // 6. Blockquote. Detection is ASCII-gated (up to three spaces then
      // '>'), NOT the Unicode trim the reference uses: when non-ASCII
      // whitespace precedes '>', the ASCII-only strip below makes no
      // progress and the re-dispatch loop nests blockquotes forever (a
      // 14-byte infinite loop the reference shares — e.g. "\u{2028}> x").
      // PROOF (behavior-preserving): the gate differs from the reference
      // only where the strip cannot reach '>', which is exactly the class
      // where the reference never terminates; every input the reference
      // finishes parses identically here.
      if (ind < 4 && _startsBlockquote(lineContent)) {
        _closeParagraphOrIcb();
        int? bqId;
        if (!_lastLineWasBlank) {
          final lastChild = _arena.lastChild(inner);
          if (lastChild != null && _arena.get(lastChild).kind is _Blockquote) {
            bqId = lastChild;
          }
        }
        bqId ??= _allocAndAttach(const _Blockquote(), inner);
        _openContainers.add(bqId);
        final lb = lineContent;
        var bqI = 0;
        var bqCol = lineBaseCol;
        while (bqI < lb.length && lb.codeUnitAt(bqI) == 0x20 && bqI < 3) {
          bqI += 1;
          bqCol += 1;
        }
        if (bqI < lb.length && lb.codeUnitAt(bqI) == 0x3E) {
          bqI += 1;
          bqCol += 1;
          if (bqI < lb.length) {
            if (lb.codeUnitAt(bqI) == 0x20) {
              bqI += 1;
              bqCol += 1;
            } else if (lb.codeUnitAt(bqI) == 0x09) {
              final w = 4 - (bqCol % 4);
              bqI += 1;
              if (w > 1) {
                lineContent = '${' ' * (w - 1)}${lineContent.substring(bqI)}';
                lineBaseCol = bqCol + 1;
                inner = bqId;
                if (_isBlank(lineContent)) {
                  _lastLineWasBlank = false;
                  return;
                }
                continue;
              }
              bqCol += w;
            }
          }
        }
        lineContent = lineContent.substring(bqI);
        lineBaseCol = bqCol;
        inner = bqId;
        if (_isBlank(lineContent)) {
          _lastLineWasBlank = false;
          return;
        }
        continue;
      }

      // 7. List item.
      if (ind < 4) {
        final marker = parseListMarker(lineContent);
        if (marker != null) {
          final blankStart = _isBlank(lineContent.substring(marker.markerLen));
          final leafId = _currentLeaf;
          final inPara =
              leafId != null && _arena.get(leafId).kind is _Paragraph;
          var canInterrupt = true;
          if (inPara) {
            final contList = _findMatchingList(marker);
            canInterrupt =
                !(marker.ordered && marker.start != 1 && contList == null);
          }
          final emptyItemInterrupts = blankStart && inPara;
          if (canInterrupt && !emptyItemInterrupts) {
            final listId = _ensureList(marker, inner);
            inner = listId;
            final normalIndent = marker.markerLen;
            var reducedIndent = marker.markerLen - marker.spaceAfter;
            // PROOF (unreachable): markerLen >= indent+1 and spaceAfter <= spaceBytes keeps this >= 1.
            if (reducedIndent < 0) reducedIndent = 0; // coverage:ignore-line
            reducedIndent += 1;
            final contentIndent = (blankStart || marker.spaceAfter >= 5)
                ? reducedIndent
                : normalIndent;
            final itemId = _allocAndAttach(
                _ListItem(contentIndent: contentIndent, hadBlankLine: false),
                listId);
            _openContainers.add(listId);
            _openContainers.add(itemId);
            inner = itemId;
            if (!blankStart) {
              String itemContent;
              int newBaseCol;
              if (marker.spaceAfter >= 5) {
                newBaseCol = _virtualColAfter(lineContent,
                    marker.markerLen - marker.spaceAfter + 1, lineBaseCol);
                itemContent =
                    '${' ' * (marker.spaceAfter - 1)}${lineContent.substring(marker.markerLen)}';
              } else {
                newBaseCol = _virtualColAfter(
                    lineContent, marker.markerLen, lineBaseCol);
                itemContent = lineContent.substring(marker.markerLen);
              }
              var finalContent = itemContent;
              var finalBaseCol = newBaseCol;
              if (marker.spaceAfter == 1 && marker.markerLen > 0) {
                final sepByteIdx = marker.markerLen - 1;
                if (sepByteIdx < lineContent.length &&
                    lineContent.codeUnitAt(sepByteIdx) == 0x09) {
                  final sepCol =
                      _virtualColAfter(lineContent, sepByteIdx, lineBaseCol);
                  final w = 4 - (sepCol % 4);
                  if (w > 1) {
                    finalContent =
                        '${' ' * (w - 1)}${lineContent.substring(marker.markerLen)}';
                    finalBaseCol = sepCol + 1;
                  }
                }
              }
              lineContent = finalContent;
              lineBaseCol = finalBaseCol;
              _lastLineWasBlank = false;
              continue;
            }
            _lastLineWasBlank = false;
            return;
          }
        }
      }

      // 8. Indented code block.
      final leafNow = _currentLeaf;
      final inParagraph =
          leafNow != null && _arena.get(leafNow).kind is _Paragraph;
      if (ind >= 4 && !inParagraph) {
        final stripped = _stripIndent(lineContent, 4, lineBaseCol).$1;
        final leafId = _currentLeaf;
        if (leafId != null && _arena.get(leafId).kind is _IndentedCode) {
          (_arena.get(leafId).kind as _IndentedCode).lines.add(stripped);
        } else {
          _closeParagraphOrIcb();
          final node = _allocAndAttach(_IndentedCode(lines: [stripped]), inner);
          _currentLeaf = node;
        }
        _lastLineWasBlank = false;
        return;
      }

      // 9. Paragraph.
      final paraLeaf = _currentLeaf;
      if (paraLeaf != null && _arena.get(paraLeaf).kind is _Paragraph) {
        (_arena.get(paraLeaf).kind as _Paragraph).lines.add(lineContent);
      } else {
        _closeParagraphOrIcb();
        final node = _allocAndAttach(_Paragraph(lines: [lineContent]), inner);
        _currentLeaf = node;
      }
      _lastLineWasBlank = false;
      return;
    }
  }

  int _allocAndAttach(_NodeKind kind, int parent) {
    final id = _allocNode(kind, parent);
    _arena.addChild(parent, id);
    return id;
  }

  void _finalizeParagraphAsSetext(
      int leafId, List<String> lines, int level, int inner) {
    var text = lines.join('\n');
    _ParsedLinkDef? def;
    while ((def = _parseLinkDefinition(text)) != null) {
      if (!linkRefs.containsKey(def!.label)) {
        linkRefs[def.label] =
            LinkReference(destination: def.destination, title: def.title);
      }
      text = utf8.decode(utf8.encode(text).sublist(def.charsConsumed));
    }
    _arena.removeLastChild(inner);
    if (_trim(text).isNotEmpty) {
      final content = _trim(text);
      _allocAndAttach(_Heading(level: level, content: content), inner);
    }
  }

  void _markBlankInContainers(int inner) {
    final tag = _containerKindTag(inner);
    final kind = _arena.get(inner).kind;
    if (tag == _KindTag.listItem && kind is _ListItem) {
      kind.hadBlankLine = true;
    } else if (tag == _KindTag.list && kind is _List) {
      kind.hadBlankLine = true;
    }
  }

  int? _findMatchingList(ListMarker marker) {
    for (var i = _openContainers.length - 1; i >= 0; i--) {
      final cid = _openContainers[i];
      final kind = _arena.get(cid).kind;
      if (kind is _List &&
          kind.ordered == marker.ordered &&
          kind.marker == marker.marker) {
        return cid;
      }
    }
    return null;
  }

  int _ensureList(ListMarker marker, int inner) {
    final innerKind = _arena.get(inner).kind;
    if (innerKind is _List &&
        innerKind.ordered == marker.ordered &&
        innerKind.marker == marker.marker) {
      _updateListBlank(inner);
      return inner;
    }
    final lastId = _arena.lastChild(inner);
    if (lastId != null) {
      final lastKind = _arena.get(lastId).kind;
      if (lastKind is _List &&
          lastKind.ordered == marker.ordered &&
          lastKind.marker == marker.marker) {
        _updateListBlank(lastId);
        return lastId;
      }
    }
    _closeParagraphOrIcb();
    return _allocAndAttach(
        _List(
            ordered: marker.ordered,
            marker: marker.marker,
            start: marker.start,
            tight: true,
            hadBlankLine: false),
        inner);
  }

  void _updateListBlank(int listId) {
    final tag = _containerKindTag(_lastBlankContainer);
    final hadBlank =
        _lastLineWasBlank && (tag == _KindTag.list || tag == _KindTag.listItem);
    final kind = _arena.get(listId).kind;
    // PROOF (unreachable): both callers check `is _List` first.
    if (kind is! _List) return; // coverage:ignore-line
    if (hadBlank) {
      kind.tight = false;
      kind.hadBlankLine = false;
    } else {
      kind.hadBlankLine = false;
    }
  }

  _KindTag _containerKindTag(int id) {
    final kind = _arena.get(id).kind;
    if (kind is _Document) return _KindTag.document;
    if (kind is _Blockquote) return _KindTag.blockquote;
    if (kind is _List) return _KindTag.list;
    if (kind is _ListItem) return _KindTag.listItem;
    return _KindTag.other;
  }

  _LeafTag? _leafKindTagOrNull(int? id) {
    if (id == null) return null;
    final kind = _arena.get(id).kind;
    if (kind is _Paragraph) return _LeafTag.paragraph;
    if (kind is _FencedCode) return _LeafTag.fencedCode;
    if (kind is _IndentedCode) return _LeafTag.indentedCode;
    if (kind is _HtmlBlock) return _LeafTag.htmlBlock;
    return _LeafTag.other;
  }

  int _listItemContentIndent(int id) {
    final kind = _arena.get(id).kind;
    return kind is _ListItem ? kind.contentIndent : 0;
  }

  (bool, int) _listParams(int id) {
    final kind = _arena.get(id).kind;
    return kind is _List ? (kind.ordered, kind.marker) : (false, 0x2D);
  }

  (int, int, int) _fencedCodeParams(int id) {
    final kind = _arena.get(id).kind;
    return kind is _FencedCode
        ? (kind.fenceChar, kind.fenceLen, kind.baseIndent)
        : (0x60, 3, 0);
  }

  int _htmlBlockType(int id) {
    final kind = _arena.get(id).kind;
    return kind is _HtmlBlock ? kind.htmlType : 6;
  }

  (List<FinalBlock>, LinkRefMap) finalize() {
    final leafId = _currentLeaf;
    _currentLeaf = null;
    if (leafId != null) _finalizeLeaf(leafId);
    return (_convertNodeChildren(root), linkRefs);
  }

  List<FinalBlock> _convertNodeChildren(int id) {
    final out = <FinalBlock>[];
    for (final cid in List<int>.of(_arena.get(id).children)) {
      final converted = _convertNode(cid);
      if (converted != null) out.add(converted);
    }
    return out;
  }

  FinalBlock? _convertNode(int id) {
    final kind = _arena.get(id).kind;
    // PROOF (unreachable): only children are ever converted, and the
    // Document node is only ever the root — never a child.
    // coverage:ignore-start
    if (kind is _Document) {
      return BlockquoteBlock(children: _convertNodeChildren(id));
    }
    // coverage:ignore-end
    if (kind is _Heading) {
      return HeadingBlock(level: kind.level, rawContent: kind.content);
    }
    if (kind is _Paragraph) {
      if (kind.lines.isEmpty || kind.lines.every((l) => _trim(l).isEmpty)) {
        return null;
      }
      final content = kind.lines.map((l) => _trimAsciiStart(l)).join('\n');
      return ParagraphBlock(rawContent: content);
    }
    if (kind is _FencedCode) {
      final lang = kind.infoString.isEmpty ? null : kind.infoString;
      final value = kind.lines.isEmpty ? '' : '${kind.lines.join('\n')}\n';
      return CodeBlock(language: lang, value: value);
    }
    if (kind is _IndentedCode) {
      // PROOF (unreachable): line zero is always non-blank (openers carry content).
      if (kind.lines.isEmpty) return null; // coverage:ignore-line
      return CodeBlock(language: null, value: '${kind.lines.join('\n')}\n');
    }
    if (kind is _HtmlBlock) {
      final ls = List<String>.of(kind.lines);
      while (ls.isNotEmpty && _trim(ls.last).isEmpty) {
        ls.removeLast();
      }
      final value = ls.isEmpty ? '' : '${ls.join('\n')}\n';
      return HtmlBlock(value: value);
    }
    if (kind is _Blockquote) {
      return BlockquoteBlock(children: _convertNodeChildren(id));
    }
    if (kind is _List) {
      final children = List<int>.of(_arena.get(id).children);
      var itemsLoose = false;
      for (final itemId in children) {
        final itemKind = _arena.get(itemId).kind;
        if (itemKind is _ListItem &&
            itemKind.hadBlankLine &&
            _arena.get(itemId).children.length > 1) {
          itemsLoose = true;
          break;
        }
      }
      final isTight = kind.tight && !kind.hadBlankLine && !itemsLoose;
      final items = <FinalBlock>[];
      for (final cid in children) {
        final converted = _convertNode(cid);
        if (converted != null) items.add(converted);
      }
      return ListBlock(
          ordered: kind.ordered,
          start: kind.ordered ? kind.start : null,
          tight: isTight,
          items: items);
    }
    if (kind is _ListItem) {
      return ListItemBlock(children: _convertNodeChildren(id));
    }
    if (kind is _ThematicBreak) {
      return const ThematicBreakBlock();
    }
    // PROOF (unreachable): every _NodeKind is handled above.
    throw StateError('unreachable node kind'); // coverage:ignore-line
  }
}

/// Parses Markdown into top-level blocks plus the link reference map.
/// Call the inline resolver on headings/paragraphs to complete phase 2.
(List<FinalBlock>, LinkRefMap) parseBlocks(String input) {
  final normalized = input.replaceAll('\r\n', '\n').replaceAll('\r', '\n');
  final lines = normalized.split('\n');
  if (lines.isNotEmpty && lines.last.isEmpty) lines.removeLast();
  final parser = BlockParser();
  for (final line in lines) {
    parser.processLine(line);
  }
  return parser.finalize();
}
