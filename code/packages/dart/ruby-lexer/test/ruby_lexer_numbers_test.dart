/// Mirrors of the reference `ruby-lexer` unit suite: sigil variables
/// (Phases 4i/4j), floats (Phase 4k), radix integers (Phase 4l),
/// backticks (Phase 4m), and heredoc variants (Phase 4o).
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

/// Number-token values of `tokenizeRuby(src)`, in order.
List<String> numbers(String src) => [
      for (final t in tokenizeRuby(src))
        if (t.type == TokenType.number) t.value,
    ];

/// Name-token values of [toks], in order.
List<String> names(List<Token> toks) => [
      for (final t in toks)
        if (t.type == TokenType.name) t.value,
    ];

/// Backtick String-token values of [toks], in order.
List<String> backtickValues(List<Token> toks) => [
      for (final t in toks)
        if (t.type == TokenType.string && t.value.startsWith('`')) t.value,
    ];

/// Heredoc String-token values of [toks], in order.
List<String> heredocValues(List<Token> toks) => [
      for (final t in toks)
        if (t.type == TokenType.string && t.value.startsWith('<<')) t.value,
    ];

void main() {
  group('phases 4i 4j sigil variables', () {
    test('lexes instance variable', () {
      expect(names(tokenizeRuby('@count')), equals(['@count']));
    });

    test('lexes class variable', () {
      expect(names(tokenizeRuby('@@all')), equals(['@@all']));
    });

    test('lexes global variable', () {
      expect(names(tokenizeRuby('\$LOAD_PATH')), equals(['\$LOAD_PATH']));
    });

    test('ivar with digits and underscore', () {
      expect(names(tokenizeRuby('@foo_bar2')), equals(['@foo_bar2']));
    });

    test('sigil vars in assignment context', () {
      final toks = tokenizeRuby('@x = 1');
      final kinds = [
        for (final t in toks)
          if (t.type != TokenType.eof && t.type != TokenType.newline)
            (t.type, t.value),
      ];
      expect(
          kinds,
          equals([
            (TokenType.name, '@x'),
            (TokenType.equals, '='),
            (TokenType.number, '1'),
          ]));
    });

    test('invalid ivar falls back to op with diagnostic', () {
      final (toks, diags) = tokenizeRubyDiag('@1');
      expect(diags.any((d) => d.code == 'invalid_ivar'), isTrue);
      final first = toks.firstWhere(
          (t) => t.type != TokenType.eof && t.type != TokenType.newline);
      expect(first.value, equals('@'));
    });

    test('invalid gvar falls back to op with diagnostic', () {
      final (toks, diags) = tokenizeRubyDiag('\$ x');
      expect(diags.any((d) => d.code == 'invalid_gvar'), isTrue);
      final first = toks.firstWhere(
          (t) => t.type != TokenType.eof && t.type != TokenType.newline);
      expect(first.value, equals('\$'));
    });

    test('sigil vars unchanged across all eras', () {
      const src = '@a + @@b + \$c';
      final baseline = names(tokenizeRubyForVersion(src, '1.8'));
      expect(baseline, equals(['@a', '@@b', '\$c']));
      for (final v in eraVersions) {
        expect(names(tokenizeRubyForVersion(src, v)), equals(baseline),
            reason: 'sigil-var lexing diverged in era $v');
      }
    });
  });

  group('phase 4k floats', () {
    test('lexes simple float', () {
      expect(numbers('1.5'), equals(['1.5']));
    });

    test('lexes float in assignment', () {
      final toks = tokenizeRuby('x = 1.5');
      final interesting = [
        for (final t in toks)
          if (t.type != TokenType.eof && t.type != TokenType.newline)
            (t.type, t.value),
      ];
      expect(
          interesting,
          equals([
            (TokenType.name, 'x'),
            (TokenType.equals, '='),
            (TokenType.number, '1.5'),
          ]));
    });

    test('lexes float with unsigned exponent', () {
      expect(numbers('1e10'), equals(['1e10']));
      expect(numbers('2E5'), equals(['2E5']));
      expect(numbers('1.5e10'), equals(['1.5e10']));
    });

    test('lexes float with signed exponent', () {
      expect(numbers('1.5e-3'), equals(['1.5e-3']));
      expect(numbers('1e+10'), equals(['1e+10']));
    });

    test('float does not swallow range operator', () {
      final toks = tokenizeRuby('1..5');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['1', '5']));
      expect(
          toks.any((t) => t.type == TokenType.name && t.value == '..'), isTrue,
          reason: 'expected `..` Name token, got $toks');
    });

    test('float does not swallow method call', () {
      final toks = tokenizeRuby('1.method');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['1']));
      expect(names(toks), equals(['method']));
    });

    test('float requires no whitespace', () {
      final toks = tokenizeRuby('1 . 5');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['1', '5']));
    });

    test('float lexes uniformly across all eras', () {
      const src = 'x = 1.5 + 2e10';
      final baseline = [
        for (final t in tokenizeRubyForVersion(src, '1.8'))
          if (t.type == TokenType.number) t.value,
      ];
      expect(baseline, equals(['1.5', '2e10']));
      for (final v in eraVersions) {
        final nums = [
          for (final t in tokenizeRubyForVersion(src, v))
            if (t.type == TokenType.number) t.value,
        ];
        expect(nums, equals(baseline),
            reason: 'float lexing diverged in era $v');
      }
    });

    test('unsigned exponent lexemes fuse without sign', () {
      // Behavioral mirror of the private
      // `is_unsigned_exponent_lexeme` smoke test: float-fusion step 2
      // fires exactly for `e`/`E` followed by digits/underscores.
      expect(numbers('1e10'), equals(['1e10']));
      expect(numbers('1E5'), equals(['1E5']));
      expect(numbers('1e1_000'), equals(['1e1_000']));
      // No digits: stays split.
      expect(numbers('1e'), equals(['1']));
      // Signed exponents fuse via the step-3 path instead.
      expect(numbers('1e+10'), equals(['1e+10']));
      // Non-exponent names stay split.
      expect(numbers('1foo'), equals(['1']));
      expect(numbers('1ex'), equals(['1']));
    });
  });

  group('phase 4l radix integers', () {
    test('lexes hex integer', () {
      expect(numbers('0x1F'), equals(['0x1F']));
      expect(numbers('0xDEAD_BEEF'), equals(['0xDEAD_BEEF']));
      expect(numbers('0Xff'), equals(['0Xff']));
    });

    test('lexes binary integer', () {
      expect(numbers('0b1010'), equals(['0b1010']));
      expect(numbers('0B1010_1100'), equals(['0B1010_1100']));
    });

    test('lexes octal integer', () {
      expect(numbers('0o755'), equals(['0o755']));
      expect(numbers('0O17'), equals(['0O17']));
    });

    test('lexes decimal explicit radix', () {
      expect(numbers('0d42'), equals(['0d42']));
      expect(numbers('0D100_000'), equals(['0D100_000']));
    });

    test('invalid hex does not fuse', () {
      final toks = tokenizeRuby('0xZZ');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['0']));
      expect(names(toks), contains('xZZ'));
    });

    test('radix integer requires no whitespace', () {
      final toks = tokenizeRuby('0 x1F');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['0']));
    });

    test('radix does not swallow method call', () {
      final toks = tokenizeRuby('0.method');
      final nums = [
        for (final t in toks)
          if (t.type == TokenType.number) t.value,
      ];
      expect(nums, equals(['0']));
      expect(toks.any((t) => t.type == TokenType.dot), isTrue);
    });

    test('radix integers lex uniformly across all eras', () {
      const src = 'x = 0x1F + 0b1010 + 0o17 + 0d42';
      final baseline = [
        for (final t in tokenizeRubyForVersion(src, '1.8'))
          if (t.type == TokenType.number) t.value,
      ];
      expect(baseline, equals(['0x1F', '0b1010', '0o17', '0d42']));
      for (final v in eraVersions) {
        final nums = [
          for (final t in tokenizeRubyForVersion(src, v))
            if (t.type == TokenType.number) t.value,
        ];
        expect(nums, equals(baseline),
            reason: 'radix-int lexing diverged in era $v');
      }
    });

    test('radix integer bodies classify correctly', () {
      // Behavioral mirror of the private `is_radix_integer_body`
      // smoke test: `0<body>` fuses exactly for valid bodies.
      for (final body in [
        'x1F',
        'XDEAD',
        'xDEAD_BEEF',
        'b1010',
        'B10_10',
        'o755',
        'O17',
        'd42',
        'D100',
      ]) {
        expect(numbers('0$body'), equals(['0$body']), reason: body);
      }
      for (final body in ['x', 'x___', 'b2', 'o9', 'xZZ', 'foo']) {
        expect(numbers('0$body'), equals(['0']), reason: body);
      }
      // `e10` is an exponent, not a radix body: `0e10` fuses via
      // float fusion instead.
      expect(numbers('0e10'), equals(['0e10']));
      // A bare `0` stays a bare `0`.
      expect(numbers('0'), equals(['0']));
    });
  });

  group('phase 4m backticks', () {
    test('backtick simple command lexes as string with backticks', () {
      final toks = tokenizeRubyForVersion('`ls -la`', '1.8');
      expect(backtickValues(toks), equals(['`ls -la`']));
    });

    test('backtick empty body lexes to two backticks', () {
      final toks = tokenizeRubyForVersion('``', '1.8');
      expect(backtickValues(toks), equals(['``']));
    });

    test('backtick escape sequences resolved in body', () {
      final toks = tokenizeRubyForVersion(r'`echo \`hi\`\n`', '1.8');
      expect(backtickValues(toks)[0], equals('`echo `hi`\n`'));
    });

    test('backtick multiline command keeps newlines', () {
      final toks = tokenizeRubyForVersion('`line1\nline2`', '1.8');
      final v = backtickValues(toks)[0];
      expect(v, contains('line1\nline2'));
      // The backslash-newline continuation form must not crash.
      expect(tokenizeRubyForVersion('`ls\\\nfoo`', '1.8'), isNotEmpty);
    });

    test('backtick lexing is era invariant', () {
      const src = '`pwd`';
      final baseline = backtickValues(tokenizeRubyForVersion(src, '1.8'));
      expect(baseline, equals(['`pwd`']));
      for (final v in eraVersions) {
        expect(backtickValues(tokenizeRubyForVersion(src, v)), equals(baseline),
            reason: 'backtick lexing diverged in era $v');
      }
    });

    test('backtick does not swallow following tokens', () {
      final toks = tokenizeRubyForVersion('`pwd` + 1', '1.8');
      final kinds = [
        for (final t in toks)
          if (t.type != TokenType.eof) t.type,
      ];
      expect(
          kinds, equals([TokenType.string, TokenType.plus, TokenType.number]),
          reason: 'got tokens $toks');
    });
  });

  group('phase 4o heredoc variants', () {
    test('dash indent terminator allows leading whitespace', () {
      const src = 'x = <<-EOF\n  body line\n  EOF\n';
      final toks = tokenizeRubyForVersion(src, '1.8');
      final here = heredocValues(toks);
      expect(here.length, equals(1), reason: 'got $here');
      expect(here[0].startsWith('<<-EOF'), isTrue, reason: 'got $here');
      expect(here[0], contains('  body line'), reason: 'got $here');
    });

    test('tilde indent strips common leading whitespace', () {
      const src = 'x = <<~EOF\n    body line one\n    body line two\n    EOF\n';
      final toks = tokenizeRubyForVersion(src, '1.8');
      final here = heredocValues(toks);
      expect(here.length, equals(1));
      expect(here[0].startsWith('<<~EOF'), isTrue);
      expect(here[0], contains('body line one\n'), reason: here[0]);
      expect(here[0], isNot(contains('    body line one')), reason: here[0]);
    });

    test('tilde indent uses minimum prefix across lines', () {
      const src = 'x = <<~EOF\n  two\n    four\n  EOF\n';
      final toks = tokenizeRubyForVersion(src, '1.8');
      final here = heredocValues(toks);
      expect(here.length, equals(1));
      expect(here[0], contains('two\n  four\n'), reason: here[0]);
    });

    test('plain form still requires exact terminator', () {
      const src = 'x = <<EOF\nbody\n  EOF\n';
      final lexer = RubyLexer('1.8');
      lexer.push(src);
      lexer.finish();
      expect(
          lexer.diagnostics.any((d) => d.code.contains('unterminated-heredoc')),
          isTrue,
          reason: 'got ${lexer.diagnostics}');
    });

    test('dash and tilde variants lex uniformly across eras', () {
      const src = 'x = <<-EOF\nhello\n  EOF\n';
      final baseline = heredocValues(tokenizeRubyForVersion(src, '1.8'));
      expect(baseline.length, equals(1));
      for (final v in eraVersions) {
        expect(heredocValues(tokenizeRubyForVersion(src, v)), equals(baseline),
            reason: 'heredoc lexing diverged in era $v');
      }
    });
  });
}
