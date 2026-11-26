/// Tokeniser for the DOT graph description language.
///
/// DOT is Graphviz's text format for describing graphs:
///
/// ```dot
/// digraph G {
///     A -> B [label = "edge"]
///     B -> C
/// }
/// ```
///
/// The lexer transforms a source string into a flat [List] of [DotToken].
/// Whitespace, line comments (`// …`), and block comments (`/* … */`) are
/// consumed and discarded — they never appear in the output stream.
///
/// ## Token stream example
///
/// ```text
/// "digraph G { A -> B }"
///
/// Digraph   value=""   line=1 col=1
/// Id        value="G"  line=1 col=9
/// LBrace    value=""   line=1 col=11
/// Id        value="A"  line=1 col=13
/// Arrow     value=""   line=1 col=15
/// Id        value="B"  line=1 col=18
/// RBrace    value=""   line=1 col=20
/// Eof       value=""   line=1 col=21
/// ```
///
/// ## ID flavours
///
/// DOT has four syntactic flavours for identifiers, all collapsed into
/// [DotTokenKind.id]:
///
/// | Flavour        | Example         |
/// |----------------|-----------------|
/// | Unquoted       | `foo`, `_bar`   |
/// | Numeral        | `3.14`, `-42`   |
/// | Double-quoted  | `"hello world"` |
/// | HTML           | `<b>text</b>`   |
///
/// Quoted strings are stripped of their delimiters and `\"` / `\\` escapes
/// are unescaped before being stored in [DotToken.value].
///
/// Like the reference, this lexer scans the UTF-8 *bytes* of the source:
/// columns count bytes (a multi-byte character advances the column by its
/// UTF-8 length), and non-ASCII bytes land in identifier values one
/// Latin-1 character per byte.
library;

import 'dart:convert';

const String dotLexerVersion = '0.1.0';

// ============================================================================
// DotTokenKind
// ============================================================================

/// The category of a single lexed token.
///
/// Keywords are case-insensitive in DOT (`GRAPH`, `Graph`, `graph` are the
/// same). They are always stored lowercase here for easy comparison.
enum DotTokenKind {
  // ── Keywords ──
  /// `strict` — makes graph edge uniqueness strict (at most one edge per pair).
  strict,

  /// `graph` — declares an undirected graph.
  graph,

  /// `digraph` — declares a directed graph.
  digraph,

  /// `node` — used in `node [shape=box]` attribute statements.
  node,

  /// `edge` — used in `edge [color=red]` attribute statements.
  edge,

  /// `subgraph` — names a cluster subgraph.
  subgraph,

  // ── Punctuation ──
  /// `{`
  lBrace,

  /// `}`
  rBrace,

  /// `[`
  lBracket,

  /// `]`
  rBracket,

  /// `=`
  equals,

  /// `;`
  semicolon,

  /// `,`
  comma,

  /// `:`
  colon,

  // ── Edge operators ──
  /// `->` (directed edge operator; only valid inside `digraph`)
  arrow,

  /// `--` (undirected edge operator; only valid inside `graph`)
  dashDash,

  // ── Identifier ──
  /// Any DOT identifier: unquoted word, numeral, quoted string, or HTML
  /// string. The `value` field holds the resolved text (quotes stripped,
  /// escapes unescaped).
  id,

  // ── Sentinel ──
  /// End-of-input marker. Always the last token in the stream.
  eof,
}

// ============================================================================
// DotToken
// ============================================================================

/// A single token produced by the lexer.
final class DotToken {
  const DotToken({
    required this.kind,
    required this.value,
    required this.line,
    required this.col,
  });

  final DotTokenKind kind;

  /// Resolved text value.
  ///
  /// - For keywords and punctuation: empty string (the kind is enough).
  /// - For [DotTokenKind.id]: the identifier text (quotes/angles stripped,
  ///   escapes resolved).
  /// - For [DotTokenKind.eof]: empty string.
  final String value;

  /// 1-based line number of the first character.
  final int line;

  /// 1-based column number of the first character.
  final int col;

