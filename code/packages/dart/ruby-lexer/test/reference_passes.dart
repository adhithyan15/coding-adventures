/// The token-fusion passes as they were before #18814, kept verbatim as
/// the oracle for the differential tests.
///
/// Each body below is the pre-#18814 pass, ported from
/// `reference_passes.rs`. They fold tokens by removing one list element
/// per fusion, which shifts the whole tail each time, so they are
/// quadratic. The production passes produce the same stream in one
/// linear compaction; the differential tests prove "the same".
///
/// Test-only: nothing in the shipped package calls this library. The
/// lexeme classifiers are local copies, ported from the reference
/// sources rather than reused from the production file, so the two
/// sides stay independent.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';

/// The pre-#18814 `apply_era_token_fusions`, step for step, calling the
/// reference passes where a pass was rewritten and the production pass
/// where it was not.
void refApplyEraTokenFusions(
    RubyLexer lx, void Function(String, RubyLexer) afterEach) {
  refFuseRangeOps(lx);
  afterEach('fuse_range_ops', lx);
  refFuseRadixIntegers(lx);
  afterEach('fuse_radix_integers', lx);
  refFuseFloatLiterals(lx);
  afterEach('fuse_float_literals', lx);
  refFuseRightShifts(lx);
  afterEach('fuse_right_shifts', lx);
  refFuseCompoundAssigns(lx);
  afterEach('fuse_compound_assigns', lx);
  lx.tagModifierKeywords();
  afterEach('tag_modifier_keywords', lx);
  if (_refEraAtLeast(lx.era, '1.9.1')) {
    refFuseLambdaArrow(lx);
    afterEach('fuse_lambda_arrow', lx);
  }
  if (_refEraAtLeast(lx.era, '2.1')) {
    refFuseNumericSuffixes(lx);
    afterEach('fuse_numeric_suffixes', lx);
  }
  if (_refEraAtLeast(lx.era, '2.3')) {
    refFuseSafeNav(lx);
    afterEach('fuse_safe_nav', lx);
  }
  if (_refEraAtLeast(lx.era, '2.6')) {
    lx.markEndlessRanges();
    afterEach('mark_endless_ranges', lx);
  }
  if (_refEraAtLeast(lx.era, '2.7')) {
    lx.markNumberedBlockParams();
    afterEach('mark_numbered_block_params', lx);
  }
  lx.markStatementEnds();
  afterEach('mark_statement_ends', lx);
}

/// Era comparison for constructible lexers (whose era is always a
/// known table entry, with `''` canonicalized to `'1.8'`).
bool _refEraAtLeast(String era, String min) =>
    eraVersions.indexOf(era) >= eraVersions.indexOf(min);

/// Whitespace flag at [i], defaulting to false past the end.
bool _refGap(List<bool> ws, int i) => i < ws.length ? ws[i] : false;

void refFuseRangeOps(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  // First pass: pairs of adjacent Dots into `..`.
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.dot &&
        b.type == TokenType.dot &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name, value: '..', line: spanLine, column: spanCol);
    }
    i += 1;
  }
  // Second pass: `..` + Dot into `...`.
  i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.name &&
        a.value == '..' &&
        b.type == TokenType.dot &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name, value: '...', line: spanLine, column: spanCol);
    }
    i += 1;
  }
}

void refFuseRadixIntegers(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.number &&
        a.value == '0' &&
        b.type == TokenType.name &&
        _refIsRadixIntegerBody(b.value) &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      final newValue = '0${tokens[i + 1].value}';
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.number,
          value: newValue,
          line: spanLine,
          column: spanCol);
    }
    i += 1;
  }
}

void refFuseFloatLiterals(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  // Step 1: `Int Dot Int` fuses to `Number("X.Y")`.
  var i = 0;
  while (i + 2 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final c = tokens[i + 2];
    final merge = a.type == TokenType.number &&
        _refIsIntegerLexeme(a.value) &&
        b.type == TokenType.dot &&
        c.type == TokenType.number &&
        _refIsIntegerLexeme(c.value) &&
        a.line == b.line &&
        b.line == c.line &&
        !_refGap(ws, i + 1) &&
        !_refGap(ws, i + 2);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      final newValue = '${tokens[i].value}.${tokens[i + 2].value}';
      tokens.removeAt(i + 2);
      ws.removeAt(i + 2);
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.number,
          value: newValue,
          line: spanLine,
          column: spanCol);
      // Don't advance i — a scientific-notation suffix may follow.
    } else {
      i += 1;
    }
  }
  // Step 2: `Number Name(e<digits>)` fuses trailing scientific notation.
  i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.number &&
        b.type == TokenType.name &&
        _refIsUnsignedExponentLexeme(b.value) &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      final newValue = '${tokens[i].value}${tokens[i + 1].value}';
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.number,
          value: newValue,
          line: spanLine,
          column: spanCol);
    } else {
      i += 1;
    }
  }
  // Step 3: `Number Name("e"|"E") (Plus|Minus) Int` fuses the trailing
  // signed exponent.
  i = 0;
  while (i + 3 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final c = tokens[i + 2];
    final d = tokens[i + 3];
    final merge = a.type == TokenType.number &&
        b.type == TokenType.name &&
        (b.value == 'e' || b.value == 'E') &&
        ((c.type == TokenType.plus && c.value == '+') ||
            (c.type == TokenType.minus && c.value == '-')) &&
        d.type == TokenType.number &&
        _refIsIntegerLexeme(d.value) &&
        a.line == b.line &&
        b.line == c.line &&
        c.line == d.line &&
        !_refGap(ws, i + 1) &&
        !_refGap(ws, i + 2) &&
        !_refGap(ws, i + 3);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      final newValue =
          '${tokens[i].value}${tokens[i + 1].value}${tokens[i + 2].value}${tokens[i + 3].value}';
      for (var k = 0; k < 3; k++) {
        tokens.removeAt(i + 1);
        ws.removeAt(i + 1);
      }
      tokens[i] = Token(
          type: TokenType.number,
          value: newValue,
          line: spanLine,
          column: spanCol);
    } else {
      i += 1;
    }
  }
}

