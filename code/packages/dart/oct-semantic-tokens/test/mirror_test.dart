/// Mirror tests for `coding_adventures_oct_semantic_tokens`: the
/// reference unit tests in `oct-semantic-tokens/src/lib.rs`,
/// ported 1:1.
library;

import 'package:coding_adventures_oct_semantic_tokens/oct_semantic_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('tokens_returns_in_document_order', () {
    final toks = semanticTokens('fn main() { let x: u8 = 42; }');
    var last = (0, 0);
    for (final t in toks) {
      final here = (t.line, t.column);
      expect(here.$1 > last.$1 || (here.$1 == last.$1 && here.$2 >= last.$2),
          isTrue,
          reason: 'out of order: $last -> $here');
      last = here;
    }
  });

  test('classifies_keywords', () {
    final toks = semanticTokens('fn main() { if true { return; } }');
    final keywordCount = toks.where((t) => t.kind == TokenKind.keyword).length;
    // `fn`, `if`, `return` — 3 keywords.
    expect(keywordCount, greaterThanOrEqualTo(3),
        reason: 'expected at least 3 keywords; got $keywordCount: $toks');
  });

  test('classifies_intrinsics', () {
    final toks = semanticTokens('fn t() { out(1, 0); let c: bool = carry(); }');
    // Should have at least 2 Intrinsics (`out`, `carry`).
    final intrinsicCount =
        toks.where((t) => t.kind == TokenKind.intrinsic).length;
    expect(intrinsicCount, greaterThanOrEqualTo(2),
        reason: 'expected at least 2 Intrinsics; got $intrinsicCount: $toks');
  });

  test('classifies_true_false_as_boolean', () {
    final toks = semanticTokens('fn t() -> bool { return true; }');
    expect(toks.any((t) => t.kind == TokenKind.boolean), isTrue,
        reason: 'expected a Boolean for `true`; got $toks');
    final toks2 = semanticTokens('fn t() -> bool { return false; }');
    expect(toks2.any((t) => t.kind == TokenKind.boolean), isTrue,
        reason: 'expected a Boolean for `false`; got $toks2');
  });

  test('classifies_int_hex_bin_literals_as_number', () {
    for (final src in [
      'fn t() { let x: u8 = 42; }',
      'fn t() { let x: u8 = 0xFF; }',
      'fn t() { let x: u8 = 0b1010; }',
    ]) {
      final toks = semanticTokens(src);
      expect(toks.any((t) => t.kind == TokenKind.number), isTrue,
          reason: 'expected a Number in $src; got $toks');
    }
  });

  test('classifies_type_names', () {
    for (final ty in ['u8', 'bool']) {
      final src = 'fn t() { let x: $ty = 1; }';
      final toks = semanticTokens(src);
      expect(toks.any((t) => t.kind == TokenKind.type), isTrue,
          reason: 'expected Type for $ty; got $toks');
    }
  });

  test('classifies_user_name_as_variable', () {
    final toks = semanticTokens('fn main() { let x: u8 = 1; }');
    final vars = toks.where((t) => t.kind == TokenKind.variable).toList();
    // `main` and `x` should both be Variables.
    expect(vars.length, greaterThanOrEqualTo(2),
        reason: 'expected at least 2 Variables; got $vars');
  });

  test('classifies_operators_and_punctuation', () {
    final toks = semanticTokens(
        'fn t() { let x: u8 = 1 + 2; if x == 3 { x = x - 1; } }');
    expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
        reason: 'expected Operator; got $toks');
    expect(toks.any((t) => t.kind == TokenKind.punctuation), isTrue,
        reason: 'expected Punctuation; got $toks');
  });

  test('token_kind_mnemonic_stable', () {
    expect(TokenKind.keyword.mnemonic, 'keyword');
    expect(TokenKind.intrinsic.mnemonic, 'macro');
    expect(TokenKind.boolean.mnemonic, 'boolean');
    expect(TokenKind.number.mnemonic, 'number');
    expect(TokenKind.type.mnemonic, 'type');
    expect(TokenKind.variable.mnemonic, 'variable');
    expect(TokenKind.operator.mnemonic, 'operator');
    expect(TokenKind.punctuation.mnemonic, 'punctuation');
    expect(TokenKind.comment.mnemonic, 'comment');
  });

  test('keyword_and_intrinsic_are_distinct', () {
    final toks = semanticTokens('fn t() { if true { out(1, 0); } }');
    final hasKw = toks.any((t) => t.kind == TokenKind.keyword);
    final hasInt = toks.any((t) => t.kind == TokenKind.intrinsic);
    expect(hasKw && hasInt, isTrue,
        reason:
            'expected both Keyword AND Intrinsic in same program; got $toks');
  });
}
