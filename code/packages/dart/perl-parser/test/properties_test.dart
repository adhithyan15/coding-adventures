/// Property tests for `coding_adventures_perl_parser`, using the
/// in-lane `pbt` package: the closed failure vocabulary, release
/// selector totality, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_perl_parser/perl_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Perl-dense hostile text: print probes, sigils, numbers, quotes,
/// comments, and out-of-alphabet noise.
Gen<String> hostilePerl(int minLen, int maxLen) {
  final pieces = [
    'print',
    'printf',
    'say',
    '(',
    ')',
    ';',
    ',',
    '+',
    '-',
    '*',
    '/',
    '%',
    '**',
    '--',
    '++',
    '=',
    '==',
    '0',
    '1',
    '42',
    '08',
    '012',
    '1_000',
    '0x1F',
    '"',
    "'",
    '#',
    ' ',
    '\n',
    '\r',
    'x',
    'STDOUT',
    '@',
    r'$',
    '§',
  ];
  return Gen.list(
      minLen,
      maxLen,
      Gen.integer(BigInt.zero, BigInt.from(pieces.length - 1))
          .map((i) => pieces[i.toInt()])).map((xs) => xs.join(' '));
}

void main() {
  group('properties', () {
    test('parse fails closed with a known vocabulary', () {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(9301),
          PbtOptions(numTests: 300, seed: BigInt.from(9301)),
          (rng) => hostilePerl(0, 30).sample(rng),
          (input) {
            try {
              parsePerl(input);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return true;
          },
        ),
      );
    });

    test('successful parses are deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(9302),
          PbtOptions(numTests: 300, seed: BigInt.from(9302)),
          (rng) => hostilePerl(0, 30).sample(rng),
          (input) {
            ASTNode? first;
            try {
              first = parsePerl(input);
            } on LexerError {
              return true;
            } on ArgumentError {
              return true;
            } on GrammarParseError {
              return true;
            }
            return parsePerl(input) == first;
          },
        ),
      );
    });

    test('release selector is total over supported releases', () {
      // Every supported release has a table and a class; unknown and
      // pending releases have neither.
      for (final release in supportedReleases) {
        expect(releaseParserGrammar(release), isNotNull, reason: release);
        expect(grammarClass(release), isNotNull, reason: release);
      }
      for (final release in ['nope', '', '9.999']) {
        expect(releaseParserGrammar(release), isNull, reason: release);
        expect(grammarClass(release), isNull, reason: release);
      }
      for (final row in perlInventory) {
        if (row.$2 == 'none') {
          expect(releaseParserGrammar(row.$1), isNull, reason: row.$1);
          expect(grammarClass(row.$1), isNull, reason: row.$1);
        }
      }
    });
  });
}