void refFuseRightShifts(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    if (!(tokens[i].type == TokenType.name && tokens[i].value == '>')) {
      i += 1;
      continue;
    }
    final a = tokens[i];
    final b = tokens[i + 1];
    final sameLine = a.line == b.line;
    final noWs = !_refGap(ws, i + 1);
    final String? nv;
    if (b.type == TokenType.name && b.value == '>') {
      nv = '>>';
    } else if (b.type == TokenType.name && b.value == '>=') {
      nv = '>>=';
    } else {
      nv = null;
    }
    if (nv != null && sameLine && noWs) {
      final spanLine = a.line;
      final spanCol = a.column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name, value: nv, line: spanLine, column: spanCol);
      // Don't advance — three-`>` sequences partial-fold next round.
      continue;
    }
    i += 1;
  }
}

void refFuseCompoundAssigns(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final String leftLexeme;
    if (a.type == TokenType.plus) {
      leftLexeme = '+';
    } else if (a.type == TokenType.minus) {
      leftLexeme = '-';
    } else if (a.type == TokenType.star) {
      leftLexeme = '*';
    } else if (a.type == TokenType.slash) {
      leftLexeme = '/';
    } else if (a.type == TokenType.name &&
        (a.value == '||' ||
            a.value == '&&' ||
            a.value == '%' ||
            a.value == '**' ||
            a.value == '<<' ||
            a.value == '&' ||
            a.value == '|' ||
            a.value == '^')) {
      leftLexeme = a.value;
    } else {
      i += 1;
      continue;
    }
    final b = tokens[i + 1];
    final merge = b.type == TokenType.equals &&
        tokens[i].line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = tokens[i].line;
      final spanCol = tokens[i].column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name,
          value: '$leftLexeme=',
          line: spanLine,
          column: spanCol);
    } else {
      i += 1;
    }
  }
}

void refFuseLambdaArrow(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.minus &&
        a.value == '-' &&
        b.value == '>' &&
        b.type == TokenType.name &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name, value: '->', line: spanLine, column: spanCol);
    }
    i += 1;
  }
}

void refFuseNumericSuffixes(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.type == TokenType.number &&
        b.type == TokenType.name &&
        (b.value == 'r' || b.value == 'i') &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final suffix = tokens[i + 1].value;
      final spanLine = a.line;
      final spanCol = a.column;
      final newValue = '${tokens[i].value}$suffix';
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.number,
          value: newValue,
          line: spanLine,
          column: spanCol);
    }
    i += 1;
  }
}

void refFuseSafeNav(RubyLexer lx) {
  final tokens = lx.tokens;
  final ws = lx.whitespaceBeforeToken;
  var i = 0;
  while (i + 1 < tokens.length) {
    final a = tokens[i];
    final b = tokens[i + 1];
    final merge = a.value == '&' &&
        a.type == TokenType.name &&
        b.type == TokenType.dot &&
        b.value == '.' &&
        a.line == b.line &&
        !_refGap(ws, i + 1);
    if (merge) {
      final spanLine = a.line;
      final spanCol = a.column;
      tokens.removeAt(i + 1);
      ws.removeAt(i + 1);
      tokens[i] = Token(
          type: TokenType.name, value: '&.', line: spanLine, column: spanCol);
    }
    i += 1;
  }
}

// ---------------------------------------------------------------------------
// Test-local lexeme classifiers, ported from the reference sources.
// ---------------------------------------------------------------------------

bool _refIsIntegerLexeme(String s) {
  if (s.isEmpty) {
    return false;
  }
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (!((c >= 0x30 && c <= 0x39) || c == 0x5F)) {
      return false;
    }
  }
  return true;
}

bool _refIsUnsignedExponentLexeme(String s) {
  if (s.length < 2) {
    return false;
  }
  final first = s.codeUnitAt(0);
  if (first != 0x65 && first != 0x45) {
    return false;
  }
  var sawDigit = false;
  for (var i = 1; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c >= 0x30 && c <= 0x39) {
      sawDigit = true;
    } else if (c != 0x5F) {
      return false;
    }
  }
  return sawDigit;
}

bool _refIsRadixIntegerBody(String s) {
  if (s.isEmpty) {
    return false;
  }
  final prefix = s.codeUnitAt(0);
  final bool Function(int) digit;
  switch (prefix) {
    case 0x78:
    case 0x58:
      digit = (c) =>
          (c >= 0x30 && c <= 0x39) ||
          (c >= 0x61 && c <= 0x66) ||
          (c >= 0x41 && c <= 0x46);
    case 0x62:
    case 0x42:
      digit = (c) => c == 0x30 || c == 0x31;
    case 0x6F:
    case 0x4F:
      digit = (c) => c >= 0x30 && c <= 0x37;
    case 0x64:
    case 0x44:
      digit = (c) => c >= 0x30 && c <= 0x39;
    default:
      return false;
  }
  var sawDigit = false;
  for (var i = 1; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (digit(c)) {
      sawDigit = true;
    } else if (c != 0x5F) {
      return false;
    }
  }
  return sawDigit;
}
