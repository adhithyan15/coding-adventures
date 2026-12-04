/// Budgets, error channels, value semantics, and uncovered-edge
/// mirrors for the ruby-lexer lane.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

/// A [ParserOracle] that overrides nothing, exercising the base
/// defaults.
class _BareOracle extends ParserOracle {}

void main() {
  group('budgets', () {
    test('push refuses an over-long source and changes nothing', () {
      final lexer = RubyLexer('1.8');
      lexer.push('a' * 600000);
      try {
        lexer.push('b' * 500000);
        fail('expected a RubyLexBudget');
      } on RubyLexBudget catch (e) {
        expect(e.which, equals('source bytes'));
        expect(e.limit, equals(maxSourceBytes));
        expect(e.actual, equals(1100000));
        expect(
            e.toString(),
            equals(
                'ruby lexer: source bytes (1100000) exceed the limit of 1048576'));
      }
      // The refused call changed nothing: the remaining budget is intact.
      lexer.push('c' * 400000);
      lexer.finish();
      expect(lexer.drainTokens().last.type, equals(TokenType.eof));
    });

    test('for version refuses an over-long source with a typed error', () {
      try {
        tokenizeRubyForVersion('x' * (maxSourceBytes + 1), '3.3');
        fail('expected a RubyLexBudget');
      } on RubyLexBudget catch (e) {
        expect(e.which, equals('source bytes'));
        expect(e.limit, equals(maxSourceBytes));
        expect(e.actual, equals(maxSourceBytes + 1));
      }
    });

    test('tokenize ruby fails closed on an over-long source', () {
      final toks = tokenizeRuby('x' * (maxSourceBytes + 1));
      expect(toks.length, equals(2));
      final refusal = toks[0];
      expect(refusal.type, equals(TokenType.name));
      expect(
          refusal.value,
          equals(
              'ruby lexer: source bytes (1048577) exceed the limit of 1048576'));
      expect(refusal.line, equals(1));
      expect(refusal.column, equals(1));
      expect(refusal.typeName, equals(budgetRefusalTypeName));
      expect(refusal.flags, equals(TOKEN_SYNTHETIC));
      expect(sourceSpelling(refusal), isNull);
      expect(toks[1].type, equals(TokenType.eof));
    });

    test('with oracle fails closed on an over-long source', () {
      final toks =
          tokenizeRubyWithOracle('x' * (maxSourceBytes + 1), const NoLocals());
      expect(toks.length, equals(2));
      expect(toks[0].typeName, equals(budgetRefusalTypeName));
      expect(toks[1].type, equals(TokenType.eof));
    });

    test('diag reports an over-long source with a lex-error diagnostic', () {
      final (toks, diags) = tokenizeRubyDiag('x' * (maxSourceBytes + 1));
      expect(toks.length, equals(2));
      expect(toks[0].typeName, equals(budgetRefusalTypeName));
      expect(diags.length, equals(1));
      expect(
          diags[0].code,
          equals(
              'lex-error:ruby lexer: source bytes (1048577) exceed the limit of 1048576'));
      expect(diags[0].line, equals(1));
      expect(diags[0].column, equals(1));
    });
  });

  group('error and diagnostic values', () {
    test('budget errors compare by value', () {
      const a = RubyLexBudget(which: 'w', limit: 1, actual: 2);
      const b = RubyLexBudget(which: 'w', limit: 1, actual: 2);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a,
          isNot(equals(const RubyLexBudget(which: 'w', limit: 1, actual: 3))));
      expect(a, isNot(equals(const RubyLexFailure('x'))));
      expect(a, isNot(equals('not an error')));
    });

    test('lex failures compare by value and print the message', () {
      const a = RubyLexFailure('boom');
      expect(a, equals(const RubyLexFailure('boom')));
      expect(a.hashCode, equals(const RubyLexFailure('boom').hashCode));
      expect(a, isNot(equals(const RubyLexFailure('other'))));
      expect(a, isNot(equals('boom')));
      expect(a.toString(), equals('boom'));
    });

    test('diagnostics compare by value', () {
      const a = Diagnostic(code: 'c', line: 1, column: 2);
      expect(a, equals(const Diagnostic(code: 'c', line: 1, column: 2)));
      expect(a.hashCode,
          equals(const Diagnostic(code: 'c', line: 1, column: 2).hashCode));
      expect(a, isNot(equals(const Diagnostic(code: 'c', line: 1, column: 3))));
      expect(a, isNot(equals('c')));
      expect(a.toString(), equals('Diagnostic(c at 1:2)'));
    });
  });

  group('test-support surface', () {
    test('engine trace limit round trips', () {
      final lexer = RubyLexer('1.8');
      expect(lexer.engineTraceLimit, equals(4096));
      lexer.engineTraceLimit = 7;
      expect(lexer.engineTraceLimit, equals(7));
    });

    test('era reads back the construction version', () {
      expect(RubyLexer('2.3').era, equals('2.3'));
      expect(RubyLexer('').era, equals('1.8'));
    });

    test('fusion pipeline tolerates a short whitespace flag list', () {
      // The flags default to false past the end; a short list must
      // not break the sweep.
      final lexer = RubyLexer('3.3');
      lexer.push('a&.b 1..2 2r\n');
      lexer.drainMachine();
      final toks = lexer.drainTokens();
      lexer.tokens = toks;
      lexer.whitespaceBeforeToken = [];
      lexer.runEraTokenFusions((_, __) {});
      expect(
          lexer.tokens.any((t) => t.type == TokenType.name && t.value == '&.'),
          isTrue);
    });
  });

  group('oracle defaults', () {
    test('base oracle answers no to everything', () {
      final oracle = _BareOracle();
      expect(oracle.isLocal('x'), isFalse);
      expect(oracle.inDef(), isFalse);
      expect(oracle.inBlock(), isFalse);
      expect(oracle.inLambda(), isFalse);
      expect(oracle.inClassBody(), isFalse);
    });

    test('static locals answers no outside its set', () {
      final oracle = StaticLocals();
      expect(oracle.inDef(), isFalse);
      expect(oracle.inBlock(), isFalse);
      expect(oracle.inLambda(), isFalse);
      expect(oracle.inClassBody(), isFalse);
    });

    test('no locals answers no to scope queries', () {
      const oracle = NoLocals();
      expect(oracle.inDef(), isFalse);
      expect(oracle.inBlock(), isFalse);
      expect(oracle.inLambda(), isFalse);
      expect(oracle.inClassBody(), isFalse);
    });
  });

  group('method-name super', () {
    test('super after def alias undef takes no statement end', () {
      for (final kw in ['def', 'alias', 'undef']) {
        final toks = tokenizeRubyForVersion('$kw super\nputs 1\nend', '3.0');
        final at = toks.indexWhere(
            (t) => t.type == TokenType.keyword && t.value == 'super');
        expect(at, isNot(equals(-1)), reason: kw);
        expect(toks[at + 1].type, equals(TokenType.newline), reason: kw);
      }
    });
  });

  group('heredoc edges', () {
    test('tilde heredoc with a blank body line', () {
      final toks = tokenizeRuby('x = <<~EOF\n  two\n\n    four\n  EOF\n');
      final here = [
        for (final t in toks)
          if (t.type == TokenType.string && t.value.startsWith('<<')) t.value,
      ];
      // Reference-verified: the blank line is preserved as-is and
      // does not contribute to the common prefix (2 spaces).
      expect(here, equals(['<<~EOF\ntwo\n\n  four\nEOF']));
    });

    test('tilde heredoc with crlf endings', () {
      final (toks, diags) =
          tokenizeRubyDiag('x = <<~EOF\r\n  body\r\n  EOF\r\n');
      final here = [
        for (final t in toks)
          if (t.type == TokenType.string && t.value.startsWith('<<')) t.value,
      ];
      // Reference-verified: `\r` defeats the terminator match, so the
      // heredoc is unterminated; the prefix computation still strips
      // the `\r` per line before measuring.
      expect(here, equals(['<<~EOF\nbody\r\nEOF\r\nEOF']));
      expect(diags.any((d) => d.code == 'unterminated-heredoc'), isTrue);
    });

    test('carriage-return escape in strings', () {
      final toks = tokenizeRuby('x = "a\\rb\\tc"\n');
      final strings = [
        for (final t in toks)
          if (t.type == TokenType.string) t.value,
      ];
      expect(strings, equals(['a\rb\tc']));
    });
  });
}
