/// Error values, budgets, truncation, and entry-point failures.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart'
    show maxSourceBytes;
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

void main() {
  group('error values', () {
    test('unknown release compares and prints by value', () {
      const a =
          RubyUnknownRelease(requested: '3.3', suggestions: ['3.3.5', '3.3.6']);
      const b =
          RubyUnknownRelease(requested: '3.3', suggestions: ['3.3.5', '3.3.6']);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(),
          equals('unknown Ruby release "3.3" (did you mean 3.3.5, 3.3.6?)'));
      expect(
          a,
          isNot(equals(const RubyUnknownRelease(
              requested: '3.3', suggestions: ['3.3.5']))));
      expect(
          a,
          isNot(equals(const RubyUnknownRelease(
              requested: '3.4', suggestions: ['3.3.5', '3.3.6']))));
      expect(a, isNot(equals('not an error')));
      const bare = RubyUnknownRelease(requested: 'xx', suggestions: []);
      expect(bare.toString(), equals('unknown Ruby release "xx"'));
    });

    test('not available compares and prints by value', () {
      const a = RubyReleaseNotAvailable(release: '2.7.8', stage: 'none');
      const b = RubyReleaseNotAvailable(release: '2.7.8', stage: 'none');
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(),
          equals('Ruby 2.7.8 has no grammar pair yet (grammar_stage none)'));
      expect(
          a,
          isNot(equals(
              const RubyReleaseNotAvailable(release: '2.7.8', stage: 'P'))));
      expect(
          a,
          isNot(equals(
              const RubyReleaseNotAvailable(release: '3.4', stage: 'none'))));
      expect(a, isNot(equals('not an error')));
    });

    test('budget exceeded compares and prints by value', () {
      const a = RubyBudgetExceeded(release: '3.3.6', which: 'tokens', limit: 4);
      const b = RubyBudgetExceeded(release: '3.3.6', which: 'tokens', limit: 4);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(), equals('Ruby 3.3.6: tokens exceeds the limit of 4'));
      expect(
          a,
          isNot(equals(const RubyBudgetExceeded(
              release: '3.3.6', which: 'tokens', limit: 5))));
      expect(
          a,
          isNot(equals(const RubyBudgetExceeded(
              release: '3.3.6', which: 'source bytes', limit: 4))));
      expect(
          a,
          isNot(equals(const RubyBudgetExceeded(
              release: '0.49', which: 'tokens', limit: 4))));
      expect(a, isNot(equals('not an error')));
    });

    test('lex error compares and prints by value', () {
      const a =
          RubyLexError(release: '3.3.6', line: 2, column: 6, message: 'm');
      const b =
          RubyLexError(release: '3.3.6', line: 2, column: 6, message: 'm');
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(), equals('Ruby 3.3.6 lex error at 2:6: m'));
      expect(
          a,
          isNot(equals(const RubyLexError(
              release: '3.3.6', line: 2, column: 6, message: 'n'))));
      expect(
          a,
          isNot(equals(const RubyLexError(
              release: '3.3.6', line: 2, column: 7, message: 'm'))));
      expect(
          a,
          isNot(equals(const RubyLexError(
              release: '3.3.6', line: 3, column: 6, message: 'm'))));
      expect(
          a,
          isNot(equals(const RubyLexError(
              release: '0.49', line: 2, column: 6, message: 'm'))));
      expect(a, isNot(equals('not an error')));
    });

    test('parse error compares and prints by value', () {
      const a =
          RubyParseError(release: '0.49', line: 2, column: 6, message: 'm');
      const b =
          RubyParseError(release: '0.49', line: 2, column: 6, message: 'm');
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a.toString(), equals('Ruby 0.49 parse error at 2:6: m'));
      expect(
          a,
          isNot(equals(const RubyParseError(
              release: '0.49', line: 2, column: 6, message: 'n'))));
      expect(
          a,
          isNot(equals(const RubyParseError(
              release: '0.49', line: 2, column: 7, message: 'm'))));
      expect(
          a,
          isNot(equals(const RubyParseError(
              release: '3.3.6', line: 2, column: 6, message: 'm'))));
      expect(a, isNot(equals('not an error')));
    });

    test('budgets compare and print by value', () {
      const a = FrontendBudgets();
      const b = FrontendBudgets(
          maxSourceBytes: 65536, maxRuleDepth: 180, maxTokens: 16384);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a, equals(FrontendBudgets.untrusted));
      expect(a.toString(),
          equals('FrontendBudgets(source: 65536, depth: 180, tokens: 16384)'));
      expect(a, isNot(equals(const FrontendBudgets(maxSourceBytes: 1))));
      expect(a, isNot(equals(const FrontendBudgets(maxRuleDepth: 1))));
      expect(a, isNot(equals(const FrontendBudgets(maxTokens: 1))));
      expect(a, isNot(equals('not budgets')));
    });
  });

  group('entry failures', () {
    test('create parser fails closed over budget', () {
      try {
        createRubyParser(' ' * (maxSourceBytes + 1));
        fail('expected StateError');
      } on StateError catch (e) {
        expect(
            e.message,
            equals('ruby lexer failed while creating the parser: "ruby lexer: '
                'source bytes (${maxSourceBytes + 1}) exceed the limit of '
                '$maxSourceBytes"'));
      }
    });

    test('try create surfaces the lexer message', () {
      try {
        tryCreateRubyParser(' ' * (maxSourceBytes + 1));
        fail('expected String');
      } on String catch (e) {
        expect(
            e,
            equals(
                'ruby lexer: source bytes (${maxSourceBytes + 1}) exceed the limit of $maxSourceBytes'));
      }
    });

    test('nul in a release id echoes escaped', () {
      try {
        resolveRubyRelease('x\u{0}y');
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested, equals('x\\0y'));
      }
    });

    test('truncate cuts multibyte ids at a rune boundary', () {
      // 40 e-acutes = 80 bytes: truncated to 64 bytes = 32 runes.
      final id = 'é' * 40;
      try {
        resolveRubyRelease(id);
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested, equals('${'é' * 32}...'));
      }
      // 20 astral chars = 80 bytes: truncated to 16 runes.
      final astral = '\u{1f600}' * 20;
      try {
        resolveRubyRelease(astral);
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested, equals('${'\u{1f600}' * 16}...'));
      }
    });
  });
}
