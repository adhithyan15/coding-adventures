/// Mirrors of the reference `ruby-lexer` unit suite: compound assigns
/// (Phase 6p), right shifts (Phase 8a-2), `%r`/`%s`/`%x` (Phase 4n),
/// and modifier re-tagging (Phase 6q).
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

/// String-token values of [toks] starting with [prefix], in order.
List<String> percentValues(List<Token> toks, String prefix) => [
      for (final t in toks)
        if (t.type == TokenType.string && t.value.startsWith(prefix)) t.value,
    ];

bool hasToken(List<Token> toks, String type, String value) =>
    toks.any((t) => t.type == type && t.value == value);

void main() {
  group('phase 6p compound assigns', () {
    test('compound assign arithmetic ops fuse into single token', () {
      for (final entry in [
        ('x += 1', '+='),
        ('x -= 1', '-='),
        ('x *= 1', '*='),
        ('x /= 1', '/='),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '1.8');
        expect(hasToken(toks, TokenType.name, entry.$2), isTrue,
            reason: 'expected ${entry.$2} token in `${entry.$1}`, got $toks');
      }
    });

    test('compound assign logical ops fuse into single token', () {
      for (final entry in [('x ||= 1', '||='), ('x &&= 1', '&&=')]) {
        final toks = tokenizeRubyForVersion(entry.$1, '1.8');
        expect(hasToken(toks, TokenType.name, entry.$2), isTrue,
            reason: 'expected ${entry.$2} token in `${entry.$1}`, got $toks');
      }
    });

    test('compound assign does not fuse with whitespace gap', () {
      final toks = tokenizeRubyForVersion('x + = 1', '1.8');
      expect(hasToken(toks, TokenType.name, '+='), isFalse,
          reason: 'spaced `x + = 1` should NOT fuse, got $toks');
      expect(hasToken(toks, TokenType.plus, '+'), isTrue,
          reason: 'expected separate Plus + Equals, got $toks');
      expect(hasToken(toks, TokenType.equals, '='), isTrue,
          reason: 'expected separate Plus + Equals, got $toks');
    });
  });

  group('phase 8a-2 right shifts', () {
    test('right shift compound assign fuses into single token', () {
      final toks = tokenizeRubyForVersion('x >>= 5', '1.8');
      expect(hasToken(toks, TokenType.name, '>>='), isTrue,
          reason: 'expected `>>=` Name token after fusion, got $toks');
      expect(hasToken(toks, TokenType.name, '>='), isFalse,
          reason: 'expected no orphan `>=` after `>>=` fusion, got $toks');
    });

    test('right shift binary operator fuses into single token', () {
      final toks = tokenizeRubyForVersion('5 >> 3', '1.8');
      final shiftCount =
          toks.where((t) => t.type == TokenType.name && t.value == '>>').length;
      final bareGtCount =
          toks.where((t) => t.type == TokenType.name && t.value == '>').length;
      expect(shiftCount, equals(1),
          reason: 'expected exactly one `>>` token in $toks');
      expect(bareGtCount, equals(0),
          reason: 'expected no bare `>` tokens in $toks');
    });

    test('right shift fusion respects whitespace gap', () {
      final toks = tokenizeRubyForVersion('5 > > 3', '1.8');
      final shiftCount =
          toks.where((t) => t.type == TokenType.name && t.value == '>>').length;
      final gtCount =
          toks.where((t) => t.type == TokenType.name && t.value == '>').length;
      expect(shiftCount, equals(0),
          reason: 'should NOT fuse across whitespace: $toks');
      expect(gtCount, equals(2), reason: 'expected two bare `>` tokens: $toks');
    });

    test('right shift fusion leaves unrelated ge alone', () {
      final toks = tokenizeRubyForVersion('a >= b', '1.8');
      final geCount =
          toks.where((t) => t.type == TokenType.name && t.value == '>=').length;
      expect(geCount, equals(1),
          reason: 'expected one `>=` token unchanged: $toks');
      for (final forbidden in ['>>=', '>>']) {
        final n = toks
            .where((t) => t.type == TokenType.name && t.value == forbidden)
            .length;
        expect(n, equals(0), reason: 'did not expect `$forbidden` in $toks');
      }
    });
  });

  group('phase 4n percent r s x', () {
    test('percent r regex literal lexes as string with prefix', () {
      final toks = tokenizeRubyForVersion('%r{hello}', '1.8');
      expect(percentValues(toks, '%r'), equals(['%r{hello}']));
    });

    test('percent s symbol literal lexes as string with prefix', () {
      final toks = tokenizeRubyForVersion('%s{my_sym}', '1.8');
      expect(percentValues(toks, '%s'), equals(['%s{my_sym}']));
    });

    test('percent x command literal lexes as string with prefix', () {
      final toks = tokenizeRubyForVersion('%x{ls -la}', '1.8');
      expect(percentValues(toks, '%x'), equals(['%x{ls -la}']));
    });

    test('percent r empty body lexes', () {
      final toks = tokenizeRubyForVersion('%r{}', '1.8');
      expect(percentValues(toks, '%r'), equals(['%r{}']));
    });

    test('percent r s x lex uniformly across all eras', () {
      const src = '%r{a} %s{b} %x{c}';
      final baselineR = percentValues(tokenizeRubyForVersion(src, '1.8'), '%r');
      final baselineS = percentValues(tokenizeRubyForVersion(src, '1.8'), '%s');
      final baselineX = percentValues(tokenizeRubyForVersion(src, '1.8'), '%x');
      expect(baselineR, equals(['%r{a}']));
      expect(baselineS, equals(['%s{b}']));
      expect(baselineX, equals(['%x{c}']));
      for (final v in eraVersions) {
        final toks = tokenizeRubyForVersion(src, v);
        expect(percentValues(toks, '%r'), equals(baselineR),
            reason: '%r diverged in era $v');
        expect(percentValues(toks, '%s'), equals(baselineS),
            reason: '%s diverged in era $v');
        expect(percentValues(toks, '%x'), equals(baselineX),
            reason: '%x diverged in era $v');
      }
    });

    test('percent x does not swallow following tokens', () {
      final toks = tokenizeRubyForVersion('%x{pwd} + 1', '1.8');
      final kinds = [
        for (final t in toks)
          if (t.type != TokenType.eof) t.type,
      ];
      expect(
          kinds, equals([TokenType.string, TokenType.plus, TokenType.number]),
          reason: 'got tokens $toks');
    });

    test('percent r unterminated reports diagnostic', () {
      final lexer = RubyLexer('1.8');
      lexer.push('%r{unterminated\n');
      lexer.finish();
      expect(
          lexer.diagnostics
              .any((d) => d.code.contains('unterminated_percent_r')),
          isTrue,
          reason: 'got ${lexer.diagnostics}');
    });
  });

  group('phase 6q modifiers', () {
    test('modifier if after method call no paren is retagged', () {
      final toks = tokenizeRubyForVersion('puts "hi" if cond', '1.8');
      expect(hasToken(toks, TokenType.keyword, 'if_modifier'), isTrue,
          reason: 'expected `if_modifier` token, got $toks');
      expect(hasToken(toks, TokenType.keyword, 'if'), isFalse,
          reason: 'bare `if` token should be gone, got $toks');
    });

    test('modifier unless while until all retagged', () {
      for (final entry in [
        ('x = 1 if y', 'if_modifier'),
        ('x = 1 unless y', 'unless_modifier'),
        ('x = 1 while y', 'while_modifier'),
        ('x = 1 until y', 'until_modifier'),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '1.8');
        expect(hasToken(toks, TokenType.keyword, entry.$2), isTrue,
            reason: 'expected `${entry.$2}` in `${entry.$1}`, got $toks');
      }
    });

    test('leading if at statement start is not retagged', () {
      final toks = tokenizeRubyForVersion('if y\n  x = 1\nend', '1.8');
      expect(hasToken(toks, TokenType.keyword, 'if'), isTrue,
          reason: 'bare `if` should survive at line start, got $toks');
      expect(hasToken(toks, TokenType.keyword, 'if_modifier'), isFalse,
          reason: 'leading `if` must NOT be re-tagged, got $toks');
    });

    test('newline between expr and if prevents retag', () {
      final toks = tokenizeRubyForVersion('x = 1\nif y\nend', '1.8');
      expect(hasToken(toks, TokenType.keyword, 'if'), isTrue,
          reason: 'expected bare `if` across newline, got $toks');
      expect(hasToken(toks, TokenType.keyword, 'if_modifier'), isFalse,
          reason: 'newline must block re-tag, got $toks');
    });

    test('modifier after a bare jump keyword is retagged', () {
      for (final entry in [
        ('next if c', 'if_modifier'),
        ('return unless c', 'unless_modifier'),
        ('break while c', 'while_modifier'),
        ('return 1 if c', 'if_modifier'),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '3.3');
        expect(hasToken(toks, TokenType.keyword, entry.$2), isTrue,
            reason: 'expected `${entry.$2}` in `${entry.$1}`, got $toks');
      }
      // A jump on one line and an `if` statement on the next stay apart.
      final toks = tokenizeRubyForVersion('next\nif c\nend', '3.3');
      expect(hasToken(toks, TokenType.keyword, 'if_modifier'), isFalse,
          reason: 'a line break ends the jump: $toks');
    });

    test('modifier retag uniform across all eras', () {
      const src = 'x = 1 if y';
      for (final era in ['1.8', '1.9.1', '2.0', '2.3', '2.7', '3.0']) {
        final toks = tokenizeRubyForVersion(src, era);
        expect(hasToken(toks, TokenType.keyword, 'if_modifier'), isTrue,
            reason: 'expected `if_modifier` in era $era, got $toks');
      }
    });
  });
}
