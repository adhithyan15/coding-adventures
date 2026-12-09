/// Edge tests: value semantics, the full classification table
/// (probed against both dep lanes), skipped tokens, positions,
/// and pre-tokenised input.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_oct_lexer/oct_lexer.dart';
import 'package:coding_adventures_oct_semantic_tokens/oct_semantic_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('value_semantics', () {
    const a =
        SemanticToken(line: 1, column: 1, length: 2, kind: TokenKind.keyword);
    const b =
        SemanticToken(line: 1, column: 1, length: 2, kind: TokenKind.keyword);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(
        a,
        isNot(const SemanticToken(
            line: 2, column: 1, length: 2, kind: TokenKind.keyword)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 2, length: 2, kind: TokenKind.keyword)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 1, length: 3, kind: TokenKind.keyword)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 1, length: 2, kind: TokenKind.variable)));
    expect(a, isNot('a token'));
  });

  test('kind_display_is_mnemonic', () {
    expect(TokenKind.keyword.toString(), 'keyword');
    expect(TokenKind.intrinsic.toString(), 'macro');
    expect(TokenKind.comment.toString(), 'comment');
  });

  test('all_nine_keywords', () {
    for (final kw in [
      'fn',
      'let',
      'static',
      'if',
      'else',
      'while',
      'loop',
      'break',
      'return'
    ]) {
      expect(semanticTokens(kw).single.kind, TokenKind.keyword,
          reason: 'expected Keyword for `$kw`');
    }
  });

  test('all_ten_intrinsics', () {
    for (final intrinsic in [
      'in',
      'out',
      'adc',
      'sbb',
      'rlc',
      'rrc',
      'ral',
      'rar',
      'carry',
      'parity'
    ]) {
      expect(semanticTokens(intrinsic).single.kind, TokenKind.intrinsic,
          reason: 'expected Intrinsic for `$intrinsic`');
    }
  });

  test('compound_operators_classified_unlike_nib', () {
    // Oct's table names EQ_EQ/NEQ/LEQ/GEQ as operators — the Nib
    // sibling skips them. Verified against the Rust dep lane.
    for (final op in ['==', '!=', '<=', '>=']) {
      final toks = semanticTokens('a $op b');
      expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
          reason: 'expected Operator for `$op`, got $toks');
    }
  });

  test('bitwise_operators_classified', () {
    for (final op in ['&', '|', '^', '~']) {
      final toks = semanticTokens('a $op b');
      expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
          reason: 'expected Operator for `$op`, got $toks');
    }
    expect(semanticTokens('~a').first.kind, TokenKind.operator);
  });

  test('logical_operators_classified', () {
    for (final op in ['&&', '||']) {
      final toks = semanticTokens('a $op b');
      expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
          reason: 'expected Operator for `$op`, got $toks');
    }
  });

  test('star_slash_rejected_by_oct_grammar', () {
    // The oct lexer has no `*` or `/` tokens (verified against
    // the Rust dep lane); sources using them fail to lex.
    expect(() => semanticTokens('a * b'), throwsA(anything));
    expect(() => semanticTokens('a / b'), throwsA(anything));
  });

  test('line_comments_skipped_as_trivia', () {
    // The oct lexer skips `//` comments (verified: no
    // LINE_COMMENT token reaches the classifier through
    // semanticTokens).
    expect(semanticTokens('fn f() {} // trailing'), isNotEmpty);
    expect(
        semanticTokens('fn f() {} // trailing')
            .any((t) => t.kind == TokenKind.comment),
        isFalse);
  });

  test('whitespace_skipped_via_pre_tokenised_input', () {
    // The lexer skips whitespace (never emits it), so this arm is
    // reachable only through tokensFrom with a hand-built token.
    expect(
        tokensFrom([
          const Token(type: 'WHITESPACE', value: ' ', line: 1, column: 1),
        ]),
        isEmpty);
  });

  test('line_comment_classifies_via_pre_tokenised_input', () {
    // The Comment arm is reachable through tokensFrom with a
    // hand-built LINE_COMMENT token.
    final toks = tokensFrom([
      const Token(type: 'LINE_COMMENT', value: '// hi', line: 1, column: 1),
    ]);
    expect(toks.single.kind, TokenKind.comment);
    expect(toks.single.length, 5);
  });

  test('punctuation_table', () {
    for (final p in [',', ';', ':', '(', ')', '{', '}']) {
      expect(semanticTokens('a$p').any((t) => t.kind == TokenKind.punctuation),
          isTrue,
          reason: 'expected Punctuation for `$p`');
    }
  });

  test('arrow_is_punctuation', () {
    expect(
        semanticTokens('fn f() -> u8 {}')
            .any((t) => t.kind == TokenKind.punctuation && t.length == 2),
        isTrue);
  });

  test('eof_and_whitespace_skipped', () {
    expect(semanticTokens(''), isEmpty);
    expect(semanticTokens('   \n\t  '), isEmpty);
  });

  test('positions_and_lengths', () {
    final toks = semanticTokens('let xy = 0b1010;');
    final letTok = toks.firstWhere((t) => t.kind == TokenKind.keyword);
    expect((letTok.line, letTok.column, letTok.length), (1, 1, 3));
    final numTok = toks.firstWhere((t) => t.kind == TokenKind.number);
    expect(numTok.length, 6);
  });

  test('tokens_from_accepts_pre_tokenised_input', () {
    final lexed = tokenizeOct('fn f() { let x = 1; }');
    final viaStream = tokensFrom(lexed);
    expect(viaStream, semanticTokens('fn f() { let x = 1; }'));
    expect(tokensFrom([]), isEmpty);
  });

  test('u16_u32_are_variables_in_oct', () {
    // Oct V1 types are only u8/bool (unlike Nib's five).
    final toks = semanticTokens('fn f(u16: u8, u32: u8) {}');
    final types = toks.where((t) => t.kind == TokenKind.type).toList();
    expect(types.length, 2);
    expect(toks.where((t) => t.kind == TokenKind.variable).length,
        greaterThanOrEqualTo(2));
  });

  test('for_const_are_not_oct_keywords', () {
    // Nib keywords absent from Oct: `for` and `const`... wait,
    // `const` IS absent but `for` is too. Both lex as NAMEs here
    // (or fail); either way never Keyword.
    for (final word in ['for', 'const']) {
      final toks = semanticTokens(word);
      expect(toks.any((t) => t.kind == TokenKind.keyword), isFalse,
          reason: '`$word` must not be an Oct Keyword, got $toks');
    }
  });
}
