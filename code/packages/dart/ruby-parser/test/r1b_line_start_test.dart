/// Mirrors of `tests/r1b_line_start.rs`: embedded documents, `__END__`,
/// and fail-closed literal refusals in the 3.3.x pairs.
library;

import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'test_support.dart';

const List<String> modern = ['3.3.5', '3.3.6', '3.3.7'];

/// `(effectiveKind, value, line)` per non-EOF token.
List<(String, String, int)> lexed(String release, String source) {
  final (_, tokens) = tokenizeRubyAt(source, release, const FrontendBudgets());
  return [
    for (final t in tokens)
      if (t.type != TokenType.eof) (t.effectiveTypeName, t.value, t.line),
  ];
}

/// Assert [source] is refused to lex at [release].
///
/// The reference asserts the refusal MESSAGE names the token and
/// mode; the Dart engine is payload-blind there by design (Standing
/// Rule #20: `Token is not supported in this mode by this grammar.`),
/// so message content is unobservable. Refusal behavior (these exact
/// inputs refuse) plus the structural refuse-table test below carry
/// the same weight.
void refused(String release, String source, {String? reason}) {
  expect(() => tokenizeRubyAt(source, release, const FrontendBudgets()),
      throwsA(isA<RubyLexError>()),
      reason: reason ?? '$release `$source`');
}

