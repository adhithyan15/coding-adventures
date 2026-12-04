/// Property tests for `coding_adventures_ruby_lexer`, using the
/// in-lane `pbt` package: the failure vocabulary over hostile text,
/// EOF shape, determinism, positions, flag/token parallelism, the
/// exact source-cap boundary, and release-table coverage — all with
/// fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// Ruby-dense hostile text: keywords and operators plus whitespace,
/// string/regex/heredoc fragments, and out-of-alphabet noise.
Gen<String> hostileRuby(int minLen, int maxLen) {
  const pieces = [
    'def',
    'end',
    'if',
    'else',
    'while',
    'do',
    'return',
    'super',
    'yield',
    'puts',
    'x',
    'foo',
    '_1',
    '1',
    '1.5',
    '0x1F',
    '"',
    "'",
    '`',
    '#{',
    '}',
    '#',
    '/',
    '/re/',
    '%w[',
    ']',
    '<<EOF',
    '<<~X',
    '(',
    ')',
    '{',
    '}',
    '[',
    ']',
    '=',
    '==',
    '+',
    '-',
    '*',
    '&.',
    '->',
    '..',
    '...',
    '=>',
    ':',
    '::',
    ';',
    ',',
    '.',
    '@',
    '\$',
    '?',
    '!',
    '|',
    '__END__',
    '\n',
    '\r',
    ' ',
    '\t',
    '\\',
    'é',
    '🎉',
  ];
  return Gen.list(minLen, maxLen, smallInt(0, pieces.length - 1))
      .map((idx) => idx.map((i) => pieces[i]).join());
}

bool tokensEqual(List<Token> a, List<Token> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i].type != b[i].type ||
        a[i].value != b[i].value ||
        a[i].line != b[i].line ||
        a[i].column != b[i].column ||
        a[i].flags != b[i].flags ||
        a[i].typeName != b[i].typeName) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('tokenize ruby never throws', () {
      check(
        'no-throw',
        checkProperty<String>(
          BigInt.from(6201),
          PbtOptions(numTests: 400, seed: BigInt.from(6201)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            tokenizeRuby(input);
            return true;
          },
        ),
      );
    });

    test('for version fails with RubyLexError only', () {
      check(
        'error-vocabulary',
        checkProperty<String>(
          BigInt.from(6202),
          PbtOptions(numTests: 400, seed: BigInt.from(6202)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            for (final era in eraVersions) {
              try {
                tokenizeRubyForVersion(input, era);
              } on RubyLexError {
                // Expected failure vocabulary (inputs are far under
                // the 1MiB cap, so only Lex failures are possible —
                // and the engine is total, so none are expected).
              }
            }
            return true;
          },
        ),
      );
    });

    test('successful runs end with EOF', () {
      check(
        'eof-shape',
        checkProperty<String>(
          BigInt.from(6203),
          PbtOptions(numTests: 400, seed: BigInt.from(6203)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            for (final era in eraVersions) {
              final toks = tokenizeRubyForVersion(input, era);
              if (toks.isEmpty || toks.last.type != TokenType.eof) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('tokenize is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(6204),
          PbtOptions(numTests: 200, seed: BigInt.from(6204)),
          (rng) => hostileRuby(0, 80).sample(rng),
          (input) {
            for (final era in ['1.8', '2.3', '3.3']) {
              if (!tokensEqual(tokenizeRubyForVersion(input, era),
                  tokenizeRubyForVersion(input, era))) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('tokens keep sane positions', () {
      check(
        'positions',
        checkProperty<String>(
          BigInt.from(6205),
          PbtOptions(numTests: 400, seed: BigInt.from(6205)),
          (rng) => hostileRuby(0, 60).sample(rng),
          (input) {
            for (final era in eraVersions) {
              final toks = tokenizeRubyForVersion(input, era);
              var line = 1;
              for (final t in toks) {
                if (t.line < 1 || t.column < 1) return false;
                if (t.line < line) return false;
                line = t.line;
              }
            }
            return true;
          },
        ),
      );
    });

    test('whitespace flags stay parallel with tokens', () {
      check(
        'flag-parallelism',
        checkProperty<String>(
          BigInt.from(6206),
          PbtOptions(numTests: 200, seed: BigInt.from(6206)),
          (rng) => hostileRuby(0, 80).sample(rng),
          (input) {
            for (final era in ['1.8', '2.3', '3.3']) {
              final lexer = RubyLexer(era);
              lexer.push(input);
              lexer.finish();
              if (lexer.tokens.length != lexer.whitespaceBeforeToken.length) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('source cap boundary is exactly 1048576 bytes', () {
      check(
        'cap-boundary',
        checkProperty<int>(
          BigInt.from(6207),
          // Seven distinct deltas; each is sampled ~2x. Every case
          // lexes ~1MiB, so more samples would just burn CI minutes.
          PbtOptions(numTests: 14, seed: BigInt.from(6207)),
          (rng) => smallInt(-3, 3).sample(rng),
          (delta) {
            final n = maxSourceBytes + delta;
            final src = 'x' * n;
            if (delta <= 0) {
              tokenizeRubyForVersion(src, '1.8');
              return true;
            }
            try {
              tokenizeRubyForVersion(src, '1.8');
            } on RubyLexBudget catch (e) {
              return e.actual == n && e.limit == maxSourceBytes;
            }
            return false;
          },
        ),
      );
    });

    test('every release resolves a table and a class', () {
      check(
        'release-coverage',
        checkProperty<int>(
          BigInt.from(6208),
          PbtOptions(numTests: 60, seed: BigInt.from(6208)),
          (rng) => smallInt(0, supportedReleases.length - 1).sample(rng),
          (i) {
            final release = supportedReleases[i];
            final grammar = tokenGrammarForRelease(release);
            final klass = grammarClassForRelease(release);
            return grammar != null &&
                grammar.definitions.isNotEmpty &&
                klass != null &&
                klass.startsWith('g_');
          },
        ),
      );
    });

    test('release lookups are deterministic', () {
      check(
        'release-determinism',
        checkProperty<int>(
          BigInt.from(6209),
          PbtOptions(numTests: 60, seed: BigInt.from(6209)),
          (rng) => smallInt(0, supportedReleases.length - 1).sample(rng),
          (i) {
            final release = supportedReleases[i];
            return tokenGrammarForRelease(release)?.definitions.length ==
                tokenGrammarForRelease(release)?.definitions.length;
          },
        ),
      );
    });
  });
}
