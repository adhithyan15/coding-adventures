/// Mirror tests for `coding_adventures_basic_semantic_tokens`:
/// the reference unit tests in
/// `basic-semantic-tokens/src/lib.rs`, ported 1:1.
library;

import 'package:coding_adventures_basic_semantic_tokens/basic_semantic_tokens.dart';
import 'package:test/test.dart';

List<(int, int, TokenKind)> triples(String source) =>
    [for (final t in semanticTokens(source)) (t.line, t.column, t.kind)];

void main() {
  test('tokens_returns_in_document_order', () {
    // A 2-line program — line 1's tokens should all precede
    // line 2's tokens in the output.
    final toks = semanticTokens('10 PRINT 42\n20 END\n');
    final lines = [for (final t in toks) t.line];
    // Strict-monotonic-non-decreasing in line.
    for (var i = 0; i + 1 < lines.length; i++) {
      expect(lines[i] <= lines[i + 1], isTrue, reason: 'out of order: $lines');
    }
  });

  test('classifies_line_number_and_keyword', () {
    final toks = semanticTokens('10 END\n');
    expect(toks.any((t) => t.kind == TokenKind.lineNumber && t.column == 1),
        isTrue,
        reason: 'expected LineNumber at col 1; got $toks');
    expect(toks.any((t) => t.kind == TokenKind.keyword), isTrue,
        reason: 'expected at least one Keyword; got $toks');
  });

  test('classifies_string_literal', () {
    // BASIC `PRINT "HELLO"` should produce a String token.
    final toks = semanticTokens('10 PRINT "HELLO"\n');
    expect(toks.any((t) => t.kind == TokenKind.string), isTrue,
        reason: 'expected a String token; got $toks');
  });

  test('classifies_variable_and_number', () {
    final toks = semanticTokens('10 LET A = 42\n');
    expect(toks.any((t) => t.kind == TokenKind.variable), isTrue,
        reason: 'expected a Variable token; got $toks');
    // `42` should be classified as Number (not LineNumber — that's
    // only the leading `10`).
    expect(toks.any((t) => t.kind == TokenKind.number), isTrue,
        reason: 'expected at least one Number after LET A =; got $toks');
  });

  test('classifies_builtin_fn', () {
    // SQR is a built-in function in the BASIC lexer's
    // BUILTIN_FN list.
    final toks = semanticTokens('10 LET X = SQR(2)\n');
    expect(toks.any((t) => t.kind == TokenKind.builtinFn), isTrue,
        reason: 'expected a BuiltinFn token for SQR; got $toks');
  });

  test('classifies_operator', () {
    final toks = semanticTokens('10 LET A = 1 + 2\n');
    expect(toks.any((t) => t.kind == TokenKind.operator), isTrue,
        reason: 'expected an Operator token for `+`; got $toks');
  });

  test('empty_source_returns_empty_vec', () {
    // An empty source still produces an EOF token from the
    // lexer, but EOF is filtered out of semantic tokens.
    final toks = semanticTokens('');
    expect(toks.every((t) => t.kind != TokenKind.lineNumber), isTrue,
        reason: 'empty input should not yield LineNumber tokens; got $toks');
  });

  test('token_kind_mnemonic_stable', () {
    // Document the LSP-aligned mnemonics so theme authors can
    // rely on them.
    expect(TokenKind.keyword.mnemonic, 'keyword');
    expect(TokenKind.number.mnemonic, 'number');
    expect(TokenKind.string.mnemonic, 'string');
    expect(TokenKind.variable.mnemonic, 'variable');
    expect(TokenKind.builtinFn.mnemonic, 'function');
    expect(TokenKind.operator.mnemonic, 'operator');
    expect(TokenKind.lineNumber.mnemonic, 'label');
    expect(TokenKind.punctuation.mnemonic, 'punctuation');
  });

  test('document_order_within_a_line', () {
    final toks = semanticTokens('10 LET A = 1 + 2\n');
    var last = (0, 0);
    for (final t in toks) {
      final here = (t.line, t.column);
      expect(here.$1 > last.$1 || (here.$1 == last.$1 && here.$2 >= last.$2),
          isTrue,
          reason: 'out of order: $last -> $here in $toks');
      last = here;
    }
    // And triples helper works.
    final trips = triples('10 LET A = 1\n');
    expect(trips.any((trip) => trip.$3 == TokenKind.lineNumber), isTrue);
  });
}
