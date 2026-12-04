/// Mirrors of the reference `ruby-lexer` unit suite: basics, lex-state /
/// oracle wiring (Phase 2), and regex flags + `%w` / `%q` (Phase 3a).
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

import 'test_support.dart';

void main() {
  group('basics', () {
    test('empty source just eof', () {
      final toks = tokenizeRuby('');
      expect(toks.length, equals(1));
      expect(toks[0].type, equals(TokenType.eof));
    });

    test('single identifier', () {
      final toks = tokenizeRuby('foo');
      expect(pairs(toks), equals([(TokenType.name, 'foo')]));
    });

    test('keyword vs name', () {
      final toks = tokenizeRuby('def foo');
      expect(
          pairs(toks),
          equals([
            (TokenType.keyword, 'def'),
            (TokenType.name, 'foo'),
          ]));
    });

    test('integer literal', () {
      final toks = tokenizeRuby('42');
      expect(pairs(toks), equals([(TokenType.number, '42')]));
    });

    test('integer with underscores', () {
      final toks = tokenizeRuby('1_000_000');
      expect(pairs(toks), equals([(TokenType.number, '1_000_000')]));
    });

    test('double quoted string', () {
      final toks = tokenizeRuby('"hello"');
      expect(pairs(toks), equals([(TokenType.string, 'hello')]));
    });

    test('single quoted string', () {
      final toks = tokenizeRuby("'hello'");
      expect(pairs(toks), equals([(TokenType.string, 'hello')]));
    });

    test('string escapes', () {
      final toks = tokenizeRuby(r'"line1\nline2"');
      expect(pairs(toks), equals([(TokenType.string, 'line1\nline2')]));
    });

    test('line comment skipped', () {
      final toks = tokenizeRuby('# this is a comment\nfoo\n');
      expect(
          pairs(toks),
          equals([
            (TokenType.newline, '\n'),
            (TokenType.name, 'foo'),
            (TokenType.newline, '\n'),
          ]));
    });

    test('end marker halts token stream', () {
      final toks = tokenizeRuby('foo\n__END__\nthis is data, not code!\n');
      final vals = values(toks);
      expect(vals, contains('foo'));
      for (final leaked in ['__END__', 'this', 'data', 'code', 'not']) {
        expect(vals, isNot(contains(leaked)),
            reason: 'data-section token `$leaked` leaked: $vals');
      }
    });

    test('end marker at eof without trailing newline', () {
      final toks = tokenizeRuby('x = 1\n__END__');
      final vals = values(toks);
      expect(vals, contains('x'));
      expect(vals, contains('1'));
      expect(vals, isNot(contains('__END__')),
          reason: 'marker should be consumed');
    });

    test('end marker requires column zero', () {
      final toks = tokenizeRuby('  __END__\nfoo\n');
      final vals = values(toks);
      expect(vals, contains('__END__'),
          reason: 'indented __END__ should lex as a normal Name: $vals');
      expect(vals, contains('foo'),
          reason: 'code after an indented __END__ must survive: $vals');
    });

    test('end marker not triggered mid line', () {
      final toks = tokenizeRuby('y = __END__\n');
      final vals = values(toks);
      expect(vals, contains('y'));
      expect(vals, contains('__END__'));
    });

    test('binary operators dispatch to dedicated kinds', () {
      // With the NoLocals default oracle, `d / e` would lex as a
      // regex; declare the operands as locals instead.
      final oracle = StaticLocals.withLocals(['a', 'b', 'c', 'd', 'e']);
      final toks = tokenizeRubyWithOracle('a + b - c * d / e', oracle);
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'a'),
            (TokenType.plus, '+'),
            (TokenType.name, 'b'),
            (TokenType.minus, '-'),
            (TokenType.name, 'c'),
            (TokenType.star, '*'),
            (TokenType.name, 'd'),
            (TokenType.slash, '/'),
            (TokenType.name, 'e'),
          ]));
    });
  });

  group('phase 2 lex-state and oracle', () {
    test('lex state starts at expr beg', () {
      final lexer = RubyLexer('1.8');
      expect(lexer.lexState, equals(LexState.exprBeg));
    });

    test('lex state after name is expr arg', () {
      final lexer = RubyLexer('1.8');
      lexer.push('foo');
      lexer.finish();
      expect(lexer.lexState, equals(LexState.exprArg));
    });

    test('lex state after int is expr end', () {
      final lexer = RubyLexer('1.8');
      lexer.push('42');
      lexer.finish();
      expect(lexer.lexState, equals(LexState.exprEnd));
    });

    test('lex state after binary op is expr mid', () {
      final lexer = RubyLexer('1.8');
      lexer.push('1 + ');
      lexer.finish();
      expect(lexer.lexState, equals(LexState.exprMid));
    });

    test('lex state after def keyword is expr fname', () {
      final lexer = RubyLexer('1.8');
      lexer.push('def');
      lexer.finish();
      expect(lexer.lexState, equals(LexState.exprFname));
    });

    test('lex state after dot is expr dot', () {
      final lexer = RubyLexer('1.8');
      lexer.push('obj.');
      lexer.finish();
      expect(lexer.lexState, equals(LexState.exprDot));
    });

    test('slash at start of expression is regex', () {
      final toks = tokenizeRuby('/foo/');
      expect(pairs(toks), equals([(TokenType.string, '/foo/')]));
    });

    test('slash after binary op is regex', () {
      final toks = tokenizeRuby('1 + /foo/');
      expect(
          pairs(toks),
          equals([
            (TokenType.number, '1'),
            (TokenType.plus, '+'),
            (TokenType.string, '/foo/'),
          ]));
    });

    test('slash after int is division', () {
      final toks = tokenizeRuby('1 / 2');
      expect(
          pairs(toks),
          equals([
            (TokenType.number, '1'),
            (TokenType.slash, '/'),
            (TokenType.number, '2'),
          ]));
    });

    test('slash after method name is regex via default oracle', () {
      final toks = tokenizeRuby('f /x/');
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'f'),
            (TokenType.string, '/x/'),
          ]));
    });

    test('slash after local name is division', () {
      final oracle = StaticLocals.withLocals(['f', 'x']);
      final toks = tokenizeRubyWithOracle('f /x/', oracle);
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'f'),
            (TokenType.slash, '/'),
            (TokenType.name, 'x'),
            (TokenType.slash, '/'),
          ]));
    });

    test('regex with backslash escape', () {
      final toks = tokenizeRuby(r'/\d+/');
      expect(pairs(toks), equals([(TokenType.string, r'/\d+/')]));
    });

    test('regex with escaped slash', () {
      final toks = tokenizeRuby(r'/a\/b/');
      expect(pairs(toks), equals([(TokenType.string, r'/a\/b/')]));
    });

    test('static locals oracle supports dynamic inserts', () {
      final locals = StaticLocals();
      locals.insert('counter');
      final toks = tokenizeRubyWithOracle('counter / 2', locals);
      expect(
          pairs(toks),
          equals([
            (TokenType.name, 'counter'),
            (TokenType.slash, '/'),
            (TokenType.number, '2'),
          ]));
    });
  });

  group('phase 3a regex flags and percent literals', () {
    test('regex with single flag', () {
      final toks = tokenizeRuby('/foo/i');
      expect(pairs(toks), equals([(TokenType.string, '/foo/i')]));
    });

    test('regex with multiple flags', () {
      final toks = tokenizeRuby('/foo/imx');
      expect(pairs(toks), equals([(TokenType.string, '/foo/imx')]));
    });

    test('regex with uppercase flag', () {
      final toks = tokenizeRuby('/foo/IM');
      expect(pairs(toks), equals([(TokenType.string, '/foo/IM')]));
    });

    test('regex flag slurp is greedy then splits', () {
      final toks = tokenizeRuby('/foo/i puts');
      expect(
          pairs(toks),
          equals([
            (TokenType.string, '/foo/i'),
            (TokenType.name, 'puts'),
          ]));
    });

    test('regex without flags preserves phase 2 behaviour', () {
      final toks = tokenizeRuby(r'/\d+/');
      expect(pairs(toks), equals([(TokenType.string, r'/\d+/')]));
    });

    test('percent w array basic', () {
      final toks = tokenizeRuby('%w[a b c]');
      expect(pairs(toks), equals([(TokenType.string, '%w[a b c]')]));
    });

    test('percent w array with newlines inside body', () {
      final toks = tokenizeRuby('%w[a\n  b\n  c]');
      final strings = [
        for (final t in toks)
          if (t.type == TokenType.string) t.value,
      ];
      expect(strings, equals(['%w[a\n  b\n  c]']));
    });

    test('percent q string basic', () {
      final toks = tokenizeRuby('%q{hello world}');
      expect(pairs(toks), equals([(TokenType.string, '%q{hello world}')]));
    });

    test('percent q string with quotes inside', () {
      final toks = tokenizeRuby('%q{he said "hi"}');
      expect(pairs(toks), equals([(TokenType.string, '%q{he said "hi"}')]));
    });

    test('modulo operator still works', () {
      final toks = tokenizeRuby('1 % 2');
      expect(
          pairs(toks),
          equals([
            (TokenType.number, '1'),
            (TokenType.name, '%'),
            (TokenType.number, '2'),
          ]));
    });

    test('percent w then method call', () {
      final toks = tokenizeRuby('%w[a b c].length');
      final vals = values(toks);
      expect(vals, contains('%w[a b c]'));
      expect(vals, contains('.'));
      expect(vals, contains('length'));
    });
  });
}