void main() {
  group('r1b line start', () {
    test('embedded document skipped with rest of first and last lines', () {
      for (final r in modern) {
        const puts13 =
            'NAME:puts NUMBER:1 NEWLINE:\\n NAME:puts NUMBER:3 NEWLINE:\\n';
        expect(releaseStream(r, 'puts 1\n=begin\nputs 2\n=end\nputs 3\n'),
            equals(puts13));
        expect(
            releaseStream(r, 'puts 1\n=begin foo\nputs 2\n=end bar\nputs 3\n'),
            equals(puts13));
        expect(releaseStream(r, 'puts 1\n=begin\tx\nputs 2\n=end\tz\nputs 3\n'),
            equals(puts13));
        expect(
            releaseStream(
                r,
                'puts 1\n=begin' +
                    String.fromCharCode(0x0B) +
                    'x\nputs 2\n=end' +
                    String.fromCharCode(0x0C) +
                    '\nputs 3\n'),
            equals(puts13));
        expect(
            releaseStream(
                r,
                'puts 1\n=begin' +
                    String.fromCharCode(0) +
                    'x\nputs 2\n=end' +
                    String.fromCharCode(0x1A) +
                    '\nputs 3\n'),
            equals(puts13));
        expect(
            releaseStream(r, 'puts 1\n=begin\nputs 2\n=endx\n=end\nputs 3\n'),
            equals(puts13));
        expect(releaseStream(r, 'puts 1\n=begin\n__END__\n=end\nputs 3\n'),
            equals(puts13));
      }
    });

    test('crlf and the edges of the input', () {
      for (final r in modern) {
        expect(
            releaseStream(
                r, 'puts 1\r\n=begin\r\nputs 2\r\n=end\r\nputs 3\r\n'),
            equals(
                'NAME:puts NUMBER:1 NEWLINE:\\n NAME:puts NUMBER:3 NEWLINE:\\n'));
        expect(releaseStream(r, '=begin\n=end'), equals(''));
        expect(releaseStream(r, '=begin\n=end\n'), equals(''));
        expect(releaseStream(r, '=begin\nx\n=end\nputs 3'),
            equals('NAME:puts NUMBER:3'));
      }
    });

    test('tokens after a document keep their line numbers', () {
      for (final r in modern) {
        final tokens = lexed(r, 'puts 1\n=begin\na\nb\n=end\nputs 3\n');
        final three = tokens.firstWhere((e) => e.$2 == '3');
        expect(three.$3, equals(6), reason: r);
      }
    });

    test('a line continuation ends the line for a document too', () {
      for (final r in modern) {
        expect(releaseStream(r, 'puts 1 + \\\n=begin\nx\n=end\n2\n'),
            equals('NAME:puts NUMBER:1 PLUS:+ NUMBER:2 NEWLINE:\\n'));
      }
    });

    test('begin not at a line start or not a whole word is not a document', () {
      for (final r in modern) {
        expect(releaseStream(r, '=beginx'), equals('EQUALS:= NAME:beginx'));
        expect(releaseStream(r, '  =begin\n=end'),
            equals('EQUALS:= KEYWORD:begin NEWLINE:\\n EQUALS:= KEYWORD:end'));
        expect(
            releaseStream(r, 'x =begin\n=end'),
            equals(
                'NAME:x EQUALS:= KEYWORD:begin NEWLINE:\\n EQUALS:= KEYWORD:end'));
      }
    });

    test('an unterminated document is refused', () {
      for (final r in modern) {
        for (final source in [
          '=begin',
          '=begin\n',
          'puts 1\n=begin\nputs 2\n',
          '=begin x\n=endx\n',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
      }
    });

    test('an end line ends the program', () {
      for (final r in modern) {
        expect(releaseStream(r, 'puts 1\n__END__\nputs 2\n'),
            equals('NAME:puts NUMBER:1 NEWLINE:\\n'));
        expect(releaseStream(r, 'puts 1\n__END__\r\nputs 2\n'),
            equals('NAME:puts NUMBER:1 NEWLINE:\\n'));
        expect(releaseStream(r, 'puts 1\n__END__'),
            equals('NAME:puts NUMBER:1 NEWLINE:\\n'));
        expect(releaseStream(r, '__END__\nputs 2\n'), equals(''));
        expect(
            releaseStream(r, 'puts 1\n__END__\n\'unterminated \x00 /x/ <<A\n'),
            equals('NAME:puts NUMBER:1 NEWLINE:\\n'));
        expect(releaseStream(r, 'puts 1\n__END__\n=begin\n'),
            equals('NAME:puts NUMBER:1 NEWLINE:\\n'));
      }
    });

    test('end that is not a whole line is an identifier', () {
      for (final r in modern) {
        expect(
            releaseStream(r, 'puts 1\n__END__ \nputs 2'),
            equals(
                'NAME:puts NUMBER:1 NEWLINE:\\n NAME:__END__ NEWLINE:\\n NAME:puts NUMBER:2'));
        expect(releaseStream(r, '__END__x'), equals('NAME:__END__x'));
        expect(releaseStream(r, '  __END__\n'),
            equals('NAME:__END__ NEWLINE:\\n'));
        expect(releaseStream(r, '__END__\r'), equals('NAME:__END__'));
        expect(releaseStream(r, 'x = __END__'),
            equals('NAME:x EQUALS:= NAME:__END__'));
      }
    });

    test('heredoc openers are refused in every mode', () {
      for (final r in modern) {
        for (final source in [
          'puts <<A\n=begin\nA\n',
          'x = <<~EOS',
          'x = <<-EOS',
          "x = <<'EOS'",
          'x = <<"EOS"',
          'x<<y',
          'puts <<1',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
        expect(
            releaseStream(r, 'a << b'), equals('NAME:a LEFT_SHIFT:<< NAME:b'));
        expect(releaseStream(r, 'a <<= 1'),
            equals('NAME:a LEFT_SHIFT_EQUALS:<<= NUMBER:1'));
        expect(releaseStream(r, 'a <<- 1'),
            equals('NAME:a LEFT_SHIFT:<< MINUS:- NUMBER:1'));
      }
    });

    test('an opener with no space after it is refused in every mode', () {
      for (final r in modern) {
        for (final source in [
          'foo /x/',
          'foo %(x)',
          'alias %s(a) %s(b)',
          'x = 1 /2',
          'x/2',
          'a%b',
          'a %=b',
          'foo /#/; exit(1)',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
      }
    });

    test('an opener in expression start is refused', () {
      for (final r in modern) {
        for (final source in [
          'x = / x/',
          'x = % x ',
          'x = %\nfoo\n',
          'puts(1, / x/)',
          'x = %= x=',
          'x = /= x/',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
        refused(r, 'puts 1\n/ x/\n');
        refused(r, 'puts 1\n% x \n');
      }
    });

    test('spaced operators after a value still lex', () {
      for (final r in modern) {
        expect(releaseStream(r, 'a / b'), equals('NAME:a SLASH:/ NAME:b'));
        expect(
            releaseStream(r, 'puts((1 - 1) % -1)'),
            equals(
                'NAME:puts LPAREN:( LPAREN:( NUMBER:1 MINUS:- NUMBER:1 RPAREN:) PERCENT:% MINUS:- NUMBER:1 RPAREN:)'));
        expect(
            releaseStream(r, 'a /= 2; a %= 3'),
            equals(
                'NAME:a SLASH_EQUALS:/= NUMBER:2 SEMICOLON:; NAME:a PERCENT_EQUALS:%= NUMBER:3'));
        expect(releaseStream(r, 'puts 7 /\n2'),
            equals('NAME:puts NUMBER:7 SLASH:/ NEWLINE:\\n NUMBER:2'));
      }
    });

    test('the def head gives beg after its parameters', () {
      for (final r in modern) {
        for (final source in [
          'def foo() / x/ end',
          'def foo(a) / x/ end',
          'def foo (a) / x/ end',
          'def foo(a\n) / x/ end',
          'def\nfoo() / x/ end',
          'def self.\nfoo() / x/ end',
          'def self.foo(a, b = 1) % x end',
          'def Foo::bar() / x/ end',
          'def foo=(a) / x/ end',
          'def [](a) / x/ end',
          'def []=(k, v) / x/ end',
          'def +(a) / x/ end',
          'def <=>(a) / x/ end',
          'def end() / x/ end',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
        for (final entry in [
          ('def foo = / x/', 'defn'),
          ('def foo(a = / x/)', 'defparams'),
          ('def foo(a = (1))', 'defparams'),
          ('def foo(a = [1])', 'defparams'),
          ('def foo(a = {})', 'defparams'),
          ('def (x).foo() / y/ end', 'deffname'),
        ]) {
          refused(r, entry.$1, reason: '$r `${entry.$1}`');
        }
        expect(
            releaseStream(r, 'def save!(a, b); end'),
            equals(
                'KEYWORD:def FID:save! LPAREN:( NAME:a COMMA:, NAME:b RPAREN:) SEMICOLON:; KEYWORD:end'));
        expect(
            releaseStream(r, 'def self.build; end'),
            equals(
                'KEYWORD:def KEYWORD:self DOT:. NAME:build SEMICOLON:; KEYWORD:end'));
        expect(
            releaseStream(r, 'def foo\n(1) / 2\nend'),
            equals(
                'KEYWORD:def NAME:foo NEWLINE:\\n LPAREN:( NUMBER:1 RPAREN:) SLASH:/ NUMBER:2 NEWLINE:\\n KEYWORD:end'));
        expect(
            releaseStream(r, 'x = :def\n(1) / 2'),
            equals(
                'NAME:x EQUALS:= SYMBEG:: KEYWORD:def NEWLINE:\\n LPAREN:( NUMBER:1 RPAREN:) SLASH:/ NUMBER:2'));
      }
    });

    test('literal bodies cannot hide code behind a document', () {
      for (final r in modern) {
        for (final source in [
          'puts <<A\n=begin\nA\nexit(1)\np <<B\n=end\nB\n',
          'x = / \n=begin\n/\nexit(1)\ny = / \n=end\n/\n',
          'def foo() / \n=begin\n/ end\nexit(1)\ndef bar() / \n=end\n/ end\n',
          'p %(\n=begin\n)\nexit(1)\np %(\n=end\n)\n',
          'puts 1\n% \n=begin\n\nexit(1)\n% \n=end\n\n',
          'x = / \n__END__\n/\nexit(1)\n',
        ]) {
          expect(() => tokenizeRubyAt(source, r, const FrontendBudgets()),
              throwsA(isA<RubyFrontendError>()),
              reason: '$r `$source` was not refused');
        }
      }
    });

    test('a question mark before a quote or hash is refused in every mode', () {
      for (final r in modern) {
        for (final source in [
          '?"',
          "?'",
          '?`',
          '?#',
          'puts ?"',
          'puts ?#',
          "x = 1 ?'",
          'puts(1) ?`',
          'def foo(a = ?#) end',
          'o = Object.new\ndef o.end(*) = nil\no.end ?#; puts 111\nputs 222\n',
          'x = 1\ny = x ?"\n=begin\n" : 0\np 111\nz = x ?"\n=end\n#" : 0\np 222\n',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
        expect(releaseStream(r, 'puts ?a'), equals('NAME:puts CHAR:?a'));
        expect(releaseStream(r, 'x = ?1'), equals('NAME:x EQUALS:= CHAR:?1'));
        expect(releaseStream(r, 'p ?\$, ?('),
            equals('NAME:p CHAR:?\$ COMMA:, CHAR:?('));
        for (final source in ['puts "a"', "puts 'a'", 'puts `a`']) {
          expect(() => tokenizeRubyAt(source, r, const FrontendBudgets()),
              throwsA(isA<RubyFrontendError>()),
              reason: '$r `$source`');
        }
      }
    });

    test(
        'a question mark before another literal opener is refused in every mode',
        () {
      for (final r in modern) {
        for (final source in [
          'x = nil\nx ??# : (puts 999)\nputs 1\n',
          'x = nil\nx ?%;\n__END__\n; : (puts "HIDDEN-B")\n',
          'x = nil\nx ?/\n__END__\n/ : (puts "HIDDEN-C")\n',
          'x = nil\nx ?<<E : 0\n__END__\nE\nputs "HIDDEN-D"\n',
          'def f(y, a = y ??# : (puts "HIDDEN-E"))',
          '??',
          'puts ?%',
          'puts ?/',
          'x = 1 ?<',
          'puts(1) ??',
        ]) {
          refused(r, source, reason: '$r `$source`');
        }
        expect(
            releaseStream(r, 'p ?:, ?=, ?-, ?&'),
            equals(
                'NAME:p CHAR:?: COMMA:, CHAR:?= COMMA:, CHAR:?- COMMA:, CHAR:?&'));
      }
    });

    test('every token kind has a rule in defparams', () {
      for (final r in modern) {
        final text =
            File('test/fixtures/pairs/ruby$r.tokens').readAsStringSync();
        final grammar = parseTokenGrammar(text);
        final kinds = <String>{
          for (final d in [
            ...grammar.definitions,
            for (final g in grammar.groups.values) ...g.definitions,
          ])
            d.alias ?? d.name,
          'KEYWORD',
          'NEWLINE',
        };
        final covered = <String>{
          for (final t in grammar.transitions)
            if (t.inMode == 'defparams' && t.conditions.isEmpty) ...t.onTokens,
        };
        final alwaysRefused = <String>{
          for (final t in grammar.transitions)
            if (t.inMode == null &&
                t.conditions.isEmpty &&
                t.actions.length == 1 &&
                t.actions.first is RefuseToken)
              ...t.onTokens,
        };
        final missing = kinds
            .where((k) => !covered.contains(k) && !alwaysRefused.contains(k))
            .toList();
        expect(missing, isEmpty,
            reason: '$r: no rule in defparams for $missing');
      }
    });

    test('refuse table pins every refusal reason structurally', () {
      // The engine reports refusals payload-blind (see `refused`),
      // so the REASONS are pinned here instead: the exact
      // (mode, tokens) refuse rules of the modern pairs.
      const expected = [
        (null, ['HEREDOC_OPEN', 'EMBDOC_UNTERMINATED', 'QUESTION_OPENER']),
        (null, ['SLASH', 'SLASH_EQUALS', 'PERCENT', 'PERCENT_EQUALS']),
        ('beg', ['SLASH', 'SLASH_EQUALS', 'PERCENT', 'PERCENT_EQUALS']),
        ('deffname', ['SLASH', 'SLASH_EQUALS', 'PERCENT', 'PERCENT_EQUALS']),
        ('defn', ['SLASH', 'SLASH_EQUALS', 'PERCENT', 'PERCENT_EQUALS']),
        ('defparams', ['SLASH', 'SLASH_EQUALS', 'PERCENT', 'PERCENT_EQUALS']),
        ('defparams', ['LPAREN', 'LBRACKET', 'LBRACE']),
        ('deffname', ['LPAREN']),
      ];
      for (final r in modern) {
        final text =
            File('test/fixtures/pairs/ruby$r.tokens').readAsStringSync();
        final grammar = parseTokenGrammar(text);
        final actual = [
          for (final t in grammar.transitions)
            if (t.actions.length == 1 && t.actions.first is RefuseToken)
              (t.inMode, t.onTokens),
        ];
        expect(actual.length, equals(expected.length), reason: r);
        for (var i = 0; i < expected.length; i++) {
          expect(actual[i].$1, equals(expected[i].$1), reason: '$r rule $i');
          expect(actual[i].$2, equals(expected[i].$2), reason: '$r rule $i');
        }
      }
    });
  });
}
