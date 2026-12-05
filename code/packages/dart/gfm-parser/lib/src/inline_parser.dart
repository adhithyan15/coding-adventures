/// Inline parser: phase 2 of GFM parsing. Scans raw inline strings into
/// emphasis, links, code spans, and friends via the delimiter-stack
/// algorithm, then resolves blocks into the final DocumentNode.
library;

import 'dart:convert';

import 'package:coding_adventures_document_ast/document_ast.dart';

import 'alnum.dart';
import 'block_parser.dart';
import 'entities.dart';
import 'scanner.dart';

final class _DelimToken {
  _DelimToken(
      {required this.ch,
      required this.count,
      required this.canOpen,
      required this.canClose,
      required this.active});

  final int ch;
  int count;
  final bool canOpen;
  final bool canClose;
  final bool active;
}

final class _NodeToken {
  _NodeToken(this.node);

  final InlineNode node;
}

final class _BracketToken {
  _BracketToken(
      {required this.isImage, required this.active, required this.sourcePos});

  final bool isImage;
  bool active;
  final int sourcePos;
}

sealed class _Token {
  const _Token();
}

final class _Delim extends _Token {
  _Delim(this.delim);

  final _DelimToken delim;
}

final class _Node extends _Token {
  _Node(this.node);

  final _NodeToken node;
}

final class _Bracket extends _Token {
  _Bracket(this.bracket);

  final _BracketToken bracket;
}

