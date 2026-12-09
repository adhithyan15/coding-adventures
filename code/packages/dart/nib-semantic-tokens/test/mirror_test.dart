/// Mirror tests for `coding_adventures_nib_semantic_tokens`: the
/// reference unit tests in `nib-semantic-tokens/src/lib.rs`,
/// ported 1:1.
library;

import 'package:coding_adventures_nib_semantic_tokens/nib_semantic_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('tokens_returns_in_document_order', () {
    final toks = semanticTokens('fn main() -> u8 { return 42; }');
    var last = (0, 0);
    for (final t in toks) {
      final here = (t.line, t.column);
      expect(here.$1 > last.$1 || (here.$1 == last.$1 && here.$2 >= last.$2),
          isTrue,
          reason: 'out of order: $last -> $here');
      last = here;
    }
  });

  test('classifies_fn_keyword', () {
    final toks = semanticTokens('fn main() {}');
    expect(
        toks.any((t) => t.kind == TokenKind.keyword && t.column == 1), isTrue,
        reason: 'expected `fn` Keyword at col 1; got $toks');
  });

  test('classifies_let_keyword', () {
    final toks = semanticTokens('fn f() { let x: u8 = 7; }');
    // Both `fn` and `let` should be Keywords.
    final kwCount = toks.where((t) => t.kind == TokenKind.keyword).length;
    expect(kwCount, greaterThanOrEqualTo(2),
        reason: 'expected at least 2 Keywords (fn, let); got $kwCount');
  });

  test('classifies_true_false_as_boolean', () {
    final toks = semanticTokens('fn f() -> bool { return true; }');
    expect(toks.any((t) => t.kind == TokenKind.boolean), isTrue,
        reason: 'expected at least one Boolean; got $toks');
    final toks2 = semanticTokens('fn f() -> bool { return false; }');
    expect(toks2.any((t) => t.kind == TokenKind.boolean), isTrue,
        reason: 'expected Boolean for `false`; got $toks2');
  });

  test('classifies_int_and_hex_literals_as_number', () {
    final toks = semanticTokens('fn f() { let x: u8 = 42; }');
    expect(toks.any((t) => t.kind == TokenKind.number), isTrue,
        reason: 'expected a Number; got $toks');
    final toks2 = semanticTokens('fn f() { let x: u8 = 0xFF; }');
    expect(toks2.any((t) => t.kind == TokenKind.number), isTrue,
        reason: 'expected a Number for 0xFF; got $toks2');
  });

  test('classifies_type_names', () {
    // u4, u8, u16, u32, bool should be classified as Type.
    for (final ty in ['u4', 'u8', 'u16', 'u32', 'bool']) {
      final src = 'fn f() { let x: $ty = 1; }';
      final toks = semanticTokens(src);
      expect(toks.any((t) => t.kind == TokenKind.type), isTrue,
          reason: 'expected Type for `$ty`; got $toks');
    }
  });

  test('classifies_user_name_as_variable', () {
    final toks = semanticTokens('fn main() { let x: u8 = 1; }');
    // `main` and `x` should be Variables.
    final vars = toks.where((t) => t.kind == TokenKind.variable).toList();
    expect(vars.length, greaterThanOrEqualTo(2),
        reason: 'expected at least 2 Variables; got $vars');
  });

  test('classifies_operators_and_punctuation', () {
    final toks = semanticTokens('fn f() { let x: u8 = 1 + 2; }');
    expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
        reason: 'expected Operator; got $toks');
    expect(toks.any((t) => t.kind == TokenKind.punctuation), isTrue,
        reason: 'expected Punctuation; got $toks');
  });

  test('token_kind_mnemonic_stable', () {
    expect(TokenKind.keyword.mnemonic, 'keyword');
    expect(TokenKind.boolean.mnemonic, 'boolean');
    expect(TokenKind.number.mnemonic, 'number');
    expect(TokenKind.type.mnemonic, 'type');
    expect(TokenKind.variable.mnemonic, 'variable');
    expect(TokenKind.operator.mnemonic, 'operator');
    expect(TokenKind.punctuation.mnemonic, 'punctuation');
  });
}
