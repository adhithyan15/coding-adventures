/// Mirrors of the reference `ruby-lexer` unit suite: string
/// interpolation (Phase 3b) and the core operator/program tests.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

import 'test_support.dart';

void main() {
  group('phase 3b string interpolation', () {
    test('string with simple interpolation', () {
      final toks = tokenizeRuby('"hello #{name}"');
      expect(pairs(toks), equals([(TokenType.string, 'hello #{name}')]));
    });

    test('string with expression interpolation', () {
      final toks = tokenizeRuby('"sum is #{1+2}"');
      expect(pairs(toks), equals([(TokenType.string, 'sum is #{1+2}')]));
    });

    test('string with interpolation at start', () {
      final toks = tokenizeRuby('"#{x}!"');
      expect(pairs(toks), equals([(TokenType.string, '#{x}!')]));
    });

    test('string with interpolation at end', () {
      final toks = tokenizeRuby('"hi #{name}"');
      expect(pairs(toks), equals([(TokenType.string, 'hi #{name}')]));
    });

    test('string with multiple interpolations', () {
      final toks = tokenizeRuby('"a #{x} b #{y} c"');
      expect(pairs(toks), equals([(TokenType.string, 'a #{x} b #{y} c')]));
    });

    test('string with hash but no brace is literal', () {
      final toks = tokenizeRuby('"a # b"');
      expect(pairs(toks), equals([(TokenType.string, 'a # b')]));
    });

    test('string with hash at end is literal', () {
      final toks = tokenizeRuby('"trailing #"');
      expect(pairs(toks), equals([(TokenType.string, 'trailing #')]));
    });

    test('string interpolation with nested braces', () {
      final toks = tokenizeRuby('"#{ {a: 1} }"');
      expect(pairs(toks), equals([(TokenType.string, '#{ {a: 1} }')]));
    });

    test('string interpolation with method call', () {
      final toks = tokenizeRuby('"len = #{arr.length}"');
      expect(pairs(toks), equals([(TokenType.string, 'len = #{arr.length}')]));
    });

    test('single quoted string does not interpolate', () {
      final toks = tokenizeRuby("'#{name}'");
      expect(pairs(toks), equals([(TokenType.string, '#{name}')]));
    });

    test('string interpolation with string inside', () {
      final toks = tokenizeRuby('"x #{"y"}"');
      expect(pairs(toks), equals([(TokenType.string, 'x #{"y"}')]));
    });
  });

  group('operators and programs', () {
    test('comparison operators preserve lexeme', () {
      final toks = tokenizeRuby('a == b\nc != d\ne <= f\ng >= h');
      final p = pairs(toks);
      expect(p, contains((TokenType.equalsEquals, '==')));
      expect(p.any((e) => e.$2 == '!='), isTrue);
      expect(p.any((e) => e.$2 == '<='), isTrue);
      expect(p.any((e) => e.$2 == '>='), isTrue);
    });

    test('assignment and hash rocket', () {
      final toks = tokenizeRuby('x = 1\nh = { :a => 1 }');
      final p = pairs(toks);
      expect(p.any((e) => e.$1 == TokenType.equals), isTrue);
      expect(p.any((e) => e.$2 == '=>'), isTrue);
    });

    test('parens and punctuation', () {
      final toks = tokenizeRuby('foo(1, 2)');
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'foo'),
            (TokenType.lparen, '('),
            (TokenType.number, '1'),
            (TokenType.comma, ','),
            (TokenType.number, '2'),
            (TokenType.rparen, ')'),
          ]));
    });

    test('factorial program tokenizes', () {
      const src =
          'def factorial(n)\n  if n == 0\n    1\n  else\n    n * factorial(n - 1)\n  end\nend\n';
      final toks = tokenizeRuby(src);
      final kw = [
        for (final t in toks)
          if (t.type == TokenType.keyword) t.value,
      ];
      expect(kw, equals(['def', 'if', 'else', 'end', 'end']));
      final factorialCount = toks
          .where((t) => t.type == TokenType.name && t.value == 'factorial')
          .length;
      expect(factorialCount, equals(2));
    });

    test('method name with query suffix', () {
      final toks = tokenizeRuby('empty?');
      expect(pairs(toks), equals([(TokenType.name, 'empty?')]));
    });

    test('method name with bang suffix', () {
      final toks = tokenizeRuby('save!');
      expect(pairs(toks), equals([(TokenType.name, 'save!')]));
    });

    test('newline is significant', () {
      // `a` alone on its line, before a line that could be its
      // argument, gets a `;` after it.
      final toks = tokenizeRuby('a\nb');
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'a'),
            (TokenType.semicolon, statementEnd),
            (TokenType.newline, '\n'),
            (TokenType.name, 'b'),
          ]));
    });

    test('double colon emits colon colon value', () {
      final toks = tokenizeRuby('Foo::Bar');
      expect(values(toks), contains('::'));
    });

    test('determinism', () {
      const src = 'def f(x)\n  x + 1\nend\n';
      final a = pairs(tokenizeRuby(src));
      final b = pairs(tokenizeRuby(src));
      expect(a, equals(b));
    });

    test('class def tokenizes', () {
      final toks = tokenizeRuby('class Foo\n  def bar\n    1\n  end\nend\n');
      final kw = [
        for (final t in toks)
          if (t.type == TokenType.keyword) t.value,
      ];
      expect(kw, equals(['class', 'def', 'end', 'end']));
    });
  });
}
