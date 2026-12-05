/// Mirrors of `tests/release_probes.rs`: release tables, budgets,
/// hostile inputs, and the legacy/release CST skeleton agreement.
library;

import 'dart:io';

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart'
    show tokenGrammarForRelease, grammarClassForRelease;
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'test_support.dart';

/// Parse, throwing on failure (tests assert the error separately).
RubyParse parseAt(String release, String source) =>
    parseRubyAt(source, release, const FrontendBudgets());

bool _isControl(int rune) => rune <= 0x1F || (rune >= 0x7F && rune <= 0x9F);

void main() {
  group('release probes', () {
    test('supported releases are exactly the paired inventory rows', () {
      final paired = [
        for (final row in inventoryRows())
          if (row[5] != 'none' || row[4] != 'pending') row[0],
      ];
      expect(supportedParserReleases(), equals(paired));
      expect(supportedParserReleases(),
          equals(['0.49', '0.50', '3.3.5', '3.3.6', '3.3.7']));
      for (final release in supportedParserReleases()) {
        expect(tokenGrammarForRelease(release), isNotNull, reason: release);
        expect(releaseParserGrammar(release), isNotNull, reason: release);
        expect(releaseGrammarClasses(release), isNotNull, reason: release);
      }
    });

    test('every paired row claims stage p for rb int puts', () {
      for (final row in inventoryRows()) {
        final release = row[0];
        if (!supportedParserReleases().contains(release)) continue;
        final status = row[4];
        final stage = row[5];
        final subset = row[6];
        expect(status, equals('partial'), reason: release);
        expect(stage, equals('P'), reason: release);
        expect(subset, equals('rb-int-puts'), reason: release);
      }
    });

    test('pair headers cite their inventory row', () {
      final byRelease = {
        for (final row in inventoryRows()) row[0]: row,
      };
      for (final release in supportedParserReleases()) {
        final row = byRelease[release]!;
        final date = row[1];
        final ref = row[2].split('/').last;
        final sha = row[3].substring(0, 8);
        for (final kind in ['tokens', 'grammar']) {
          final text =
              File('test/fixtures/pairs/ruby$release.$kind').readAsStringSync();
          final headers = text
              .split('\n')
              .takeWhile((line) => line.startsWith('#'))
              .toList();
          expect(headers.any((h) => h.contains(date)), isTrue,
              reason: '$release.$kind');
          expect(headers.any((h) => h.contains(ref)), isTrue,
              reason: '$release.$kind');
          expect(headers.any((h) => h.contains(sha)), isTrue,
              reason: '$release.$kind');
          final header = headers.firstWhere((h) => h.contains('Ruby $release'));
          expect(header.split(RegExp(r'\s+')).length, greaterThanOrEqualTo(5),
              reason: '$release.$kind');
        }
      }
    });

    test('deduplicated classes follow the evidence', () {
      String tokenClass(String r) => releaseGrammarClasses(r)!.$1;
      String grammarClass(String r) => releaseGrammarClasses(r)!.$2;
      expect(tokenClass('0.49'), isNot(equals(tokenClass('0.50'))));
      for (final pair in [
        ['3.3.5', '3.3.6'],
        ['3.3.6', '3.3.7'],
      ]) {
        expect(tokenClass(pair[0]), equals(tokenClass(pair[1])));
        expect(grammarClass(pair[0]), equals(grammarClass(pair[1])));
      }
      expect(grammarClass('0.49'), equals(grammarClass('0.50')));
      expect(tokenClass('0.49'), equals(grammarClassForRelease('0.49')));
      expect(tokenClass('3.3.5'), equals(grammarClassForRelease('3.3.5')));
      expect(releaseGrammarClasses('2.7.8'), isNull);
      expect(tokenGrammarForRelease('2.7.8'), isNull);
      expect(releaseParserGrammar('2.7.8'), isNull);
    });

    test('release selection is exact and typed', () {
      expect(parseAt('3.3.6', 'puts(1)\n').release, equals('3.3.6'));
      expect(parseAt('3.3.6', 'puts(1)\n').ast.ruleName, equals('program'));
      expect(resolveRubyRelease(null), equals('3.3.6'));
      try {
        resolveRubyRelease('');
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested, equals(''));
        expect(e.suggestions, isEmpty);
      }
      try {
        resolveRubyRelease('3.3.4');
        fail('expected ReleaseNotAvailable');
      } on RubyReleaseNotAvailable catch (e) {
        expect(e.release, equals('3.3.4'));
        expect(e.stage, equals('none'));
      }
      for (final bad in ['3.3', '3.3.6 ', '2.7.8', 'ruby-3.3.6', '3.3.6 ']) {
        try {
          resolveRubyRelease(bad);
          fail('expected failure for `$bad`');
        } on RubyFrontendError {
          // Expected: unknown or unpaired.
        }
      }
      final thirtyThree = (() {
        try {
          resolveRubyRelease('3.3');
          fail('expected UnknownRelease');
        } on RubyUnknownRelease catch (e) {
          return e;
        }
      })();
      expect(thirtyThree.suggestions, isNotEmpty);
      expect(thirtyThree.suggestions.length, lessThanOrEqualTo(5));
      expect(thirtyThree.suggestions.every((s) => s.startsWith('3.3')), isTrue);
      final long = '3.3.6' + 'x' * 10000;
      try {
        resolveRubyRelease(long);
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested.length, lessThan(100));
        expect(e.suggestions, isEmpty);
      }
      // Control characters in a request are escaped, never echoed
      // raw, so an injection cannot forge a second log line.
      final control = 'x\nINFO: ok\x1b[2J';
      try {
        resolveRubyRelease(control);
        fail('expected UnknownRelease');
      } on RubyUnknownRelease catch (e) {
        expect(e.requested, equals(r'x\nINFO: ok\u{1b}[2J'));
        expect(e.toString().runes.any(_isControl), isFalse,
            reason: 'control leaked into display: $e');
      }
      try {
        tokenizeRubyAt(
            'puts 1', '3.3.6', const FrontendBudgets(maxSourceBytes: 4));
        fail('expected BudgetExceeded');
      } on RubyBudgetExceeded catch (e) {
        expect(e.release, equals('3.3.6'));
        expect(e.which, equals('source bytes'));
        expect(e.limit, equals(4));
      }
      try {
        tokenizeRubyAt('puts 1', '3.3.6', const FrontendBudgets(maxTokens: 1));
        fail('expected BudgetExceeded');
      } on RubyBudgetExceeded catch (e) {
        expect(e.which, equals('tokens'));
      }
      try {
        parseRubyAt(
            'puts 1', '3.3.6', const FrontendBudgets(maxSourceBytes: 0));
        fail('expected BudgetExceeded');
      } on RubyBudgetExceeded catch (e) {
        expect(e.which, equals('source bytes'));
      }
    });

    test('every error names the release and a one based position', () {
      try {
        parseAt('3.3.6', 'puts(1)\nputs("x")');
        fail('expected Lex');
      } on RubyLexError catch (e) {
        expect(e.release, equals('3.3.6'));
        expect(e.line, equals(2));
        expect(e.column, equals(6));
        // Divergence: the Dart engine is payload-blind by design
        // (Standing Rule #20); the reference echoes the character:
        // `Unexpected sequence '"''`.
        expect(e.message, equals('Unexpected sequence.'));
      }
      try {
        parseAt('0.49', 'puts(1)\nputs 2');
        fail('expected Parse');
      } on RubyParseError catch (e) {
        expect(e.release, equals('0.49'));
        expect(e.line, equals(2));
        expect(e.column, greaterThanOrEqualTo(1));
        expect(e.message.startsWith('Expected '), isTrue, reason: e.message);
        expect(e.toString().startsWith('Ruby 0.49 parse error at 2:'), isTrue);
      }
    });

    test('rb int puts probes for every release', () {
      const positiveAll = [
        'puts(1 + 2)',
        'puts(3 * 4)',
        'puts(-7 / 2)',
        'puts()',
        'puts(1, 2)',
        'puts(1 + 2, -7 / 2, 3 * 4)',
        'puts((2))',
        'puts(- 3)',
        'puts(2 * -3)',
        'puts(1 +\n2 *\n3)',
        'puts(\n1,\n2)',
        'puts(1); puts(2)',
        '\n\nputs(1)\n\n',
        'puts(1) # comment\nputs(2)\n',
        'puts(1 + \\\n 2)',
        'puts(1_000)',
        'puts(7 % 3)',
        'puts(-7 % 2 * 3 / 4)',
        'puts(1 %\n2)',
      ];
      const positiveModern = [
        'puts 1 + 2',
        'puts(1\n)',
        'puts 1, 2',
        'puts(1);;puts(2)',
        ';puts(1)',
        'puts(+2)',
        'puts(\n)',
      ];
      const negativeAll = [
        'puts(',
        'puts(1,)',
        'puts(1) puts(2)',
        'puts(1)(2)',
        'puts(1 +)',
        'puts(0x10)',
        'puts(1.5)',
        'puts(1) +',
        '1 + 2',
        'puts("1")',
        'puts(1 %)',
        'puts(% 2)',
      ];
      const negativeModern = [
        'puts -1',
        'puts 1 if x',
        'puts(?a)',
      ];
      const negativeEarly = [
        'puts 1 + 2',
        'puts(1\n)',
        'puts 1, 2',
      ];
      var checked = 0;
      for (final release in supportedParserReleases()) {
        final early = release.startsWith('0.');
        for (final source in [
          ...positiveAll,
          if (!early) ...positiveModern,
        ]) {
          RubyParse parsed;
          try {
            parsed = parseAt(release, source);
          } on RubyFrontendError catch (e) {
            fail('$release: `$source` rejected: $e');
          }
          expect(parsed.ast.ruleName, equals('program'));
          checked++;
        }
        for (final source in [
          ...negativeAll,
          ...(early ? negativeEarly : negativeModern),
        ]) {
          try {
            parseAt(release, source);
          } on RubyParseError {
            checked++;
            continue;
          } on RubyLexError {
            checked++;
            continue;
          }
          fail('$release: `$source` accepted');
        }
      }
      expect(checked, greaterThanOrEqualTo(5 * 29));
    });

    test('release cst keeps the iir compiler rule names', () {
      for (final source in [
        'puts(1 + 2, -7 / 2)',
        'puts((3) * 4)',
        'puts 5 - 6',
      ]) {
        final legacy = skeleton(parseRuby(source));
        for (final release in supportedParserReleases()) {
          RubyParse parsed;
          try {
            parsed = parseAt(release, source);
          } on RubyFrontendError {
            // `puts 5 - 6` is not 1994 syntax (no command calls).
            expect(
                release.startsWith('0.') && source.startsWith('puts '), isTrue,
                reason: '$release: $source');
            continue;
          }
          final current = skeleton(parsed.ast);
          if (release.startsWith('0.') && source.contains('-7')) {
            // yylex folds `-7` into one INTEGER in expression-start
            // position, so that factor is a single NUMBER token.
            expect(current, contains("'-7'"), reason: '$release: $current');
            continue;
          }
          expect(current, equals(legacy), reason: '$release: $source');
        }
      }
    });

    test('hostile probes return errors', () {
      // The reference runs these in a child process so a stack
      // overflow or abort fails the child, not the harness. Dart
      // raises StackOverflowError (catchable) instead of aborting,
      // and the depth guard converts nesting to BudgetExceeded, so
      // they run in-process here with identical assertions.
      const budgets = FrontendBudgets();
      final nul = String.fromCharCode(0);
      final soh = String.fromCharCode(1);
      final euro = String.fromCharCode(0x20ac);
      for (final release in supportedParserReleases()) {
        final deep = 'puts(${'(' * 5000}1${')' * 5000})';
        try {
          parseRubyAt(deep, release, budgets);
          fail('expected BudgetExceeded');
        } on RubyBudgetExceeded catch (e) {
          expect(e.which, equals('parser rule depth'));
        }
        final big = 'puts(${'1' * (64 * 1024)})';
        try {
          parseRubyAt(big, release, budgets);
          fail('expected BudgetExceeded');
        } on RubyBudgetExceeded catch (e) {
          expect(e.which, equals('source bytes'));
          expect(e.limit, equals(65536));
        }
        final chain = 'puts(1${' + 1' * 15000})';
        expect(chain.length, lessThan(64 * 1024));
        try {
          parseRubyAt(chain, release, budgets);
        } on RubyFrontendError {
          // Parses or fails cleanly; must not recurse per operator.
        }
        for (final junk in [
          'puts(1 + ',
          'puts(((( ',
          '$nul$soh',
          '$euro$euro$euro puts 1',
          'puts(1) \\',
        ]) {
          try {
            parseRubyAt(junk, release, budgets);
            fail('$release: `$junk` accepted');
          } on RubyFrontendError {
            // Ordinary errors.
          }
        }
        const trusted = FrontendBudgets(
            maxSourceBytes: 9223372036854775807,
            maxRuleDepth: 9223372036854775807,
            maxTokens: 9223372036854775807);
        try {
          parseRubyAt(deep, release, trusted);
          fail('expected BudgetExceeded');
        } on RubyBudgetExceeded catch (e) {
          expect(e.which, equals('parser rule depth'));
          expect(e.limit, equals(180));
        }
      }
    });

    test('token budget refuses dense input before parsing', () {
      const budgets = FrontendBudgets();
      for (final release in ['0.49', '3.3.6']) {
        // `puts(1,1,...)`: two tokens per three bytes, well inside 64 KiB.
        final dense = 'puts(1${',1' * 20000})';
        expect(dense.length, lessThan(defaultMaxSourceBytes));
        try {
          parseRubyAt(dense, release, budgets);
          fail('expected BudgetExceeded');
        } on RubyBudgetExceeded catch (e) {
          expect(e.which, equals('tokens'));
          expect(e.limit, equals(defaultMaxTokens));
        }
        try {
          tokenizeRubyAt(dense, release, budgets);
          fail('expected BudgetExceeded');
        } on RubyBudgetExceeded catch (e) {
          expect(e.which, equals('tokens'));
        }
        // A trusted caller can raise the budget, but only to the ceiling.
        const trusted = FrontendBudgets(maxTokens: 9223372036854775807);
        final (_, tokens) = tokenizeRubyAt(dense, release, trusted);
        expect(tokens.length, greaterThan(defaultMaxTokens));
        expect(tokens.length, lessThanOrEqualTo(maxTrustedTokens));
      }
      expect(maxTrustedSourceBytes, equals(1024 * 1024));
    });
  });
}
