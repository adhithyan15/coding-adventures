/// Edge tests: value semantics, the full classification table
/// (probed against both dep lanes), skipped tokens, positions,
/// and pre-tokenised input.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_nib_lexer/nib_lexer.dart';
import 'package:coding_adventures_nib_semantic_tokens/nib_semantic_tokens.dart';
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
    expect(TokenKind.punctuation.toString(), 'punctuation');
  });

  test('all_ten_keywords', () {
    for (final kw in [
      'fn',
      'let',
      'static',
      'const',
      'return',
      'for',
      'while',
      'in',
      'if',
      'else'
    ]) {
      expect(semanticTokens(kw).single.kind, TokenKind.keyword,
          reason: 'expected Keyword for `$kw`');
    }
  });

  test('every_operator_spelling', () {
    // Single-char operators via the TokenType-level arms, `=` via
    // the EQ arm, `<`/`>` via LT/GT.
    final cases = {
      '+': TokenKind.operator,
      '-': TokenKind.operator,
      '*': TokenKind.operator,
      '/': TokenKind.operator,
      '=': TokenKind.operator,
      '<': TokenKind.operator,
      '>': TokenKind.operator,
      '!': TokenKind.operator,
    };
    for (final entry in cases.entries) {
      expect(
          semanticTokens('a ${entry.key} b')
              .where((t) => t.kind == TokenKind.operator),
          isNotEmpty,
          reason: 'expected Operator for `${entry.key}`');
    }
  });

  test('compound_comparison_operators_skipped_like_reference', () {
    // The reference's LE/GE/NE arms match no grammar name, so
    // `==`, `!=`, `<=`, `>=` (EQ_EQ/NEQ/LEQ/GEQ) are skipped —
    // verified against the Rust dep lane.
    for (final op in ['==', '!=', '<=', '>=']) {
      final toks = semanticTokens('a $op b');
      expect(toks.any((t) => t.kind == TokenKind.operator), isFalse,
          reason: '`$op` must be skipped, got $toks');
    }
  });

  test('extended_operators_skipped_like_reference', () {
    for (final op in ['&&', '||', '+%', '+?', '..']) {
      final toks = semanticTokens('a $op b');
      expect(toks.where((t) => t.kind == TokenKind.operator), isEmpty,
          reason: '`$op` must be skipped, got $toks');
    }
  });

  test('punctuation_table', () {
    final toks = semanticTokens('fn f(a, b) { x: y; }');
    expect(toks.any((t) => t.kind == TokenKind.punctuation), isTrue);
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
    final toks = semanticTokens('let xy = 0xFF;');
    final letTok = toks.firstWhere((t) => t.kind == TokenKind.keyword);
    expect((letTok.line, letTok.column, letTok.length), (1, 1, 3));
    final numTok = toks.firstWhere((t) => t.kind == TokenKind.number);
    expect(numTok.length, 4);
  });

  test('multibyte_length_counts_scalars', () {
    // `chars().count()` on the reference side; runes here. The
    // nib lexer itself rejects non-ASCII, so this arrives via
    // pre-tokenised input.
    final toks = tokensFrom([
      const Token(type: 'NAME', value: 'h\u00E9llo', line: 1, column: 4),
    ]);
    expect(toks.single.length, 5);
  });

  test('tokens_from_accepts_pre_tokenised_input', () {
    final lexed = tokenizeNib('fn f() { let x = 1; }');
    final viaStream = tokensFrom(lexed);
    expect(viaStream, semanticTokens('fn f() { let x = 1; }'));
    expect(tokensFrom([]), isEmpty);
  });

  test('types_not_confused_with_prefix_names', () {
    // `u800` / `boolx` are variables, not types.
    final toks = semanticTokens('fn f(u800: u8, boolx: bool) {}');
    final vars = toks.where((t) => t.kind == TokenKind.variable).toList();
    expect(vars.length, greaterThanOrEqualTo(2));
  });

  test('true_false_prefix_names_are_variables', () {
    final toks = semanticTokens('fn f(truex: u8, falsey: u8) {}');
    expect(toks.any((t) => t.kind == TokenKind.boolean), isFalse);
  });
}