  @override
  bool operator ==(Object other) =>
      other is DotToken &&
      other.kind == kind &&
      other.value == value &&
      other.line == line &&
      other.col == col;

  @override
  int get hashCode => Object.hash(kind, value, line, col);

  @override
  String toString() =>
      'DotToken(kind: $kind, value: $value, line: $line, col: $col)';
}

// ============================================================================
// DotLexError
// ============================================================================

/// A non-fatal lexical error.
///
/// The lexer continues after an error by skipping the offending character.
/// This lets us report multiple errors in a single pass.
final class DotLexError {
  const DotLexError({
    required this.message,
    required this.line,
    required this.col,
  });

  final String message;
  final int line;
  final int col;

  @override
  bool operator ==(Object other) =>
      other is DotLexError &&
      other.message == message &&
      other.line == line &&
      other.col == col;

  @override
  int get hashCode => Object.hash(message, line, col);

  @override
  String toString() => 'DotLexError($message at $line:$col)';
}

// ============================================================================
// DotLexResult
// ============================================================================

/// The complete result of tokenising a DOT source string.
final class DotLexResult {
  const DotLexResult({required this.tokens, required this.errors});

  final List<DotToken> tokens;
  final List<DotLexError> errors;
}

// ============================================================================
// _Lexer — internal state machine
// ============================================================================

class _Lexer {
  _Lexer(String source)
      : _bytes = utf8.encode(source),
        _pos = 0,
        _line = 1,
        _col = 1,
        tokens = [],
        errors = [];

  final List<int> _bytes;
  int _pos;
  int _line;
  int _col;
  final List<DotToken> tokens;
  final List<DotLexError> errors;

  // ── Character navigation ──

  int? _peek() => _pos < _bytes.length ? _bytes[_pos] : null;

  int? _peek2() => _pos + 1 < _bytes.length ? _bytes[_pos + 1] : null;

  int? _advance() {
    if (_pos >= _bytes.length) return null;
    final ch = _bytes[_pos];
    _pos += 1;
    if (ch == 0x0A /* \n */) {
      _line += 1;
      _col = 1;
    } else {
      _col += 1;
    }
    return ch;
  }

  bool _atEnd() => _pos >= _bytes.length;

  // ── Token emission ──

  void _emit(DotTokenKind kind, String value, int line, int col) {
    tokens.add(DotToken(kind: kind, value: value, line: line, col: col));
  }

  void _error(String message) {
    errors.add(DotLexError(message: message, line: _line, col: _col));
  }

  // ── Skip whitespace and comments ──

  void _skipWhitespaceAndComments() {
    while (true) {
      // Skip whitespace characters.
      while (true) {
        final ch = _peek();
        if (ch == 0x20 /* space */ ||
            ch == 0x09 /* \t */ ||
            ch == 0x0D /* \r */ ||
            ch == 0x0A /* \n */) {
          _advance();
        } else {
          break;
        }
      }

      // Skip line comments: // ...
      if (_peek() == 0x2F /* / */ && _peek2() == 0x2F /* / */) {
        _advance();
        _advance();
        while (true) {
          final ch = _advance();
          if (ch == null || ch == 0x0A /* \n */) break;
        }
        continue;
      }

      // Skip block comments: /* ... */
      if (_peek() == 0x2F /* / */ && _peek2() == 0x2A /* * */) {
        _advance();
        _advance();
        while (true) {
          if (_atEnd()) {
            _error('unterminated block comment');
            break;
          }
          if (_peek() == 0x2A /* * */ && _peek2() == 0x2F /* / */) {
            _advance();
            _advance();
            break;
          }
          _advance();
        }
        continue;
      }

      // No more whitespace or comments to skip.
      break;
    }
  }

  // ── Scan a quoted string: "..." ──