int _utf8Len(int rune) {
  if (rune < 0x80) return 1;
  if (rune < 0x800) return 2;
  if (rune < 0x10000) return 3;
  return 4;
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

/// Parses raw inline content into inline nodes.
List<InlineNode> parseInline(String raw, LinkRefMap linkRefs) {
  final scanner = Scanner(raw);
  final tokens = <_Token>[];
  final bracketStack = <int>[];
  var textBuf = StringBuffer();

  void flushText() {
    if (textBuf.isNotEmpty) {
      tokens.add(_Node(_NodeToken(TextNode(textBuf.toString()))));
      textBuf = StringBuffer();
    }
  }

  void pushNode(InlineNode node) {
    tokens.add(_Node(_NodeToken(node)));
  }

  while (!scanner.done()) {
    final ch = scanner.peekChar(0);

    // 1. Backslash escape.
    if (ch == 0x5C) {
      final next = scanner.peekChar(1);
      if (next != 0 && isAsciiPunctuation(next)) {
        scanner.skip(1 + _utf8Len(next));
        textBuf.writeCharCode(next);
        continue;
      }
      if (next == 0x0A) {
        scanner.skip(2);
        flushText();
        pushNode(const HardBreakNode());
        continue;
      }
      scanner.skip(1);
      textBuf.writeCharCode(0x5C);
      continue;
    }

    // 2. HTML character reference.
    if (ch == 0x26) {
      final rest = scanner.rest();
      final end = _findEntityEnd(rest);
      if (end != null) {
        textBuf.write(decodeEntity(rest.substring(0, end)));
        scanner.skip(end);
        continue;
      }
      scanner.skip(1);
      textBuf.writeCharCode(0x26);
      continue;
    }

    // 3. Code span.
    if (ch == 0x60) {
      final span = _tryCodeSpan(scanner);
      if (span != null) {
        flushText();
        pushNode(CodeSpanNode(span));
        continue;
      }
      textBuf.write(scanner.consumeWhile((c) => c == 0x60));
      continue;
    }

    // 4 & 5. HTML inline and autolinks.
    if (ch == 0x3C) {
      final autolink = _tryAutolink(scanner);
      if (autolink != null) {
        flushText();
        pushNode(autolink);
        continue;
      }
      final html = _tryHtmlInline(scanner);
      if (html != null) {
        flushText();
        pushNode(html);
        continue;
      }
      scanner.skip(1);
      textBuf.writeCharCode(0x3C);
      continue;
    }

    // Image opener `![`.
    if (ch == 0x21 && scanner.peekChar(1) == 0x5B) {
      flushText();
      final tokIdx = tokens.length;
      scanner.skip(2);
      bracketStack.add(tokIdx);
      tokens.add(_Bracket(
          _BracketToken(isImage: true, active: true, sourcePos: scanner.pos)));
      continue;
    }

    // Link opener `[`.
    if (ch == 0x5B) {
      flushText();
      final tokIdx = tokens.length;
      scanner.skip(1);
      bracketStack.add(tokIdx);
      tokens.add(_Bracket(
          _BracketToken(isImage: false, active: true, sourcePos: scanner.pos)));
      continue;
    }

    // Link/image closer `]`.
    if (ch == 0x5D) {
      scanner.skip(1);
      if (bracketStack.isNotEmpty) {
        final top = tokens[bracketStack.last];
        if (top is _Bracket && !top.bracket.active && !top.bracket.isImage) {
          bracketStack.removeLast();
          textBuf.writeCharCode(0x5D);
          continue;
        }
      }
      final openerStackIdx = _findActiveBracketOpener(bracketStack, tokens);
      if (openerStackIdx < 0) {
        textBuf.writeCharCode(0x5D);
        continue;
      }
      final openerTokIdx = bracketStack[openerStackIdx];
      final openerTok = tokens[openerTokIdx];
      // PROOF (unreachable): removals stay aligned, so stack indices
      // always point at brackets.
      // coverage:ignore-start
      if (openerTok is! _Bracket) {
        textBuf.writeCharCode(0x5D);
        continue;
      }
      // coverage:ignore-end
      final opener = openerTok.bracket;
      flushText();
      final closerPos = scanner.pos - 1;
      final innerTextForLabel = scanner.slice(opener.sourcePos, closerPos);
      final linkResult =
          _tryLinkAfterClose(scanner, linkRefs, innerTextForLabel);
      if (linkResult == null) {
        opener.active = false;
        bracketStack.removeAt(openerStackIdx);
        textBuf.writeCharCode(0x5D);
        continue;
      }
      flushText();
      final innerForResolve = tokens.sublist(openerTokIdx + 1);
      tokens.removeRange(openerTokIdx, tokens.length);
      bracketStack.removeRange(openerStackIdx, bracketStack.length);
      final innerNodes = _resolveEmphasis(innerForResolve);
      if (opener.isImage) {
        pushNode(ImageNode(
            destination: linkResult.destination,
            title: linkResult.title,
            alt: _extractPlainText(innerNodes)));
      } else {
        pushNode(LinkNode(
            destination: linkResult.destination,
            title: linkResult.title,
            children: innerNodes));
        for (final idx in bracketStack) {
          final tok = tokens[idx];
          if (tok is _Bracket && !tok.bracket.isImage) {
            tok.bracket.active = false;
          }
        }
      }
      continue;
    }

    // 8. Emphasis/strong/strikethrough delimiter run.
    if (ch == 0x2A ||
        ch == 0x5F ||
        (ch == 0x7E && scanner.peekChar(1) == 0x7E)) {
      flushText();
      tokens.add(_Delim(_scanDelimiterRun(scanner, ch)));
      continue;
    }

    // 6 & 7. Line breaks.
    if (ch == 0x0A) {
      scanner.skip(1);
      final current = textBuf.toString();
      final trimmed = _trimAsciiEnd(current);
      final currentBytes = utf8.encode(current).length;
      final trimmedBytes = utf8.encode(trimmed).length;
      final bool hard;
      if (current.endsWith('  ') || trimmedBytes + 2 <= currentBytes) {
        hard = true;
      } else {
        hard = false;
      }
      textBuf = StringBuffer(trimmed);
      flushText();
      pushNode(hard ? const HardBreakNode() : const SoftBreakNode());
      continue;
    }

    textBuf.writeCharCode(ch);
    scanner.skip(_utf8Len(ch));
  }

  flushText();
  return _resolveEmphasis(tokens);
}

String _trimAsciiEnd(String s) {
  var end = s.length;
  while (end > 0 &&
      (s.codeUnitAt(end - 1) == 0x20 || s.codeUnitAt(end - 1) == 0x09)) {
    end -= 1;
  }
  return s.substring(0, end);
}

int? _findEntityEnd(String s) {
  // PROOF (unreachable): the only caller guarantees a leading '&'.
  if (!s.startsWith('&')) return null; // coverage:ignore-line
  if (s.length < 2) return null;
  if (s.codeUnitAt(1) == 0x23) {
    if (s.length < 3) return null;
    final isHex = s.codeUnitAt(2) == 0x78 || s.codeUnitAt(2) == 0x58;
    final digitStart = isHex ? 3 : 2;
    if (digitStart >= s.length) return null;
    var end = 0;
    final max = isHex ? 6 : 7;
    while (end < max && digitStart + end < s.length) {
      final c = s.codeUnitAt(digitStart + end);
      final ok = isHex
          ? ((c >= 0x30 && c <= 0x39) ||
              (c >= 0x61 && c <= 0x66) ||
              (c >= 0x41 && c <= 0x46))
          : (c >= 0x30 && c <= 0x39);
      if (!ok) break;
      end += 1;
    }
    if (end == 0) return null;
    final semiPos = digitStart + end;
    if (semiPos < s.length && s.codeUnitAt(semiPos) == 0x3B) {
      return semiPos + 1;
    }
    return null;
  }
  final first = s.codeUnitAt(1);
  if (!((first >= 0x41 && first <= 0x5A) || (first >= 0x61 && first <= 0x7A))) {
    return null;
  }
  var end = 0;
  while (end < 32 && 1 + end < s.length) {
    final c = s.codeUnitAt(1 + end);
    if (!((c >= 0x30 && c <= 0x39) ||
        (c >= 0x41 && c <= 0x5A) ||
        (c >= 0x61 && c <= 0x7A))) {
      break;
    }
    end += 1;
  }
  // PROOF (unreachable): the validated first char guarantees end >= 1.
  if (end == 0) return null; // coverage:ignore-line
  final semiPos = 1 + end;
  if (semiPos < s.length && s.codeUnitAt(semiPos) == 0x3B) {
    return semiPos + 1;
  }
  return null;
}

_DelimToken _scanDelimiterRun(Scanner scanner, int char) {
  final runStart = scanner.pos;
  var preChar = 0;
  if (runStart > 0) {
    final before = scanner.slice(0, runStart).runes.toList();
    if (before.isNotEmpty) preChar = before.last;
  }
  final run = scanner.consumeWhile((c) => c == char);
  var count = 0;
  for (final _ in run.runes) {
    count += 1;
  }
  final postChar = scanner.peekChar(0);
  final afterWhitespace = postChar == 0 || isUnicodeWhitespace(postChar);
  final afterPunctuation = postChar != 0 && isUnicodePunctuation(postChar);
  final beforeWhitespace = preChar == 0 || isUnicodeWhitespace(preChar);
  final beforePunctuation = preChar != 0 && isUnicodePunctuation(preChar);
  final leftFlanking = !afterWhitespace &&
      (!afterPunctuation || beforeWhitespace || beforePunctuation);
  final rightFlanking = !beforeWhitespace &&
      (!beforePunctuation || afterWhitespace || afterPunctuation);
  final bool canOpen;
  final bool canClose;
  if (char == 0x2A) {
    canOpen = leftFlanking;
    canClose = rightFlanking;
  } else if (char == 0x7E) {
    canOpen = count >= 2;
    canClose = count >= 2;
  } else {
    canOpen = leftFlanking && (!rightFlanking || beforePunctuation);
    canClose = rightFlanking && (!leftFlanking || afterPunctuation);
  }
  return _DelimToken(
      ch: char,
      count: count,
      canOpen: canOpen,
      canClose: canClose,
      active: true);
}

List<InlineNode> _resolveEmphasis(List<_Token> tokens) {
  final toks = List<_Token>.of(tokens);
  var i = 0;
  while (i < toks.length) {
    final current = toks[i];
    if (current is! _Delim ||
        !current.delim.canClose ||
        !current.delim.active) {
      i += 1;
      continue;
    }
    final closer = current.delim;
    int? openerIdx;
    for (var j = i - 1; j >= 0; j--) {
      final t = toks[j];
      if (t is! _Delim ||
          !t.delim.canOpen ||
          !t.delim.active ||
          t.delim.ch != closer.ch) {
        continue;
      }
      if (((t.delim.canOpen && t.delim.canClose) ||
              (closer.canOpen && closer.canClose)) &&
          (t.delim.count + closer.count) % 3 == 0 &&
          t.delim.count % 3 != 0) {
        continue;
      }
      openerIdx = j;
      break;
    }
    if (openerIdx == null) {
      i += 1;
      continue;
    }
    final openerTok = toks[openerIdx];
    final closerTok = toks[i];
    // PROOF (unreachable): openerIdx only ever indexes _Delim matches and
    // i was checked _Delim at the loop head with no mutation between.
    // coverage:ignore-start
    if (openerTok is! _Delim || closerTok is! _Delim) {
      i += 1;
      continue;
    }
    // coverage:ignore-end
    final openerCount = openerTok.delim.count;
    final closerCount = closerTok.delim.count;
    final useLen =
        closer.ch == 0x7E || (openerCount >= 2 && closerCount >= 2) ? 2 : 1;
    final isStrong = closer.ch != 0x7E && useLen == 2;
    final innerNodes = _resolveEmphasis(toks.sublist(openerIdx + 1, i));
    final InlineNode emphNode;
    if (closer.ch == 0x7E) {
      emphNode = StrikethroughNode(innerNodes);
    } else if (isStrong) {
      emphNode = StrongNode(innerNodes);
    } else {
      emphNode = EmphasisNode(innerNodes);
    }
    toks.removeRange(openerIdx + 1, i);
    toks.insert(openerIdx + 1, _Node(_NodeToken(emphNode)));
    i = openerIdx + 2;
    (toks[openerIdx] as _Delim).delim.count -= useLen;
    (toks[i] as _Delim).delim.count -= useLen;
    if ((toks[openerIdx] as _Delim).delim.count == 0) {
      toks.removeAt(openerIdx);
      i = openerIdx + 1;
    }
    if (i < toks.length &&
        toks[i] is _Delim &&
        (toks[i] as _Delim).delim.count == 0) {
      toks.removeAt(i);
    }
  }
  final out = <InlineNode>[];
  for (final tok in toks) {
    if (tok is _Node) {
      out.add(tok.node.node);
    } else if (tok is _Bracket) {
      out.add(TextNode(tok.bracket.isImage ? '![' : '['));
    } else if (tok is _Delim) {
      out.add(TextNode(String.fromCharCodes(
          List<int>.filled(tok.delim.count, tok.delim.ch))));
    }
  }
  return out;
}

String? _tryCodeSpan(Scanner scanner) {
  final saved = scanner.pos;
  // Tick runs are ASCII-only, so unit length equals byte length.
  final tickLen = scanner.consumeWhile((c) => c == 0x60).length;
  var content = StringBuffer();
  while (!scanner.done()) {
    if (scanner.peekChar(0) == 0x60) {
      final closeLen = scanner.consumeWhile((c) => c == 0x60).length;
      if (closeLen == tickLen) {
        var value =
            content.toString().replaceAll('\r', ' ').replaceAll('\n', ' ');
        if (utf8.encode(value).length >= 2 &&
            value.startsWith(' ') &&
            value.endsWith(' ') &&
            _trimRt(value).isNotEmpty) {
          value = value.substring(1, value.length - 1);
        }
        return value;
      }
      content.write('`' * closeLen);
    } else {
      content.writeCharCode(scanner.advance());
    }
  }
  scanner.pos = saved;
  return null;
}

/// Rust `str::trim` (White_Space), probed: 0009-000D, 0020, 0085, 00A0,
/// 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000.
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

String _trimRt(String s) {
  final runes = s.runes.toList();
  var start = 0;
  var end = runes.length;
  while (start < end && _isWhiteSpace(runes[start])) {
    start += 1;
  }
  while (end > start && _isWhiteSpace(runes[end - 1])) {
    end -= 1;
  }
  return String.fromCharCodes(runes.sublist(start, end));
}

RawInlineNode? _tryHtmlInline(Scanner scanner) {
  // PROOF (unreachable): callers only invoke at '<' (pos restored on failure).
  if (scanner.peekChar(0) != 0x3C) return null; // coverage:ignore-line
  final saved = scanner.pos;
  scanner.skip(1);
  final ch = scanner.peekChar(0);

  // HTML comment.
  if (scanner.matchStr('!--')) {
    final contentStart = scanner.pos;
    if (scanner.peekChar(0) == 0x3E || scanner.rest().startsWith('->')) {
      final invalidLen = scanner.peekChar(0) == 0x3E ? 1 : 2;
      scanner.skip(invalidLen);
      return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
    }
    while (true) {
      if (scanner.done()) {
        scanner.pos = saved;
        return null;
      }
      if (scanner.matchStr('-->')) {
        final content = scanner.slice(contentStart, scanner.pos - 3);
        if (content.endsWith('-')) {
          scanner.pos = saved;
          return null;
        }
        return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
      }
      scanner.skip(1);
    }
  }

  // Processing instruction.
  if (scanner.matchStr('?')) {
    while (true) {
      if (scanner.done()) {
        scanner.pos = saved;
        return null;
      }
      if (scanner.matchStr('?>')) {
        return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
      }
      scanner.skip(1);
    }
  }

  // CDATA.
  if (scanner.matchStr('![CDATA[')) {
    while (true) {
      if (scanner.done()) {
        scanner.pos = saved;
        return null;
      }
      if (scanner.matchStr(']]>')) {
        return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
      }
      scanner.skip(1);
    }
  }

  // Declaration.
  if (scanner.matchStr('!')) {
    if (_isAsciiUppercase(scanner.peekChar(0))) {
      scanner.consumeWhile((c) => c != 0x3E);
      if (scanner.matchStr('>')) {
        return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
      }
    }
    scanner.pos = saved;
    return null;
  }

  // Closing tag.
  if (ch == 0x2F) {
    scanner.skip(1);
    final tag = scanner.consumeWhile((c) => isAlphanumeric(c) || c == 0x2D);
    if (tag.isEmpty) {
      scanner.pos = saved;
      return null;
    }
    scanner.skipSpaces();
    if (!scanner.matchStr('>')) {
      scanner.pos = saved;
      return null;
    }
    return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
  }

  // Open tag.
  if (_isAsciiAlphabetic(ch)) {
    scanner.consumeWhile((c) => isAlphanumeric(c) || c == 0x2D);
    var newlines = 0;
    while (true) {
      final spaceLen = scanner.skipSpaces();
      if (newlines == 0 && scanner.peekChar(0) == 0x0A) {
        newlines += 1;
        scanner.skip(1);
        scanner.skipSpaces();
      }
      final next = scanner.peekChar(0);
      if (next == 0x3E || next == 0x2F || next == 0) break;
      if (next == 0x0A) {
        scanner.pos = saved;
        return null;
      }
      if (spaceLen == 0 && newlines == 0) {
        scanner.pos = saved;
        return null;
      }
      if (!_isAsciiAlphabetic(next) && next != 0x5F && next != 0x3A) {
        scanner.pos = saved;
        return null;
      }
      scanner.consumeWhile((c) =>
          _isAsciiAlphanumeric(c) ||
          c == 0x5F ||
          c == 0x3A ||
          c == 0x2E ||
          c == 0x2D);
      final beforeEq = scanner.pos;
      scanner.skipSpaces();
      if (scanner.peekChar(0) == 0x3D) {
        scanner.skip(1);
        scanner.skipSpaces();
        final q = scanner.peekChar(0);
        if (q == 0x22 || q == 0x27) {
          scanner.skip(1);
          var closed = false;
          while (!scanner.done()) {
            final vc = scanner.peekChar(0);
            if (vc == q) {
              scanner.skip(_utf8Len(q));
              closed = true;
              break;
            }
            if (vc == 0x0A) {
              if (newlines >= 1) {
                scanner.pos = saved;
                return null;
              }
              newlines += 1;
            }
            scanner.skip(_utf8Len(vc));
          }
          if (!closed) {
            scanner.pos = saved;
            return null;
          }
        } else {
          final unquoted = scanner.consumeWhile((c) =>
              !_isAsciiWhitespace(c) &&
              c != 0x22 &&
              c != 0x27 &&
              c != 0x3D &&
              c != 0x3C &&
              c != 0x3E &&
              c != 0x60);
          if (unquoted.isEmpty) {
            scanner.pos = saved;
            return null;
          }
        }
      } else {
        scanner.pos = beforeEq;
      }
    }
    if (!scanner.matchStr('/>') && !scanner.matchStr('>')) {
      scanner.pos = saved;
      return null;
    }
    return RawInlineNode(format: 'html', value: scanner.sliceFrom(saved));
  }

  scanner.pos = saved;
  return null;
}

AutolinkNode? _tryAutolink(Scanner scanner) {
  // PROOF (unreachable): callers only invoke at '<' (pos restored on failure).
  if (scanner.peekChar(0) != 0x3C) return null; // coverage:ignore-line
  final saved = scanner.pos;
  scanner.skip(1);
  final start = scanner.pos;

  // Email autolink.
  final local = scanner.consumeWhile(
      (c) => c != 0x3C && c != 0x3E && c != 0x40 && !_isAsciiWhitespace(c));
  if (local.isNotEmpty && scanner.peekChar(0) == 0x40) {
    scanner.skip(1);
    final domain = scanner.consumeWhile((c) => c != 0x3C && c != 0x3E);
    if (domain.isNotEmpty && scanner.matchStr('>')) {
      if (_isValidEmailLocal(local) && _isValidEmailDomain(domain)) {
        return AutolinkNode(destination: '$local@$domain', isEmail: true);
      }
    }
  }

  // Retry as URL autolink.
  scanner.pos = start;
  final scheme = scanner.consumeWhile(
      (c) => isAlphanumeric(c) || c == 0x2B || c == 0x2D || c == 0x2E);
  if (utf8.encode(scheme).length >= 2 &&
      utf8.encode(scheme).length <= 32 &&
      scanner.matchStr(':')) {
    final path = scanner
        .consumeWhile((c) => c != 0x20 && c != 0x3C && c != 0x3E && c != 0x0A);
    if (scanner.matchStr('>')) {
      return AutolinkNode(destination: '$scheme:$path', isEmail: false);
    }
  }

  scanner.pos = saved;
  return null;
}

bool _isValidEmailLocal(String s) {
  // PROOF (unreachable): callers guard non-empty first.
  if (s.isEmpty) return false; // coverage:ignore-line
  const extra = ".!#\$%&'*+/=?^_`{|}~-";
  for (final rune in s.runes) {
    if (isAlphanumeric(rune)) continue;
    if (rune <= 0x7F && extra.contains(String.fromCharCode(rune))) {
      continue;
    }
    return false;
  }
  return true;
}

bool _isValidEmailDomain(String s) {
  // PROOF (unreachable): callers guard non-empty first.
  if (s.isEmpty) return false; // coverage:ignore-line
  final parts = s.split('.');
  // PROOF (unreachable): split always yields at least one part.
  // coverage:ignore-start
  if (parts.isEmpty) return true;
  // coverage:ignore-end
  for (final part in parts) {
    if (part.isEmpty) return false;
    for (final rune in part.runes) {
      if (!isAlphanumeric(rune) && rune != 0x2D) return false;
    }
    if (part.startsWith('-') || part.endsWith('-')) return false;
  }
  return true;
}

final class _LinkResult {
  const _LinkResult({required this.destination, required this.title});

  final String destination;
  final String? title;
}

_LinkResult? _tryLinkAfterClose(
    Scanner scanner, LinkRefMap linkRefs, String innerText) {
  final saved = scanner.pos;

  // Inline link.
  if (scanner.peekChar(0) == 0x28) {
    final inlineResult = _tryInlineLink(scanner);
    if (inlineResult != null) return inlineResult;
    scanner.pos = saved;
  }

  // Full reference or collapsed [].
  if (scanner.peekChar(0) == 0x5B) {
    scanner.skip(1);
    final labelBuf = StringBuffer();
    var valid = true;
    while (!scanner.done()) {
      final c = scanner.peekChar(0);
      if (c == 0x5D) {
        scanner.skip(1);
        break;
      }
      if (c == 0x0A || c == 0x5B) {
        valid = false;
        break;
      }
      if (c == 0x5C) {
        scanner.skip(1);
        if (!scanner.done()) {
          final next = scanner.advance();
          labelBuf.writeCharCode(0x5C);
          labelBuf.writeCharCode(next);
        }
      } else {
        labelBuf.writeCharCode(c);
        scanner.skip(_utf8Len(c));
      }
    }
    if (valid) {
      if (_trimRt(labelBuf.toString()).isEmpty) {
        final label = normalizeLinkLabel(innerText);
        final ref = linkRefs[label];
        if (ref != null) {
          return _LinkResult(destination: ref.destination, title: ref.title);
        }
      } else {
        final label = normalizeLinkLabel(labelBuf.toString());
        final ref = linkRefs[label];
        if (ref != null) {
          return _LinkResult(destination: ref.destination, title: ref.title);
        }
      }
    }
    scanner.pos = saved;
    return null;
  }

  // Shortcut reference.
  final label = normalizeLinkLabel(innerText);
  final ref = linkRefs[label];
  if (ref != null) {
    return _LinkResult(destination: ref.destination, title: ref.title);
  }
  return null;
}

_LinkResult? _tryInlineLink(Scanner scanner) {
  scanner.skip(1);
  _skipOptionalSpacesAndNewline(scanner);
  final String destination;
  if (scanner.peekChar(0) == 0x3C) {
    scanner.skip(1);
    final destBuf = StringBuffer();
    while (true) {
      if (scanner.done()) return null;
      final c = scanner.peekChar(0);
      if (c == 0x0A || c == 0x0D) return null;
      if (c == 0x5C) {
        scanner.skip(1);
        final next = scanner.advance();
        if (isAsciiPunctuation(next)) {
          destBuf.writeCharCode(next);
        } else {
          destBuf.writeCharCode(0x5C);
          destBuf.writeCharCode(next);
        }
      } else if (c == 0x3E) {
        scanner.skip(1);
        break;
      } else if (c == 0x3C) {
        return null;
      } else {
        destBuf.writeCharCode(c);
        scanner.skip(_utf8Len(c));
      }
    }
    destination = normalizeUrl(decodeEntities(destBuf.toString()));
  } else {
    var depth = 0;
    final destStart = scanner.pos;
    while (true) {
      if (scanner.done()) break;
      final c = scanner.peekChar(0);
      if (c == 0x28) {
        depth += 1;
        scanner.skip(1);
      } else if (c == 0x29) {
        if (depth == 0) break;
        depth -= 1;
        scanner.skip(1);
      } else if (c == 0x5C) {
        scanner.skip(2);
      } else if (_isAsciiWhitespace(c)) {
        break;
      } else {
        scanner.skip(_utf8Len(c));
      }
    }
    final destRaw = scanner.slice(destStart, scanner.pos);
    destination =
        normalizeUrl(decodeEntities(_applyBackslashEscapesInline(destRaw)));
  }

  _skipOptionalSpacesAndNewline(scanner);

  String? title;
  final q = scanner.peekChar(0);
  if (q == 0x22 || q == 0x27 || q == 0x28) {
    final closeQ = q == 0x28 ? 0x29 : q;
    scanner.skip(_utf8Len(q));
    final titleBuf = StringBuffer();
    while (true) {
      if (scanner.done()) {
        title = null;
        break;
      }
      final c = scanner.peekChar(0);
      if (c == 0x5C) {
        scanner.skip(1);
        final next = scanner.advance();
        if (isAsciiPunctuation(next)) {
          titleBuf.writeCharCode(next);
        } else {
          titleBuf.writeCharCode(0x5C);
          titleBuf.writeCharCode(next);
        }
      } else if (c == closeQ) {
        scanner.skip(_utf8Len(closeQ));
        title = decodeEntities(titleBuf.toString());
        break;
      } else if (c == 0x0A && q == 0x28) {
        title = null;
        break;
      } else {
        titleBuf.writeCharCode(c);
        scanner.skip(_utf8Len(c));
      }
    }
  }

  scanner.skipSpaces();
  if (!scanner.matchStr(')')) return null;
  return _LinkResult(destination: destination, title: title);
}

String _applyBackslashEscapesInline(String s) {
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

void _skipOptionalSpacesAndNewline(Scanner scanner) {
  scanner.skipSpaces();
  if (scanner.peekChar(0) == 0x0A) {
    scanner.skip(1);
    scanner.skipSpaces();
  } else if (scanner.peekChar(0) == 0x0D && scanner.peekChar(1) == 0x0A) {
    scanner.skip(2);
    scanner.skipSpaces();
  }
}

int _findActiveBracketOpener(List<int> bracketStack, List<_Token> tokens) {
  for (var i = bracketStack.length - 1; i >= 0; i--) {
    final idx = bracketStack[i];
    if (idx < tokens.length) {
      final tok = tokens[idx];
      if (tok is _Bracket && tok.bracket.active) return i;
    }
  }
  return -1;
}

String _extractPlainText(List<InlineNode> nodes) {
  final out = StringBuffer();
  for (final node in nodes) {
    if (node is TextNode) {
      out.write(node.value);
    } else if (node is CodeSpanNode) {
      out.write(node.value);
    } else if (node is HardBreakNode) {
      out.write('\n');
    } else if (node is SoftBreakNode) {
      out.write(' ');
    } else if (node is EmphasisNode) {
      out.write(_extractPlainText(node.children));
    } else if (node is StrongNode) {
      out.write(_extractPlainText(node.children));
    } else if (node is StrikethroughNode) {
      out.write(_extractPlainText(node.children));
    } else if (node is LinkNode) {
      out.write(_extractPlainText(node.children));
    } else if (node is ImageNode) {
      out.write(node.alt);
    } else if (node is AutolinkNode) {
      out.write(node.destination);
    }
  }
  return out.toString();
}

/// Walks phase-1 blocks, resolving inline content into the final document.
DocumentNode resolveDocument(List<FinalBlock> blocks, LinkRefMap linkRefs) {
  return DocumentNode(_resolveBlocks(blocks, linkRefs));
}

List<BlockNode> _resolveBlocks(List<FinalBlock> blocks, LinkRefMap linkRefs) {
  final out = <BlockNode>[];
  for (final block in blocks) {
    final resolved = _resolveBlock(block, linkRefs);
    if (resolved != null) out.add(resolved);
  }
  return out;
}

BlockNode? _resolveBlock(FinalBlock block, LinkRefMap linkRefs) {
  if (block is HeadingBlock) {
    return HeadingNode(block.level, parseInline(block.rawContent, linkRefs));
  }
  if (block is ParagraphBlock) {
    final table = _tryParseTableBlock(block.rawContent, linkRefs);
    if (table != null) return table;
    return ParagraphNode(parseInline(block.rawContent, linkRefs));
  }
  if (block is CodeBlock) {
    return CodeBlockNode(language: block.language, value: block.value);
  }
  if (block is HtmlBlock) {
    return RawBlockNode(format: 'html', value: block.value);
  }
  if (block is ThematicBreakBlock) {
    return const ThematicBreakNode();
  }
  if (block is BlockquoteBlock) {
    return BlockquoteNode(_resolveBlocks(block.children, linkRefs));
  }
  if (block is ListBlock) {
    final items = <ListChildNode>[];
    for (final item in block.items) {
      final resolved = _resolveListItem(item, linkRefs);
      if (resolved != null) items.add(resolved);
    }
    return ListNode(
        ordered: block.ordered,
        start: block.start,
        tight: block.tight,
        children: items);
  }
  // PROOF (unreachable): ListItemBlock finals only ever nest under List
  // (handled by _resolveListItem), never at resolve positions.
  // coverage:ignore-start
  if (block is ListItemBlock) {
    return ListItemNode(_resolveBlocks(block.children, linkRefs));
  }
  // coverage:ignore-end
  // PROOF (unreachable): every FinalBlock kind is handled above.
  throw StateError('unreachable block kind'); // coverage:ignore-line
}

ListChildNode? _resolveListItem(FinalBlock item, LinkRefMap linkRefs) {
  // PROOF (unreachable): ListBlock items are always ListItemBlock (see above).
  if (item is! ListItemBlock) return null; // coverage:ignore-line
  final children = List<FinalBlock>.of(item.children);
  final checked = _extractTaskItem(children);
  if (checked != null) {
    return TaskItemNode(
        checked: checked, children: _resolveBlocks(children, linkRefs));
  }
  return ListItemNode(_resolveBlocks(children, linkRefs));
}

bool? _extractTaskItem(List<FinalBlock> children) {
  if (children.isEmpty || children.first is! ParagraphBlock) {
    return null;
  }
  final rawContent = (children.first as ParagraphBlock).rawContent;
  final bytes = utf8.encode(rawContent);
  if (bytes.length < 3 || bytes[0] != 0x5B || bytes[2] != 0x5D) {
    return null;
  }
  final bool checked;
  if (bytes[1] == 0x20) {
    checked = false;
  } else if (bytes[1] == 0x78 || bytes[1] == 0x58) {
    checked = true;
  } else {
    return null;
  }
  final rest = rawContent.substring(3);
  if (rest.isNotEmpty && !_isWhiteSpace(rest.runes.first)) return null;
  children[0] = ParagraphBlock(rawContent: _trimStartRt(rest));
  return checked;
}

String _trimStartRt(String s) {
  final runes = s.runes.toList();
  var start = 0;
  while (start < runes.length && _isWhiteSpace(runes[start])) {
    start += 1;
  }
  return String.fromCharCodes(runes.sublist(start));
}

TableNode? _tryParseTableBlock(String raw, LinkRefMap linkRefs) {
  final parsed = _tryParseTable(raw);
  if (parsed == null) return null;
  final rows = <TableRowNode>[
    TableRowNode(isHeader: true, children: [
      for (final cell in _normalizeTableRow(parsed.header, parsed.align.length))
        TableCellNode(parseInline(cell, linkRefs)),
    ]),
  ];
  for (final row in parsed.rows) {
    rows.add(TableRowNode(isHeader: false, children: [
      for (final cell in _normalizeTableRow(row, parsed.align.length))
        TableCellNode(parseInline(cell, linkRefs)),
    ]));
  }
  return TableNode(align: parsed.align, children: rows);
}

final class _ParsedTable {
  const _ParsedTable(
      {required this.align, required this.header, required this.rows});

  final List<TableAlignment?> align;
  final List<String> header;
  final List<List<String>> rows;
}

_ParsedTable? _tryParseTable(String raw) {
  final lines = raw.split('\n');
  if (lines.length < 2) return null;
  final headerCells = _splitTableRow(lines[0]);
  final delimiterCells = _splitTableRow(lines[1]);
  if (headerCells == null || delimiterCells == null) return null;
  // PROOF (unreachable): _splitTableRow returns null or a non-empty list.
  // coverage:ignore-start
  if (headerCells.isEmpty) return null;
  // coverage:ignore-end
  if (headerCells.length != delimiterCells.length) return null;
  final align = <TableAlignment?>[];
  for (final cell in delimiterCells) {
    final trimmed = _trimRt(cell);
    if (utf8.encode(trimmed).length < 3 ||
        !trimmed.runes.every((ch) => ch == 0x3A || ch == 0x2D)) {
      return null;
    }
    final decolonized = trimmed.runes.where((ch) => ch != 0x3A).toList();
    if (decolonized.length < 3 || !decolonized.every((ch) => ch == 0x2D)) {
      return null;
    }
    final left = trimmed.startsWith(':');
    final right = trimmed.endsWith(':');
    align.add(left && right
        ? TableAlignment.center
        : left
            ? TableAlignment.left
            : right
                ? TableAlignment.right
                : null);
  }
  final rows = <List<String>>[];
  for (var i = 2; i < lines.length; i++) {
    if (_trimRt(lines[i]).isEmpty) return null;
    final row = _splitTableRow(lines[i]);
    if (row == null) return null;
    rows.add(row);
  }
  return _ParsedTable(align: align, header: headerCells, rows: rows);
}

List<String>? _splitTableRow(String line) {
  if (!line.contains('|')) return null;
  final stripped = _trimRt(line);
  final hadOuterPipe = stripped.startsWith('|') || stripped.endsWith('|');
  var start = 0;
  var end = line.length;
  // PROOF (first iteration unreachable): paragraph conversion pre-trims
  // leading spaces, so the loop always breaks immediately.
  while (start < end) {
    final c = line.codeUnitAt(start);
    if (c != 0x20 && c != 0x09) break;
    start += 1; // coverage:ignore-line
  }
  while (end > start) {
    final c = line.codeUnitAt(end - 1);
    if (c != 0x20 && c != 0x09) break;
    end -= 1;
  }
  if (start < end && line.startsWith('|', start)) start += 1;
  if (end > start && line.codeUnitAt(end - 1) == 0x7C) end -= 1;
  final cells = <String>[];
  final current = StringBuffer();
  var escaped = false;
  var pipeCount = 0;
  for (final ch in line.substring(start, end).runes) {
    if (escaped) {
      current.writeCharCode(ch);
      escaped = false;
      continue;
    }
    if (ch == 0x5C) {
      current.writeCharCode(ch);
      escaped = true;
      continue;
    }
    if (ch == 0x7C) {
      pipeCount += 1;
      cells.add(_trimRt(current.toString()));
      current.clear();
      continue;
    }
    current.writeCharCode(ch);
  }
  cells.add(_trimRt(current.toString()));
  if (pipeCount == 0 && !hadOuterPipe) return null;
  return cells;
}

List<String> _normalizeTableRow(List<String> cells, int width) {
  final out =
      cells.length > width ? cells.sublist(0, width) : List<String>.of(cells);
  while (out.length < width) {
    out.add('');
  }
  return out;
}
