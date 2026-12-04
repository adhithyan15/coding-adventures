/// Mirrors of the reference `ruby-lexer` unit suite: statement ends
/// (#18778/#18798), the statement-end linearity bound, release tables,
/// and the unterminated-backtick diagnostic.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

/// Values of every `LBracket` token of [src] (era 3.0), in order.
List<String> bracketValues(String src) => [
      for (final t in tokenizeRubyForVersion(src, '3.0'))
        if (t.type == TokenType.lbracket) t.value,
    ];

/// `(type, value)` of every token but `Newline`/`Eof` (era 3.0).
List<(String, String)> significant(String src) => [
      for (final t in tokenizeRubyForVersion(src, '3.0'))
        if (t.type != TokenType.newline && t.type != TokenType.eof)
          (t.type, t.value),
    ];

void main() {
  group('line start tags', () {
    test('bracket starting a line after an expression is retagged', () {
      for (final src in [
        'x = 5\n[1].each',
        'puts\n[7]',
        'if a\n  b\nend\n[1]',
        'f(1)\n\n  [2]',
      ]) {
        for (final era in ['1.8', '2.7', '3.0']) {
          final toks = tokenizeRubyForVersion(src, era);
          expect(
              toks.any((t) =>
                  t.type == TokenType.lbracket && t.value == lineStartLBracket),
              isTrue,
              reason: '$src in era $era: $toks');
        }
      }
    });

    test('bracket that continues an expression is left alone', () {
      for (final src in [
        'a[0]',
        'x = [\n  [1, 2],\n  [3, 4]\n]',
        'f(1,\n  [2])',
        'x =\n  [1]',
        'x = 1 +\n  [2].size',
        '"a\nb"[0]',
      ]) {
        expect(bracketValues(src).every((v) => v == '['), isTrue,
            reason: '$src: ${bracketValues(src)}');
      }
    });

    test('paren and signs starting a statement are retagged', () {
      for (final entry in [
        ('x = foo\n(1)', TokenType.lparen, lineStartLParen),
        ('x = 5\n-1', TokenType.minus, lineStartMinus),
        ('x = 5\n- 1', TokenType.minus, lineStartMinus),
        ('x = 5\n+1', TokenType.plus, lineStartPlus),
        ('if a\n  b\nend\n-1', TokenType.minus, lineStartMinus),
        ('x = 5; -1', TokenType.minus, lineStartMinus),
      ]) {
        expect(significant(entry.$1).contains((entry.$2, entry.$3)), isTrue,
            reason: '${entry.$1}: ${significant(entry.$1)}');
      }
    });

    test('paren and signs that continue an expression are left alone', () {
      for (final src in [
        'f(1) - g(2) + h',
        'x = 5 -\n1',
        'x = 5 +\n1',
        'x =\n-1',
        'f(\n(1))',
        'f(1,\n-2)',
        'x = a &&\n-b',
        'x = a ||\n(b)',
      ]) {
        expect(
            significant(src).any((e) => e.$2.endsWith(' line start')), isFalse,
            reason: '$src: ${significant(src)}');
      }
      // A lambda arrow at the start of a line is not a minus.
      expect(
          significant('x = 1\n->(a) { a }')
              .any((e) => e.$1 == TokenType.name && e.$2 == '->'),
          isTrue);
    });

    test('super and yield end an expression', () {
      for (final entry in [
        ('x = super\n-1', lineStartMinus),
        ('x = super\n[1]', lineStartLBracket),
        ('x = super\n(1)', lineStartLParen),
        ('x = yield\n-1', lineStartMinus),
        ('x = yield\n+1', lineStartPlus),
      ]) {
        expect(
            tokenizeRubyForVersion(entry.$1, '3.0')
                .any((t) => t.value == entry.$2),
            isTrue,
            reason: entry.$1);
      }
    });
  });

  group('synthetic statement ends', () {
    test('a name alone on its line ends its statement', () {
      int ends(String src) => significant(src)
          .where((e) => e.$1 == TokenType.semicolon && e.$2 == statementEnd)
          .length;
      for (final src in [
        'puts\nputs 2',
        'x = 1\nfoo\nbar',
        '[1].each do |x|\n  puts\n  puts x\nend',
        'f {\n  g\n  h 1\n}',
        'begin\n  g\n  h 1\nend',
        'if a\n  1\nelse\n  g\n  h 1\nend',
        'x = 1; g; h 1',
      ]) {
        expect(ends(src), greaterThanOrEqualTo(1),
            reason: '$src: ${significant(src)}');
      }
      for (final src in [
        'puts 1\nputs 2',
        'x = 1 +\n  y\nz 1',
        'f(1,\n  y\n)',
        'def f\n  x\nend',
        'x = [1]\n  .first',
        'x = a\n  &.b',
        'foo',
        'f {\n  g\n}',
      ]) {
        expect(ends(src), equals(0), reason: '$src: ${significant(src)}');
      }
    });

    test('a keyword ending its line ends its argument list', () {
      (String, bool)? after(String src, String kw) {
        final toks = tokenizeRubyForVersion(src, '3.0');
        final at = toks
            .indexWhere((t) => t.type == TokenType.keyword && t.value == kw);
        if (at < 0 || at + 1 >= toks.length) {
          return null;
        }
        final next = toks[at + 1];
        return (next.type, (next.flags ?? 0) & TOKEN_SYNTHETIC != 0);
      }

      const ended = (TokenType.semicolon, true);
      for (final entry in [
        ('def initialize\n  super\n  puts "hi"\nend', 'super'),
        ('def initialize\n  super; setup\nend', 'super'),
        ('x = super\nputs x', 'super'),
        ('def t\n  yield\n  puts "x"\nend', 'yield'),
        ('def t\n  yield; foo\nend', 'yield'),
        ('def f\n  return\n  42\nend', 'return'),
        ('def f\n  return; 42\nend', 'return'),
        ('while true\n  break\n  x\nend', 'break'),
        ('xs.each do |x|\n  next\n  puts x\nend', 'next'),
      ]) {
        expect(after(entry.$1, entry.$2), equals(ended), reason: entry.$1);
      }
      for (final entry in [
        ('super(1)\nputs 2', 'super'),
        ('super 1\nputs 2', 'super'),
        ('def f\n  super\nend', 'super'),
        ('x = obj.super\nputs x', 'super'),
        ('def f\n  return\nend', 'return'),
        ('x = super\n  .to_s', 'super'),
        ('x = yield\nputs x', 'yield'),
        ('a or return\nputs 1', 'return'),
      ]) {
        expect(after(entry.$1, entry.$2), isNot(equals(ended)),
            reason: entry.$1);
      }
    });

    test('a statement starts after an opener on the same line', () {
      for (final entry in [
        ('xs.each { |x| foo; bar }', 'foo'),
        ('wrap { yield; cleanup }', 'yield'),
        ('xs.each { |x| next; bar }', 'next'),
        ('begin foo; bar end', 'foo'),
        ('loop do foo; bar end', 'foo'),
        ('l = -> { foo; bar }', 'foo'),
        ('[1].each { puts; puts 2 }', 'puts'),
        ('if c then return; x end', 'return'),
        ('case a\nwhen 1 then foo; bar\nend', 'foo'),
        ('if a\n  1\nelse foo; bar\nend', 'foo'),
        ('begin\nensure foo; bar\nend', 'foo'),
        ('x = 1\nreturn\n-1', 'return'),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '3.0');
        final at = toks.indexWhere((t) => t.value == entry.$2);
        expect(at, isNot(equals(-1)), reason: entry.$1);
        expect(toks[at + 1].type, equals(TokenType.semicolon),
            reason: '${entry.$1}: $toks');
        expect(sourceSpelling(toks[at + 1]), isNull,
            reason: '${entry.$1}: $toks');
      }
      // Mid-expression on its line: left alone.
      for (final entry in [
        ('x = foo; bar', 'foo'),
        ('a or return; puts 1', 'return'),
        ('f(a, b; c)', 'b'),
        ('x = 5.then foo\nbar', 'foo'),
        ('x = obj&.do foo\nbar', 'foo'),
        ('x = A::begin foo\nbar', 'foo'),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '3.0');
        final at = toks.indexWhere((t) => t.value == entry.$2);
        expect(toks[at + 1].type, isNot(equals(TokenType.semicolon)),
            reason: '${entry.$1}: $toks');
      }
    });

    test('many statement ends lex in bounded time', () {
      final src = 'a\nb\n' * 100000;
      final watch = Stopwatch()..start();
      final toks = tokenizeRubyForVersion(src, '3.0');
      watch.stop();
      final ends = toks.where((t) => t.type == TokenType.semicolon).length;
      expect(ends, equals(199999),
          reason: 'every name but the last ends its statement');
      expect(watch.elapsedMilliseconds, lessThan(20000),
          reason: 'took ${watch.elapsed}');
    }, timeout: const Timeout(Duration(seconds: 60)));

    test('a rescue line without a binding ends with a semicolon', () {
      for (final entry in [
        ('begin\nrescue Boom\n  puts 40\nend', 'Boom'),
        ('begin\nrescue\n  note\nend', 'rescue'),
        ('begin\nrescue A,\n  B\n  puts 1\nend', 'B'),
        ('begin\nrescue A, B; puts 1\nend', 'B'),
      ]) {
        final toks = tokenizeRubyForVersion(entry.$1, '3.0');
        final at = toks.indexWhere((t) => t.type == TokenType.semicolon);
        expect(at, isNot(equals(-1)), reason: '${entry.$1}: $toks');
        expect(toks[at - 1].value, equals(entry.$2),
            reason: '${entry.$1}: $toks');
        expect(sourceSpelling(toks[at]), isNull);
      }
      for (final src in [
        'begin\nrescue Boom => e\n  1\nend',
        'begin\nrescue => e\n  1\nend',
        'begin\nrescue A::B\n  1\nend',
      ]) {
        expect(
            tokenizeRubyForVersion(src, '3.0')
                .any((t) => t.type == TokenType.semicolon),
            isFalse,
            reason: src);
      }
    });

    test('a semicolon between statements is a line break', () {
      final toks = tokenizeRubyForVersion('x = 1; y = 2', '3.0');
      expect(toks.any((t) => t.type == TokenType.newline && t.value == ';'),
          isTrue,
          reason: '$toks');
      expect(toks.any((t) => t.type == TokenType.semicolon), isFalse,
          reason: '$toks');
      for (final src in ['f do |x; y|\nend', 'f { |a, b; c| a }']) {
        final toks = tokenizeRubyForVersion(src, '3.0');
        expect(toks.any((t) => t.type == TokenType.semicolon && t.value == ';'),
            isTrue,
            reason: '$src: $toks');
      }
    });

    test('source spelling undoes the tags', () {
      final spelled = [
        for (final t in tokenizeRubyForVersion(
            'x = foo\n(1)\n-2\n+3\n[4]\nputs\nputs 5; 6', '3.0'))
          if (t.type != TokenType.eof &&
              (t.type != TokenType.newline || t.value == ';'))
            sourceSpelling(t),
      ].whereType<String>().toList();
      expect(
          spelled,
          equals([
            'x',
            '=',
            'foo',
            '(',
            '1',
            ')',
            '-',
            '2',
            '+',
            '3',
            '[',
            '4',
            ']',
            'puts',
            'puts',
            '5',
            ';',
            '6'
          ]));
    });
  });

  group('release tables', () {
    test('every supported release has a token table and a class', () {
      expect(supportedReleases, isNotEmpty);
      for (final release in supportedReleases) {
        final grammar = tokenGrammarForRelease(release);
        expect(grammar, isNotNull, reason: release);
        expect(grammar!.definitions, isNotEmpty, reason: release);
        expect(grammarClassForRelease(release)!.startsWith('g_'), isTrue,
            reason: release);
      }
    });

    test('unknown or unpaired releases have no table', () {
      for (final release in ['', '3.3', '2.7.8', 'ruby-3.3.6', '3.3.6 ']) {
        expect(tokenGrammarForRelease(release), isNull,
            reason: 'release `$release`');
        expect(grammarClassForRelease(release), isNull,
            reason: 'release `$release`');
      }
    });
  });

  group('diagnostics', () {
    test('backtick unterminated reports diagnostic', () {
      final lexer = RubyLexer('1.8');
      lexer.push('`unterminated\n');
      lexer.finish();
      expect(
          lexer.diagnostics
              .any((d) => d.code.contains('unterminated_backtick')),
          isTrue,
          reason: 'got ${lexer.diagnostics}');
    });
  });
}
