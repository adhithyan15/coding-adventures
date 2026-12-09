/// Edge tests: value semantics, the full classification table
/// (probed against both dep lanes), skipped tokens, positions,
/// and pre-tokenised input.
library;

import 'package:coding_adventures_basic_semantic_tokens/basic_semantic_tokens.dart';
import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

void main() {
  test('value_semantics', () {
    const a = SemanticToken(
        line: 1, column: 1, length: 2, kind: TokenKind.lineNumber);
    const b = SemanticToken(
        line: 1, column: 1, length: 2, kind: TokenKind.lineNumber);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(
        a,
        isNot(const SemanticToken(
            line: 2, column: 1, length: 2, kind: TokenKind.lineNumber)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 2, length: 2, kind: TokenKind.lineNumber)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 1, length: 3, kind: TokenKind.lineNumber)));
    expect(
        a,
        isNot(const SemanticToken(
            line: 1, column: 1, length: 2, kind: TokenKind.number)));
    expect(a, isNot('a token'));
  });

  test('kind_display_is_mnemonic', () {
    expect(TokenKind.lineNumber.toString(), 'label');
    expect(TokenKind.builtinFn.toString(), 'function');
    expect(TokenKind.userFn.toString(), 'function');
  });

  test('all_relational_operators', () {
    for (final op in ['<', '>', '<=', '>=', '<>']) {
      final toks = semanticTokens('10 IF A $op B THEN 20\n');
      expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
          reason: 'expected Operator for `$op`, got $toks');
    }
    // Quirk, verified against the reference lane: bare `=` arrives
    // as type_name "EQ" with TokenType::Name, which matches
    // neither the `Equals` TokenType arm nor any string arm — so
    // the reference skips it, and so do we.
    final toks = semanticTokens('10 IF A = B THEN 20\n');
    expect(toks.any((t) => t.kind == TokenKind.operator), isFalse,
        reason: '`=` must be skipped like the reference, got $toks');
  });

  test('arithmetic_operators', () {
    for (final op in ['+', '-', '*', '/']) {
      final toks = semanticTokens('10 LET A = B $op C\n');
      expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
          reason: 'expected Operator for `$op`, got $toks');
    }
  });

  test('builtin_fn_table', () {
    for (final fn in [
      'SIN',
      'COS',
      'SQR',
      'ABS',
      'INT',
      'RND',
      'LOG',
      'EXP',
      'ATN',
      'TAN',
      'SGN'
    ]) {
      final toks = semanticTokens('10 LET X = $fn(2)\n');
      expect(toks.any((t) => t.kind == TokenKind.builtinFn), isTrue,
          reason: 'expected BuiltinFn for `$fn`, got $toks');
    }
  });

  test('user_fn_table', () {
    for (final fn in ['FNA', 'FNM', 'FNZ9']) {
      final toks = semanticTokens('10 DEF $fn(X) = X\n');
      expect(toks.any((t) => t.kind == TokenKind.userFn), isTrue,
          reason: 'expected UserFn for `$fn`, got $toks');
    }
  });

  test('keyword_table', () {
    for (final kw in [
      'LET',
      'PRINT',
      'INPUT',
      'IF',
      'THEN',
      'GOTO',
      'FOR',
      'TO',
      'STEP',
      'NEXT',
      'END',
      'STOP',
      'REM',
      'READ',
      'DATA',
      'RESTORE',
      'DIM',
      'DEF'
    ]) {
      final toks = semanticTokens('10 $kw\n');
      expect(toks.any((t) => t.kind == TokenKind.keyword), isTrue,
          reason: 'expected Keyword for `$kw`, got $toks');
    }
  });

  test('punctuation_table', () {
    final toks = semanticTokens('10 LET F(A, B) = A;\n');
    expect(toks.any((t) => t.kind == TokenKind.punctuation), isTrue);
    expect(
        semanticTokens('10 PRINT A, B\n')
            .any((t) => t.kind == TokenKind.punctuation),
        isTrue);
    expect(
        semanticTokens('10 PRINT A; B\n')
            .any((t) => t.kind == TokenKind.punctuation),
        isTrue);
  });

  test('strings_keep_quotes_out_of_value', () {
    // The lexer strips the quotes (verified against the Rust dep
    // lane); length counts the payload scalars.
    final toks = semanticTokens('10 PRINT "HELLO"\n');
    final str = toks.firstWhere((t) => t.kind == TokenKind.string);
    expect(str.length, 5);
  });

  test('multibyte_string_length_counts_scalars', () {
    // Via pre-tokenised input (the grammar only accepts ASCII
    // source... or does it? either path is covered).
    final toks = tokensFrom([
      const Token(type: 'STRING', value: 'héllo', line: 1, column: 10),
    ]);
    expect(toks.single.length, 5);
  });

  test('newlines_and_eof_skipped', () {
    expect(semanticTokens(''), isEmpty);
    expect(semanticTokens('\n\n\n'), isEmpty);
  });

  test('positions_and_lengths', () {
    final toks = semanticTokens('10 LET A0 = 42\n');
    final line = toks.firstWhere((t) => t.kind == TokenKind.lineNumber);
    expect((line.line, line.column, line.length), (1, 1, 2));
    final variable = toks.firstWhere((t) => t.kind == TokenKind.variable);
    expect((variable.column, variable.length), (8, 2));
  });

  test('tokens_from_accepts_pre_tokenised_input', () {
    final lexed = tokenizeDartmouthBasic('10 LET A = 1\n');
    final viaStream = tokensFrom(lexed);
    expect(viaStream, semanticTokens('10 LET A = 1\n'));
    expect(tokensFrom([]), isEmpty);
  });

  test('rem_payload_dropped_by_lexer', () {
    // Verified against the Rust dep lane: REM's payload never
    // reaches the classifier (no comment tokens).
    final toks = semanticTokens('10 REM hello world\n');
    expect(toks.any((t) => t.kind == TokenKind.keyword), isTrue);
    expect(toks.length, 2);
  });
}