  String _scanQuotedString(int startLine, int startCol) {
    // Opening `"` has already been consumed by the caller.
    final buf = StringBuffer();
    while (true) {
      final ch = _advance();
      if (ch == null) {
        errors.add(DotLexError(
          message: 'unterminated string literal',
          line: startLine,
          col: startCol,
        ));
        break;
      }
      if (ch == 0x22 /* " */) break;
      if (ch == 0x5C /* \ */) {
        // Escape sequence: only \" and \\ are handled; others pass through.
        final esc = _advance();
        if (esc == 0x22 /* " */) {
          buf.write('"');
        } else if (esc == 0x5C /* \ */) {
          buf.write(r'\');
        } else if (esc == 0x6E /* n */) {
          buf.write('\n');
        } else if (esc == 0x74 /* t */) {
          buf.write('\t');
        } else if (esc != null) {
          buf.write('\\');
          buf.writeCharCode(esc);
        } else {
          errors.add(DotLexError(
            message: 'unexpected end of input in string escape',
            line: _line,
            col: _col,
          ));
          break;
        }
      } else {
        buf.writeCharCode(ch);
      }
    }
    return buf.toString();
  }

  // ── Scan an HTML string: <...> with balanced nesting ──

  String _scanHtmlString(int startLine, int startCol) {
    // Opening `<` has already been consumed.
    final buf = StringBuffer();
    var depth = 1;
    while (true) {
      final ch = _advance();
      if (ch == null) {
        errors.add(DotLexError(
          message: 'unterminated HTML string',
          line: startLine,
          col: startCol,
        ));
        break;
      }
      if (ch == 0x3C /* < */) {
        depth += 1;
        buf.write('<');
      } else if (ch == 0x3E /* > */) {
        depth -= 1;
        if (depth == 0) break;
        buf.write('>');
      } else {
        buf.writeCharCode(ch);
      }
    }
    return buf.toString();
  }

  // ── Scan an unquoted identifier ──

  String _scanUnquotedId(int first) {
    // `first` is the character that opened the identifier (already consumed).
    final buf = StringBuffer()..writeCharCode(first);
    while (true) {
      final ch = _peek();
      if (ch == null) break;
      final isAlphanumeric = (ch >= 0x30 && ch <= 0x39) ||
          (ch >= 0x41 && ch <= 0x5A) ||
          (ch >= 0x61 && ch <= 0x7A);
      if (isAlphanumeric || ch == 0x5F /* _ */ || ch >= 0x80) {
        _advance();
        buf.writeCharCode(ch);
      } else {
        break;
      }
    }
    return buf.toString();
  }

  // ── Scan a numeral: -?(\.[0-9]+|[0-9]+(\.[0-9]*)?) ──

  String _scanNumeral(int first) {
    // `first` is already consumed.
    final buf = StringBuffer()..writeCharCode(first);

    // Consume digits before the decimal point.
    while (true) {
      final ch = _peek();
      if (ch != null && ch >= 0x30 && ch <= 0x39) {
        _advance();
        buf.writeCharCode(ch);
      } else {
        break;
      }
    }

    // Consume optional decimal part.
    if (_peek() == 0x2E /* . */) {
      _advance();
      buf.write('.');
      while (true) {
        final ch = _peek();
        if (ch != null && ch >= 0x30 && ch <= 0x39) {
          _advance();
          buf.writeCharCode(ch);
        } else {
          break;
        }
      }
    }

    return buf.toString();
  }

  // ── Map an unquoted word to a keyword kind (or Id if not a keyword) ──

  static DotTokenKind _keywordOrId(String word) {
    // ASCII-only lowercase, mirroring `to_ascii_lowercase`.
    final buf = StringBuffer();
    for (var i = 0; i < word.length; i++) {
      final c = word.codeUnitAt(i);
      buf.writeCharCode(c >= 0x41 && c <= 0x5A ? c + 0x20 : c);
    }
    switch (buf.toString()) {
      case 'strict':
        return DotTokenKind.strict;
      case 'graph':
        return DotTokenKind.graph;
      case 'digraph':
        return DotTokenKind.digraph;
      case 'node':
        return DotTokenKind.node;
      case 'edge':
        return DotTokenKind.edge;
      case 'subgraph':
        return DotTokenKind.subgraph;
      default:
        return DotTokenKind.id;
    }
  }

  // ── Main scan loop ──

  void scanAll() {
    while (true) {
      _skipWhitespaceAndComments();

      if (_atEnd()) {
        _emit(DotTokenKind.eof, '', _line, _col);
        break;
      }

      final line = _line;
      final col = _col;
      final ch = _advance()!;

      bool isDigit(int? c) => c != null && c >= 0x30 && c <= 0x39;
      bool isAlpha(int c) =>
          (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A);

      if (ch == 0x7B /* { */) {
        _emit(DotTokenKind.lBrace, '', line, col);
      } else if (ch == 0x7D /* } */) {
        _emit(DotTokenKind.rBrace, '', line, col);
      } else if (ch == 0x5B /* [ */) {
        _emit(DotTokenKind.lBracket, '', line, col);
      } else if (ch == 0x5D /* ] */) {
        _emit(DotTokenKind.rBracket, '', line, col);
      } else if (ch == 0x3D /* = */) {
        _emit(DotTokenKind.equals, '', line, col);
      } else if (ch == 0x3B /* ; */) {
        _emit(DotTokenKind.semicolon, '', line, col);
      } else if (ch == 0x2C /* , */) {
        _emit(DotTokenKind.comma, '', line, col);
      } else if (ch == 0x3A /* : */) {
        _emit(DotTokenKind.colon, '', line, col);
      } else if (ch == 0x2D /* - */ && _peek() == 0x3E /* > */) {
        // `->` (directed edge)
        _advance();
        _emit(DotTokenKind.arrow, '', line, col);
      } else if (ch == 0x2D /* - */ && _peek() == 0x2D /* - */) {
        // `--` (undirected edge)
        _advance();
        _emit(DotTokenKind.dashDash, '', line, col);
      } else if (ch == 0x2D /* - */ &&
          (isDigit(_peek()) || _peek() == 0x2E /* . */)) {
        // Numeral starting with `-` (must be followed by a digit or `.`)
        final s = _scanNumeral(ch);
        _emit(DotTokenKind.id, s, line, col);
      } else if (ch == 0x2E /* . */ && isDigit(_peek())) {
        // Numeral starting with `.`
        final s = _scanNumeral(ch);
        _emit(DotTokenKind.id, s, line, col);
      } else if (ch >= 0x30 && ch <= 0x39) {
        // Numeral starting with a digit
        final s = _scanNumeral(ch);
        _emit(DotTokenKind.id, s, line, col);
      } else if (ch == 0x22 /* " */) {
        // Quoted string
        final s = _scanQuotedString(line, col);
        _emit(DotTokenKind.id, s, line, col);
      } else if (ch == 0x3C /* < */) {
        // HTML string
        final s = _scanHtmlString(line, col);
        _emit(DotTokenKind.id, s, line, col);
      } else if (isAlpha(ch) || ch == 0x5F /* _ */ || ch >= 0x80) {
        // Unquoted identifier or keyword
        final word = _scanUnquotedId(ch);
        final kind = _keywordOrId(word);
        // For keywords the value is empty; for Id it carries the text.
        final value = kind == DotTokenKind.id ? word : '';
        _emit(kind, value, line, col);
      } else {
        _error("unexpected character '${String.fromCharCode(ch)}' "
            '(0x${ch.toRadixString(16).padLeft(2, '0')})');
      }
    }
  }
}

// ============================================================================
// Public API
// ============================================================================

/// Tokenise a DOT source string.
///
/// Returns all tokens including the final [DotTokenKind.eof] sentinel.
/// Errors are collected rather than aborting — a partial token stream is
/// still returned alongside any errors.
///
/// # Example
///
/// ```dart
/// import 'package:coding_adventures_dot_lexer/dot_lexer.dart';
///
/// final result = tokenise('digraph G { A -> B }');
/// assert(result.errors.isEmpty);
/// assert(result.tokens[0].kind == DotTokenKind.digraph);
/// ```
DotLexResult tokenise(String source) {
  final lexer = _Lexer(source);
  lexer.scanAll();
  return DotLexResult(tokens: lexer.tokens, errors: lexer.errors);
}
