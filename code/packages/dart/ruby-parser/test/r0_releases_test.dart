/// Mirrors of `tests/r0_releases.rs`: per-release R0 lexing.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'test_support.dart';

const List<String> early = ['0.49', '0.50'];
const List<String> modern = ['3.3.5', '3.3.6', '3.3.7'];

void main() {
  group('r0 releases', () {
    test('early lexer folds a sign into a number only in expression start', () {
      for (final r in early) {
        expect(releaseStream(r, 'puts(-7 / 2)'),
            equals('NAME:puts LPAREN:( NUMBER:-7 SLASH:/ NUMBER:2 RPAREN:)'));
        expect(releaseStream(r, 'x = +1.5e3'),
            equals('NAME:x EQUALS:= FLOAT:+1.5e3'));
        expect(releaseStream(r, 'x = 1 -1'),
            equals('NAME:x EQUALS:= NUMBER:1 MINUS:- NUMBER:1'));
        expect(releaseStream(r, 'x = - 1'),
            equals('NAME:x EQUALS:= MINUS:- NUMBER:1'));
        expect(releaseStream(r, 'x = -0x1'),
            equals('NAME:x EQUALS:= NUMBER:-0 NAME:x1'));
      }
    });

    test('early numeric literals follow start_num', () {
      for (final r in early) {
        expect(releaseStream(r, '1_000 1__2 1_'),
            equals('NUMBER:1_000 NUMBER:1__2 NUMBER:1_'));
        expect(
            releaseStream(r, '0x1F 0x 017 09'),
            equals(
                'HEX_INTEGER:0x1F HEX_INTEGER:0x OCTAL_INTEGER:017 OCTAL_INTEGER:09'));
        expect(releaseStream(r, '0b1'), equals('NUMBER:0 NAME:b1'));
        expect(releaseStream(r, '1.5 1e5 1e 2e3.5 .5'),
            equals('FLOAT:1.5 FLOAT:1e5 FLOAT:1e FLOAT:2e3.5 FLOAT:.5'));
        expect(releaseStream(r, '1..5'), equals('NUMBER:1 DOT2:.. NUMBER:5'));
      }
    });

    test('early identifiers variables and symbols', () {
      for (final r in early) {
        expect(releaseStream(r, 'x = %Foo % Bar'),
            equals('NAME:x EQUALS:= CONSTANT:%Foo PERCENT:% NAME:Bar'));
        expect(releaseStream(r, '@a @@b'), equals('IVAR:@a AT:@ IVAR:@b'));
        expect(releaseStream(r, '\$_foo \$0 \$stdout \$'),
            equals('GVAR:\$_ NAME:foo GVAR:\$0 GVAR:\$stdout DOLLAR:\$'));
        expect(releaseStream(r, 'x = \\foo'),
            equals('NAME:x EQUALS:= BACKSLASH:\\ NAME:foo'));
        expect(releaseStream(r, 'x ? 1 : 2'),
            equals('NAME:x CHAR:?  NUMBER:1 COLON:: NUMBER:2'));
        expect(releaseStream(r, 'a.nil?(1)'),
            equals('NAME:a DOT:. KEYWORD:nil CHAR:?( NUMBER:1 RPAREN:)'));
        expect(releaseStream(r, 'puts(1)\n__END__ puts("x"'),
            equals('NAME:puts LPAREN:( NUMBER:1 RPAREN:) NEWLINE:\\n'));
      }
    });

    test('early keyword tables differ between 049 and 050', () {
      expect(releaseStream('0.49', 'func __FILE__'),
          equals('KEYWORD:func NAME:__FILE__'));
      expect(releaseStream('0.50', 'func __FILE__'),
          equals('NAME:func KEYWORD:__FILE__'));
      for (final r in early) {
        expect(releaseStream(r, 'resque protect using true'),
            equals('KEYWORD:resque KEYWORD:protect KEYWORD:using NAME:true'));
      }
      expect(releaseStream('0.49', '`'), equals('BACKTICK:`'));
      expect(() => tokenizeRubyAt('`ls`', '0.50', const FrontendBudgets()),
          throwsA(isA<RubyLexError>()));
    });

    test('gate safe navigation arrives in 2.3', () {
      for (final r in early) {
        expect(releaseStream(r, 'a&.b'),
            equals('NAME:a AMPERSAND:& DOT:. NAME:b'));
      }
      for (final r in modern) {
        expect(releaseStream(r, 'a&.b'),
            equals('NAME:a SAFE_NAVIGATION:&. NAME:b'));
      }
    });

    test('gate lambda arrow arrives in 1.9', () {
      for (final r in early) {
        expect(
            releaseStream(r, 'f = ->(x)'),
            equals(
                'NAME:f EQUALS:= MINUS:- GREATER_THAN:> LPAREN:( NAME:x RPAREN:)'));
      }
      for (final r in modern) {
        expect(releaseStream(r, 'f = ->(x)'),
            equals('NAME:f EQUALS:= LAMBDA:-> LPAREN:( NAME:x RPAREN:)'));
      }
    });

    test('gates for class variables radix prefixes and ternary', () {
      for (final r in modern) {
        expect(releaseStream(r, '@a @@b'), equals('IVAR:@a CVAR:@@b'));
        expect(
            releaseStream(r, '0b1 0o7 0d9 017 0_7 0x1F'),
            equals(
                'BINARY_INTEGER:0b1 OCTAL_INTEGER:0o7 DECIMAL_PREFIXED_INTEGER:0d9 OCTAL_INTEGER:017 OCTAL_INTEGER:0_7 HEX_INTEGER:0x1F'));
        expect(releaseStream(r, 'x ? 1 : 2'),
            equals('NAME:x QUESTION:? NUMBER:1 COLON:: NUMBER:2'));
        expect(releaseStream(r, 'x = :a'),
            equals('NAME:x EQUALS:= SYMBEG:: NAME:a'));
        for (final bad in ['1_', '1__2', '0x', '08', '0b2', '1r', '2i', '@1']) {
          expect(() => tokenizeRubyAt(bad, r, const FrontendBudgets()),
              throwsA(isA<RubyFrontendError>()),
              reason: '$r: `$bad`');
        }
      }
    });

    test('documented modern divergences', () {
      for (final r in modern) {
        expect(releaseStream(r, 'x!=y'), equals('FID:x! EQUALS:= NAME:y'));
        expect(
            releaseStream(r, 'x != y'), equals('NAME:x NOT_EQUALS:!= NAME:y'));
        expect(releaseStream(r, 'x = :@iv'),
            equals('NAME:x EQUALS:= COLON:: IVAR:@iv'));
        expect(releaseStream(r, 'x = 1\n?a'),
            equals('NAME:x EQUALS:= NUMBER:1 NEWLINE:\\n CHAR:?a'));
        expect(releaseStream(r, 'foo +1'), equals('NAME:foo PLUS:+ NUMBER:1'));
        expect(() => tokenizeRubyAt('x = 1if true', r, const FrontendBudgets()),
            throwsA(isA<RubyFrontendError>()));
        expect(() => tokenizeRubyAt("puts 'x'", r, const FrontendBudgets()),
            throwsA(isA<RubyFrontendError>()));
        expect(() => tokenizeRubyAt('puts /x/', r, const FrontendBudgets()),
            throwsA(isA<RubyFrontendError>()));
        expect(() => tokenizeRubyAt('puts <<A', r, const FrontendBudgets()),
            throwsA(isA<RubyFrontendError>()));
        expect(releaseStream(r, 'a / b'), equals('NAME:a SLASH:/ NAME:b'));
      }
      expect(releaseStream('0.49', 'x = 1\n-2'),
          equals('NAME:x EQUALS:= NUMBER:1 NEWLINE:\\n MINUS:- NUMBER:2'));
    });
  });
}
