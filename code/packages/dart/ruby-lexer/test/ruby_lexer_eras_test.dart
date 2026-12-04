/// Mirrors of the reference `ruby-lexer` unit suite: version dispatch,
/// era-gated fusions (lambda, safe-nav, suffixes, ranges, numbered
/// params), flag bits, and hash uniformity (Phases 4–4h).
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

/// Non-EOF values of [toks], in order.
List<String> contentValues(List<Token> toks) => [
      for (final t in toks)
        if (t.type != TokenType.eof) t.value,
    ];

/// Non-EOF types of [toks], in order.
List<String> contentKinds(List<Token> toks) => [
      for (final t in toks)
        if (t.type != TokenType.eof) t.type,
    ];

bool hasEndlessRangeFlag(Token t) => ((t.flags ?? 0) & endlessRangeFlag) != 0;

bool hasNumberedParamFlag(Token t) =>
    ((t.flags ?? 0) & numberedBlockParamFlag) != 0;

void main() {
  group('phase 4 version dispatch', () {
    test('for version accepts all eras', () {
      const src = 'x = 1 + 2\n';
      for (final v in eraVersions) {
        final toks = tokenizeRubyForVersion(src, v);
        expect(
            contentKinds(toks),
            equals([
              TokenType.name,
              TokenType.equals,
              TokenType.number,
              TokenType.plus,
              TokenType.number,
              TokenType.newline,
            ]),
            reason: 'version $v produced unexpected token stream');
      }
    });

    test('for version rejects unknown', () {
      try {
        tokenizeRubyForVersion('x\n', '5.0');
        fail('expected a RubyLexFailure');
      } on RubyLexFailure catch (e) {
        expect(e.toString(), contains('not a recognized Ruby era'));
      }
    });
  });

  group('phase 4b lambda arrow', () {
    test('era 1.9.1 fuses lambda arrow', () {
      final toks = tokenizeRubyForVersion('->(a)', '1.9.1');
      final vals = contentValues(toks);
      expect(vals, contains('->'),
          reason: 'expected fused `->` token, got $vals');
      expect(vals, isNot(contains('-')));
      expect(vals, isNot(contains('>')));
    });

    test('era 1.8 does not fuse lambda arrow', () {
      final toks = tokenizeRubyForVersion('->(a)', '1.8');
      final vals = contentValues(toks);
      expect(vals, isNot(contains('->')), reason: '1.8 must not fuse `->`');
      expect(vals, contains('-'));
      expect(vals, contains('>'));
    });

    test('era 1.9.1 does not fuse minus greater with whitespace between', () {
      final toks = tokenizeRubyForVersion('1 - > 2', '1.9.1');
      expect(contentValues(toks), isNot(contains('->')));
    });

    test('era 2.3 inherits lambda arrow from 1.9.1', () {
      for (final era in ['2.0', '2.3', '2.7', '3.0', '3.3']) {
        final toks = tokenizeRubyForVersion('->(a)', era);
        expect(contentValues(toks), contains('->'),
            reason: 'era $era should inherit lambda-arrow fusion');
      }
    });
  });

  group('phase 4c safe navigation', () {
    test('era 2.3 fuses safe nav', () {
      final toks = tokenizeRubyForVersion('a&.b', '2.3');
      final vals = contentValues(toks);
      expect(vals, contains('&.'),
          reason: 'expected fused `&.` token, got $vals');
      expect(vals, isNot(contains('&')));
    });

    test('era 1.8 does not fuse safe nav', () {
      final toks = tokenizeRubyForVersion('a&.b', '1.8');
      final vals = contentValues(toks);
      expect(vals, isNot(contains('&.')), reason: '1.8 must not fuse `&.`');
      expect(vals, contains('&'));
      expect(vals, contains('.'));
    });

    test('era 2.3 does not fuse amp dot with whitespace between', () {
      final toks = tokenizeRubyForVersion('a & .b', '2.3');
      expect(contentValues(toks), isNot(contains('&.')));
    });

    test('era 3.3 inherits safe nav from 2.3', () {
      for (final era in ['2.5', '2.7', '3.0', '3.3']) {
        final toks = tokenizeRubyForVersion('a&.b', era);
        expect(contentValues(toks), contains('&.'),
            reason: 'era $era should inherit safe-nav fusion');
      }
    });

    test('era 2.1 does not fuse safe nav yet', () {
      final toks = tokenizeRubyForVersion('a&.b', '2.1');
      expect(contentValues(toks), isNot(contains('&.')),
          reason: '2.1 should NOT fuse `&.`');
    });
  });

  group('phase 4g percent i arrays', () {
    test('era 2.0 lexes percent i array', () {
      final toks = tokenizeRubyForVersion('%i[a b c]', '2.0');
      final strings = [
        for (final t in toks)
          if (t.type == TokenType.string) t.value,
      ];
      expect(strings, equals(['%i[a b c]']));
    });

    test('era 2.0 lexes percent big i array', () {
      final toks = tokenizeRubyForVersion('%I[a b c]', '2.0');
      final strings = [
        for (final t in toks)
          if (t.type == TokenType.string) t.value,
      ];
      expect(strings, equals(['%I[a b c]']));
    });

    test('percent i unterminated records diagnostic', () {
      final (toks, diags) = tokenizeRubyDiag('%i[a b c');
      expect(diags.any((d) => d.code == 'unterminated_percent_i'), isTrue);
      expect(toks, isNotEmpty);
    });

    test('percent modulo still works', () {
      final toks = tokenizeRubyForVersion('5 % 2', '2.0');
      expect(contentValues(toks), contains('%'));
    });
  });

  group('phase 4f numeric suffixes', () {
    test('era 2.1 fuses rational suffix', () {
      final toks = tokenizeRubyForVersion('2r + 3r', '2.1');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['2r', '3r']));
    });

    test('era 2.1 fuses complex suffix', () {
      final toks = tokenizeRubyForVersion('4i', '2.1');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['4i']));
    });

    test('era 2.0 does not fuse numeric suffixes', () {
      final toks = tokenizeRubyForVersion('2r', '2.0');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['2']));
      expect(
          toks.any((t) => t.type == TokenType.name && t.value == 'r'), isTrue,
          reason: '2.0 should leave `r` as a separate Name');
    });

    test('era 2.1 does not fuse with whitespace before suffix', () {
      final toks = tokenizeRubyForVersion('2 r', '2.1');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['2']));
    });

    test('era 2.1 does not fuse with unrelated suffix', () {
      final toks = tokenizeRubyForVersion('2x', '2.1');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['2']));
    });
  });

  group('phase 4e ranges', () {
    test('range dotdot fuses unconditionally', () {
      for (final era in ['1.0', '1.8', '2.0', '3.3']) {
        final toks = tokenizeRubyForVersion('1..5', era);
        final vals = contentValues(toks);
        expect(vals, contains('..'),
            reason: 'era $era should fuse `..` (got $vals)');
        expect(vals.where((v) => v == '.').length, equals(0));
      }
    });

    test('range dotdotdot fuses unconditionally', () {
      final toks = tokenizeRubyForVersion('1...5', '1.8');
      final vals = contentValues(toks);
      expect(vals, contains('...'));
      expect(vals, isNot(contains('..')));
    });

    test('era 2.6 flags endless range before rparen', () {
      final toks = tokenizeRubyForVersion('(1..)', '2.6');
      expect(toks.any((t) => t.value == '..' && hasEndlessRangeFlag(t)), isTrue,
          reason: 'expected endless-range flag on `..`');
    });

    test('era 2.3 does not flag endless range', () {
      final toks = tokenizeRubyForVersion('(1..)', '2.3');
      expect(toks.any(hasEndlessRangeFlag), isFalse,
          reason: '2.3 must not flag endless ranges');
    });

    test('era 2.6 does not flag normal range', () {
      final toks = tokenizeRubyForVersion('1..5', '2.6');
      expect(toks.any(hasEndlessRangeFlag), isFalse,
          reason: 'normal range must not get endless flag');
    });

    test('era 2.6 flags endless range before newline and comma', () {
      for (final src in ['1..\n', 'x = [1.., 2]\n']) {
        final toks = tokenizeRubyForVersion(src, '2.6');
        expect(
            toks.any((t) => t.value == '..' && hasEndlessRangeFlag(t)), isTrue,
            reason: 'expected endless-range flag in source `$src`');
      }
    });
  });

  group('phase 4d numbered block params', () {
    test('era 2.7 flags underscore digit names', () {
      final toks = tokenizeRubyForVersion('_1 + _2', '2.7');
      final flagged = [
        for (final t in toks)
          if (hasNumberedParamFlag(t)) t.value,
      ];
      expect(flagged, equals(['_1', '_2']));
    });

    test('era 2.6 does not flag underscore digit names', () {
      final toks = tokenizeRubyForVersion('_1 + _2', '2.6');
      expect(toks.any(hasNumberedParamFlag), isFalse,
          reason: '2.6 must not flag _N tokens');
    });

    test('era 2.7 does not flag other underscore names', () {
      final toks = tokenizeRubyForVersion('_foo + _ + _0 + _10', '2.7');
      expect(toks.any(hasNumberedParamFlag), isFalse,
          reason: 'lexemes other than `_1`..`_9` must not get the flag');
    });

    test('ruby lexer flags do not collide with base lexer flags', () {
      const baseFlags = TOKEN_PRECEDED_BY_NEWLINE |
          TOKEN_CONTEXT_KEYWORD |
          TOKEN_PRECEDED_BY_SPACE |
          TOKEN_SYNTHETIC;
      expect(numberedBlockParamFlag & baseFlags, equals(0),
          reason: 'NUMBERED flag must not collide with base lexer flags');
      expect(endlessRangeFlag & baseFlags, equals(0),
          reason: 'ENDLESS flag must not collide with base lexer flags');
      expect(numberedBlockParamFlag & endlessRangeFlag, equals(0),
          reason: 'Ruby-specific flags must be disjoint');
    });

    test('token with newline flag is not flagged as numbered param', () {
      const token = Token(
          type: TokenType.name,
          value: '_1',
          line: 2,
          column: 1,
          flags: TOKEN_PRECEDED_BY_NEWLINE);
      expect(hasNumberedParamFlag(token), isFalse);
    });

    test('token with context keyword flag is not flagged as endless range', () {
      const token = Token(
          type: TokenType.name,
          value: '..',
          line: 1,
          column: 1,
          flags: TOKEN_CONTEXT_KEYWORD);
      expect(hasEndlessRangeFlag(token), isFalse);
    });

    test('ruby flags coexist with base lexer gap flags', () {
      const base = TOKEN_PRECEDED_BY_SPACE | TOKEN_PRECEDED_BY_NEWLINE;
      const combined = base | numberedBlockParamFlag;
      expect(combined & numberedBlockParamFlag, isNot(equals(0)));
      expect(combined & TOKEN_PRECEDED_BY_NEWLINE, isNot(equals(0)));
      expect(combined & TOKEN_PRECEDED_BY_SPACE, isNot(equals(0)));
      expect(combined & TOKEN_CONTEXT_KEYWORD, equals(0));
      expect(combined & endlessRangeFlag, equals(0));
    });

    test('endless range flag does not set context keyword flag', () {
      final toks = tokenizeRubyForVersion('(1..)', '2.6');
      final dotdot = toks.firstWhere((t) => t.value == '..');
      expect(hasEndlessRangeFlag(dotdot), isTrue);
      expect((dotdot.flags ?? 0) & TOKEN_CONTEXT_KEYWORD, equals(0));
    });

    test('era 3.3 inherits numbered block param flag', () {
      for (final era in ['2.7', '3.0', '3.3']) {
        final toks = tokenizeRubyForVersion('_1', era);
        expect(toks.any(hasNumberedParamFlag), isTrue,
            reason: 'era $era should flag _1');
      }
    });

    test('numbered block param lexemes classify correctly', () {
      // Behavioral mirror of the private `is_numbered_block_param`
      // unit test: the 2.7 flag fires exactly for `_1`..`_9`.
      for (final lexeme in ['_1', '_5', '_9']) {
        final toks = tokenizeRubyForVersion(lexeme, '2.7');
        expect(toks.any((t) => t.value == lexeme && hasNumberedParamFlag(t)),
            isTrue,
            reason: lexeme);
      }
      for (final lexeme in ['_0', '_10', '_', '_a', '_1a']) {
        final toks = tokenizeRubyForVersion(lexeme, '2.7');
        expect(toks.any(hasNumberedParamFlag), isFalse, reason: lexeme);
      }
      // `1` is a Number, never a flagged Name.
      final toks = tokenizeRubyForVersion('1', '2.7');
      expect(toks.any(hasNumberedParamFlag), isFalse);
    });
  });

  group('era comparator', () {
    test('era gating is total and chronological', () {
      // Behavioral mirror of the private `era_at_least` unit test:
      // the 1.9.1 lambda gate fires exactly for eras >= 1.9.1, and
      // the era table itself is chronological.
      bool fuses(String era) =>
          tokenizeRubyForVersion('->(a)', era).any((t) => t.value == '->');
      expect(fuses('1.9.1'), isTrue);
      expect(fuses('2.0'), isTrue);
      expect(fuses('3.3'), isTrue);
      expect(fuses('1.8'), isFalse);
      expect(fuses('1.0'), isFalse);
      expect(
          eraVersions.indexOf('1.9.1') >= eraVersions.indexOf('1.9.1'), isTrue);
      expect(
          eraVersions.indexOf('2.0') >= eraVersions.indexOf('1.9.1'), isTrue);
      expect(eraVersions.indexOf('3.3') >= eraVersions.indexOf('1.0'), isTrue);
      expect(
          eraVersions.indexOf('1.8') >= eraVersions.indexOf('1.9.1'), isFalse);
      expect(eraVersions.indexOf('1.0') >= eraVersions.indexOf('1.6'), isFalse);
      // Empty version folds to the 1.8 baseline: no fusion, no error.
      final lexer = RubyLexer('');
      lexer.push('->(a)');
      lexer.finish();
      expect(lexer.drainTokens().any((t) => t.value == '->'), isFalse);
      // Unknown eras are rejected before gating matters.
      expect(() => tokenizeRubyForVersion('x\n', '99.0'),
          throwsA(isA<RubyLexFailure>()));
    });

    test('era versions includes 1.0 through 3.3', () {
      expect(eraVersions, contains('1.0'));
      expect(eraVersions, contains('1.8'));
      expect(eraVersions, contains('3.3'));
      expect(eraVersions.length, equals(15));
    });
  });

  group('phase 4h hash uniformity', () {
    test('hash shorthand lexes uniformly across all eras', () {
      const src = '{a: 1}';
      List<String>? baseline;
      for (final v in eraVersions) {
        final toks = tokenizeRubyForVersion(src, v);
        final kinds = contentKinds(toks);
        if (baseline == null) {
          baseline = kinds;
        } else {
          expect(kinds, equals(baseline),
              reason: 'era $v produced a divergent stream for `$src`');
        }
      }
      expect(
          baseline,
          equals([
            TokenType.lbrace,
            TokenType.name,
            TokenType.colon,
            TokenType.number,
            TokenType.rbrace,
          ]),
          reason: 'baseline token shape unexpected');
    });

    test('hash shorthand with two entries lexes uniformly', () {
      const src = '{a: 1, b: 2}';
      for (final v in eraVersions) {
        final toks = tokenizeRubyForVersion(src, v);
        expect(
            contentKinds(toks),
            equals([
              TokenType.lbrace,
              TokenType.name,
              TokenType.colon,
              TokenType.number,
              TokenType.comma,
              TokenType.name,
              TokenType.colon,
              TokenType.number,
              TokenType.rbrace,
            ]),
            reason: 'era $v produced divergent token stream');
      }
    });

    test('hash rocket form lexes uniformly across all eras', () {
      const src = '{:a => 1}';
      for (final v in eraVersions) {
        final toks = tokenizeRubyForVersion(src, v);
        expect(contentValues(toks), contains('=>'),
            reason: 'era $v did not produce `=>` in ${contentValues(toks)}');
      }
    });

    test('hash shorthand and rocket differ only in value tokens', () {
      final shorthand = tokenizeRubyForVersion('{a: 1}', '1.9.1');
      final rocket = tokenizeRubyForVersion('{:a => 1}', '1.9.1');
      expect(shorthand.any((t) => t.value == '=>'), isFalse);
      expect(rocket.any((t) => t.value == '=>'), isTrue);
    });

    test('heredoc tags accept valid idents', () {
      // Behavioral mirror of the private `is_heredoc_tag` unit test:
      // a valid tag queues a heredoc (the opener becomes a String).
      // The whole-string cases (`with space`, `dash-tag`) truncate at
      // the first non-ident character: the leading run still queues.
      for (final tag in ['EOF', 'eof', '_PRIVATE', 'My_Tag_2']) {
        final toks = tokenizeRuby('x = <<$tag\nbody\n$tag\n');
        expect(
            toks.any((t) =>
                t.type == TokenType.string && t.value.startsWith('<<$tag\n')),
            isTrue,
            reason: tag);
      }
      // `<<2tag`: the tag position emits a Number, so no heredoc.
      expect(
          tokenizeRuby('x = <<2tag\nbody\n2tag\n')
              .any((t) => t.type == TokenType.string),
          isFalse);
      // `<<` with no tag on the opener line: no heredoc.
      expect(
          tokenizeRuby('x = <<\nbody\n').any(
              (t) => t.type == TokenType.string && t.value.startsWith('<<')),
          isFalse);
      // Truncated tags still queue under the leading run.
      expect(
          tokenizeRuby('x = <<dash-tag\nbody\ndash\n').any((t) =>
              t.type == TokenType.string && t.value.startsWith('<<dash\n')),
          isTrue);
      expect(
          tokenizeRuby('x = <<with space\nbody\nwith\n').any((t) =>
              t.type == TokenType.string && t.value.startsWith('<<with\n')),
          isTrue);
    });
  });
}
